#pragma once

#include "render/RemasterSettings.h"
#include "render/SceneView.h"
#include "render/VulkanScene.h"

#include <volk.h>

#include <cstdint>
#include <string>

namespace ke {

class VulkanFsr;
class VulkanFrameGen;

// The remaster frame (docs/remaster/frame.md). Owns the render-resolution scene targets (HDR colour,
// motion vectors, reactive mask), the output-resolution depth the UI pass uses, the camera history and
// jitter, and the compose pass that turns the scene into the output image. The Classic frame never
// touches any of it.
class VulkanFrame {
public:
    static constexpr VkFormat kColourFormat = VK_FORMAT_R16G16B16A16_SFLOAT;
    static constexpr VkFormat kMotionFormat = VK_FORMAT_R16G16_SFLOAT;
    static constexpr VkFormat kReactiveFormat = VK_FORMAT_R8_UNORM;

    // hdrMode: 0 SDR output, 1 HDR10 (PQ), 2 scRGB. With HDR the UI pass draws into an SDR layer
    // (`uiFormat`) that the HDR output pass puts at paper white.
    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat outputFormat, VkFormat depthFormat,
                    std::string& error, int hdrMode = 0, VkFormat uiFormat = VK_FORMAT_UNDEFINED);
    int hdrMode() const { return hdrMode_; }

    // HDR levels for the output pass (nits).
    struct HdrLevels {
        float paperWhite = 200.0f;
        float peak = 1000.0f;
        float black = 0.0f;
        float knee = 0.6f;          // share of the peak the scene keeps unmapped (above paper white only)
        bool wideGamut = false;
        bool calibrate = false;
    };
    void setHdrLevels(const HdrLevels& levels) { hdrLevels_ = levels; }
    const HdrLevels& hdrLevels() const { return hdrLevels_; }
    // The UI layer (HDR only): COLOR_ATTACHMENT_OPTIMAL from UNDEFINED, cleared by the UI pass.
    void prepareUiLayer(VkCommandBuffer commandBuffer);
    VkImageView uiLayerView() const { return uiLayer_.view; }
    // HDR only, after the UI pass: scene + UI layer into the swapchain image (COLOR_ATTACHMENT_OPTIMAL).
    // noUi: the scene alone (the HUD-less frame for frame generation; after the full compose, which already
    // made the UI layer readable).
    void composeHdr(VkCommandBuffer commandBuffer, VkImageView outputView, bool noUi = false);

    // FSR frame generation: resolve() records its inputs (depth, motion vectors at the render size) as frame
    // `frameGenId`, and the HUD-less image holds the composed frame without the UI.
    void setFrameGen(VulkanFrameGen* frameGen) { frameGen_ = frameGen; }
    void setFrameGenId(std::uint64_t id) { frameGenId_ = id; }
    bool frameGenPrepared() const { return frameGenPrepared_; }
    bool enableHudless(std::string& error);
    VkImage hudlessImage() const { return hudless_.image; }
    const VkImageCreateInfo& hudlessInfo() const { return hudless_.info; }
    // SDR, after resolve(): the composed swapchain image (COLOR_ATTACHMENT_OPTIMAL, stays) into the HUD-less
    // image. HDR, after composeHdr(): the scene alone composed into it. Both leave it SHADER_READ_ONLY.
    void captureHudless(VkCommandBuffer commandBuffer, VkImage swapchainImage);
    void shutdown();

    // Sizes the targets for an output extent under these settings (idle device: called on a resize or a
    // settings change). The render extent follows the upscaler's ratio.
    bool configure(const RemasterSettings& settings, VkExtent2D output, std::string& error);
    VkExtent2D renderExtent() const { return render_; }
    VkExtent2D outputExtent() const { return output_; }
    const RemasterSettings& settings() const { return settings_; }

    // The temporal upscaler (FSR) this frame resolves through, or nullptr for the plain compose.
    void setUpscaler(VulkanFsr* fsr) { fsr_ = fsr; resetRequested_ = true; }
    bool temporal() const { return fsr_ != nullptr; }

    // Per frame, before the scene pass: the camera matrices with this frame's jitter and the last
    // frame's, and whether the camera cut (history dropped). `sceneChanged`: a new scene was uploaded.
    const SceneMotion& beginFrame(const SceneCamera& camera, bool sceneChanged, double frameMs);
    float jitterX() const { return jitterPixels_[0]; }
    float jitterY() const { return jitterPixels_[1]; }

    // Targets in COLOR_ATTACHMENT_OPTIMAL from UNDEFINED (their content is cleared by the pass).
    void prepareTargets(VkCommandBuffer commandBuffer);
    VkImage colourImage() const { return colour_.image; }
    VkImage motionImage() const { return motion_.image; }
    VkImage reactiveImage() const { return reactive_.image; }
    VkImageView colourView() const { return colour_.view; }
    VkImageView motionView() const { return motion_.view; }
    VkImageView reactiveView() const { return reactive_.view; }
    VkImageView outputDepthView() const { return outputDepth_.view; }

    // After the scene pass: the targets and the scene depth become readable, the upscaler (if any)
    // runs, and the result is drawn over the whole output image (`outputView`, COLOR_ATTACHMENT_OPTIMAL
    // on entry and exit). The scene depth returns to DEPTH_STENCIL_ATTACHMENT_OPTIMAL.
    void resolve(VkCommandBuffer commandBuffer, VulkanScene& scene, VkImage outputImage, VkImageView outputView,
                 const SceneCamera& camera);
    // The upscaler output was produced this frame (composeHdr reads it instead of the scene colour).
    bool upscaledThisFrame() const { return upscaledThisFrame_; }
    void prepareOutputDepth(VkCommandBuffer commandBuffer);

    // Timing of the last resolve (CPU side, for the frame-time log).
    const char* upscalerLabel() const;

private:
    struct Image {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
        VkImageCreateInfo info{};
    };
    bool createImage(Image& target, VkExtent2D extent, VkFormat format, VkImageUsageFlags usage,
                     VkImageAspectFlags aspect, std::string& error);
    void destroyImage(Image& target);
    void destroyTargets();
    bool createComposePipeline(std::string& error);
    bool createHdrPipeline(std::string& error);
    bool createFullscreenPipeline(const char* fragmentName, VkPipelineLayout layout, VkFormat format,
                                  VkPipeline& pipeline, std::string& error);
    void updateComposeSet(VkImageView colour, VkImageView depth);
    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const;

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkFormat outputFormat_ = VK_FORMAT_UNDEFINED;
    VkFormat depthFormat_ = VK_FORMAT_UNDEFINED;
    RemasterSettings settings_;
    VkExtent2D render_{};
    VkExtent2D output_{};
    Image colour_;
    Image motion_;
    Image reactive_;
    Image outputDepth_;
    Image upscaled_; // the upscaler's output (output extent, storage)
    // FSR's exposure input: 1x1 R32_SFLOAT holding 1.0 (the scene colour is what is displayed; FSR requires the
    // texture unless auto exposure is on). Filled by prepareTargets the first frame after it is made.
    Image exposure_;
    bool exposureFilled_ = false;
    Image uiLayer_;  // HDR: the UI pass's SDR layer (output extent)
    int hdrMode_ = 0;
    VkFormat uiFormat_ = VK_FORMAT_UNDEFINED;
    HdrLevels hdrLevels_;
    bool upscaledThisFrame_ = false;
    VkDescriptorSetLayout hdrSetLayout_ = VK_NULL_HANDLE;
    VkDescriptorPool hdrPool_ = VK_NULL_HANDLE;
    VkDescriptorSet hdrSceneSet_ = VK_NULL_HANDLE;    // scene colour + UI layer
    VkDescriptorSet hdrUpscaledSet_ = VK_NULL_HANDLE; // upscaler output + UI layer
    VkPipelineLayout hdrLayout_ = VK_NULL_HANDLE;
    VkPipeline hdrPipeline_ = VK_NULL_HANDLE;
    VkSampler linear_ = VK_NULL_HANDLE;
    VkSampler nearest_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    VkDescriptorSet composeSet_ = VK_NULL_HANDLE;    // samples the scene colour
    VkDescriptorSet upscaledSet_ = VK_NULL_HANDLE;   // samples the upscaler's output
    VkImageView composeDepth_ = VK_NULL_HANDLE;
    VkPipelineLayout layout_ = VK_NULL_HANDLE;
    VkPipeline compose_ = VK_NULL_HANDLE;
    VulkanFsr* fsr_ = nullptr;
    VulkanFrameGen* frameGen_ = nullptr;
    std::uint64_t frameGenId_ = 0;
    bool frameGenPrepared_ = false;
    Image hudless_; // frame generation: the frame without the UI (output extent, swapchain format)

    SceneMotion motionState_;
    bool hasPrevious_ = false;
    SceneCamera previousCamera_;
    float previousUnjittered_[16]{};
    std::uint64_t jitterIndex_ = 0;
    float jitterPixels_[2]{};
    bool reset_ = true;          // this frame is a cut: the upscaler drops its history
    bool resetRequested_ = true; // the next frame must be a cut (new targets, new upscaler)
    double frameMs_ = 16.7;
    friend class VulkanFsr;
};

} // namespace ke
