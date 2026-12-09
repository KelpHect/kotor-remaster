#pragma once

#include "kotor/Formats.h"
#include "kotor/Water.h"
#include "render/SceneView.h"

#include <volk.h>

#include <array>
#include <cstdint>
#include <string>
#include <vector>

namespace ke {

struct SceneMotion;

// Remaster water (lane water, Vulkan only, docs/remaster/water.md): our own water surface for a scene light file
// with a "water" block, in place of retail's water and surf planes (VulkanScene leaves those textures out of every
// pass: kotor/Water.h). One full-screen shader (water.frag) finds the view ray's crossing with each water body (a
// height, a rectangle and a top-down mask) on a Gerstner wave field:
//   - into the ray tracing G-buffer and the mirror layer (the wave normal and the Water material), so
//     rt_reflections.comp traces the water's mirror ray from compute;
//   - into the scene pass, between the blended and the additive surfaces: the shaded water over a copy of the scene
//     (refraction, absorption, reflection, glint, foam), its motion and reactive values, then its depth, so FSR, the
//     haze and the post passes see the water surface;
//   - into the atmosphere's haze depth, so the open sea is matter to the haze and not sky.
// Records nothing for a scene without the block. No ray queries (rays run only from compute).
class VulkanWater {
public:
    struct Formats {
        VkFormat colour = VK_FORMAT_UNDEFINED;
        VkFormat motion = VK_FORMAT_UNDEFINED;
        VkFormat reactive = VK_FORMAT_UNDEFINED;
        VkFormat sceneDepth = VK_FORMAT_UNDEFINED; // the scene's depth (with stencil, maybe)
        std::array<VkFormat, 4> gbuffer{};         // the ray tracing G-buffer's targets (RM_TRACED), or undefined
        bool mirror = false;                       // the mirror layer runs (--rt-reflections)
    };
    // What the shaded pass reads besides the scene: the atmosphere's sky table, the traced reflection.
    struct Inputs {
        VkImageView skyView = VK_NULL_HANDLE; // GENERAL
        VkSampler skySampler = VK_NULL_HANDLE;
        float skyScale = 0.0f;                // 0: no table
        VkImageView reflectionView = VK_NULL_HANDLE; // GENERAL, rt_reflections.comp's target of this slot
        VkImageView depthSampleView = VK_NULL_HANDLE; // the scene depth's depth aspect (read in drawScene)
    };
    struct SceneTargets {
        VkImage colour = VK_NULL_HANDLE;      // COLOR_ATTACHMENT_OPTIMAL on entry and exit
        VkImageView colourView = VK_NULL_HANDLE;
        VkImageView motionView = VK_NULL_HANDLE;
        VkImageView reactiveView = VK_NULL_HANDLE;
        VkImage depth = VK_NULL_HANDLE;       // DEPTH_STENCIL_ATTACHMENT_OPTIMAL on entry and exit
        VkImageView depthView = VK_NULL_HANDLE;       // the attachment view
        VkImageView depthSampleView = VK_NULL_HANDLE; // depth aspect only
        VkExtent2D extent{};
    };

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, const Formats& formats, std::uint32_t frameSlots,
                    std::string& error);
    bool resize(VkExtent2D extent, std::string& error);
    void shutdown();
    bool ready() const { return shadePipeline_ != VK_NULL_HANDLE; }

    // The scene's water (VulkanScene::waterLayout): hidden textures, bodies, masks. Null: none.
    void setLayout(const kotor::Scene* scene, const kotor::WaterLayout* layout, std::uint32_t materialRecordF0Texture,
                   float materialF0);
    // True when this frame draws water (a scene with the block and at least one body).
    bool active() const { return ready() && active_; }
    // Before any pass of the frame: this slot's block. Outside rendering (uploads the masks once).
    void beginFrame(VkCommandBuffer cmd, std::uint32_t slot, const kotor::Scene& scene, const SceneCamera& camera,
                    const SceneMotion& motion, VkExtent2D extent, const Inputs& inputs);
    // Inside the G-buffer's (mirror = false) or the mirror layer's rendering scope.
    void drawLayer(VkCommandBuffer cmd, bool mirror);
    // Inside the haze depth's rendering scope (VK_FORMAT_D32_SFLOAT, the scene's jittered projection).
    void drawHazeDepth(VkCommandBuffer cmd);
    // Outside rendering, between the blended and the additive surfaces. `traced`: rt_reflections.comp ran this frame.
    void drawScene(VkCommandBuffer cmd, const SceneTargets& targets, bool traced);

private:
    struct Image {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
    };
    bool createImage(Image& image, VkFormat format, VkExtent2D extent, std::uint32_t layers, VkImageUsageFlags usage,
                     std::string& error);
    void destroyImage(Image& image);
    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const;
    VkPipeline createPipeline(const std::uint32_t* fragment, std::size_t bytes, const VkFormat* colours,
                              std::uint32_t colourCount, VkFormat depth, VkFormat stencil, std::string& error);
    void writeSet(std::uint32_t slot, VkImageView depthSample, const Inputs& inputs);

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    Formats formats_;
    std::uint32_t slots_ = 0;
    std::uint32_t slot_ = 0;
    VkExtent2D extent_{};
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout layout_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    std::vector<VkDescriptorSet> sets_;
    std::vector<VkBuffer> frameBuffers_;
    std::vector<VkDeviceMemory> frameMemory_;
    std::vector<void*> frameMapped_;
    VkPipeline shadePipeline_ = VK_NULL_HANDLE;
    VkPipeline sceneDepthPipeline_ = VK_NULL_HANDLE;
    VkPipeline hazeDepthPipeline_ = VK_NULL_HANDLE;
    VkPipeline gbufferPipeline_ = VK_NULL_HANDLE;
    VkPipeline mirrorPipeline_ = VK_NULL_HANDLE;
    VkSampler linear_ = VK_NULL_HANDLE;
    VkSampler nearest_ = VK_NULL_HANDLE;
    Image sceneCopy_;
    Image masks_;
    Image dummy_; // 1x1, GENERAL: stands in for a missing sky table or reflection target
    VkBuffer staging_ = VK_NULL_HANDLE;
    VkDeviceMemory stagingMemory_ = VK_NULL_HANDLE;
    void* stagingMapped_ = nullptr;
    bool masksDirty_ = true;
    bool dummyReady_ = false;
    bool active_ = false;
    const kotor::Scene* scene_ = nullptr;
    std::vector<kotor::WaterBody> bodies_;
    float materialRecord_ = 0.0f;
    float materialF0_ = 0.02f;
    const kotor::WaterSettings* loggedFor_ = nullptr;
    std::string loggedModule_;
};

} // namespace ke
