#pragma once

#include <volk.h>

#include <array>
#include <cstdint>
#include <functional>
#include <string>
#include <vector>

namespace ke {

// Remaster S16-04 (Vulkan only): ground-truth ambient occlusion, physically based bloom and an SDR tone
// map, run in linear light on the HDR scene colour of the remaster frame, before its output stage (which
// owns the display mapping: SDR compose or HDR10/scRGB). Each effect is independent; with all off this
// class records nothing.
//
// AO: GTAO from the scene depth (post_gtao.frag), a depth-aware blur that multiplies the colour.
// Bloom: a threshold-free 13-tap downsample chain (Karis average on the first step) and a tent upsample
// chain where each level is mix(level, upsampled, scatter); the composite is mix(scene, bloom, intensity).
// Both are convex combinations of blurred copies of the scene: no light is added.
// Tonemap: Khronos PBR Neutral, for the SDR output only (post_composite.frag).
class VulkanPostFx {
public:
    struct Settings {
        bool ao = false;
        float aoRadius = 1.0f;     // metres
        float aoStrength = 1.0f;   // exponent on the visibility (0 = none)
        float aoFadeStart = 40.0f; // metres
        float aoFadeEnd = 80.0f;
        bool bloom = false;
        float bloomIntensity = 0.2f;
        float bloomKnee = 0.8f;
        float bloomScatter = 0.35f; // the upsample mix: 0.7 put most of the moved light in the widest levels, a grey veil over the whole frame
        bool tonemap = false;
        // How the scene target stores light: 0 = linear, g = linear^(1/g). The remaster frame's target is
        // gamma-encoded like the Classic textures (docs/remaster/frame.md "HDR scene colour").
        float sceneGamma = 2.2f;
    };
    // The camera that drew the depth (perspective, [0, 1] depth with 1 far).
    struct Camera {
        float fovYDegrees = 60.0f;
        float aspect = 1.0f;
        float nearClip = 0.1f;
        float farClip = 10000.0f;
    };

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat, const Settings& settings,
                    std::uint32_t frameSlots, std::string& error);
    bool resize(VkExtent2D extent, std::string& error);
    void shutdown();
    bool active() const
    {
        return pipelineLayout1_ != VK_NULL_HANDLE && (settings_.ao || settings_.bloom || settings_.tonemap);
    }
    const Settings& settings() const { return settings_; }

    // Outside a rendering scope. `colour` (colourFormat, COLOR_ATTACHMENT_OPTIMAL on entry and exit, made
    // with SAMPLED and TRANSFER_SRC usage) is changed in place; `depthView` is the depth aspect of the scene depth, readable
    // in `depthLayout` (a read-only depth layout) for the whole call. `slot` is the frame in flight.
    // `afterAo` (optional) records a pass of its own between AO and bloom, with the colour as on entry (the
    // capture depth of field, render/VulkanDof.h). `reactive` (optional, the remaster frame's reactive mask,
    // COLOR_ATTACHMENT_OPTIMAL on entry and exit): AO leaves what it marks see-through or glowing (glass, smoke,
    // sparks, glows) alone, by its value, as the scene pass drew them over the occluded surface.
    void record(VkCommandBuffer commandBuffer, std::uint32_t slot, VkImage colour, VkImageView colourView,
                VkImageView depthView, VkImageLayout depthLayout, const Camera& camera,
                const std::function<void()>& afterAo = {}, VkImage reactive = VK_NULL_HANDLE,
                VkImageView reactiveView = VK_NULL_HANDLE, bool aoDone = false);

    // The AO pass alone, as in record (same arguments). Lane worlds: with the remaster atmosphere on, AO runs before
    // it, so it darkens the surface only and the haze in front softens it with depth; record then takes aoDone.
    void recordAo(VkCommandBuffer commandBuffer, std::uint32_t slot, VkImage colour, VkImageView colourView,
                  VkImageView depthView, VkImageLayout depthLayout, const Camera& camera,
                  VkImage reactive = VK_NULL_HANDLE, VkImageView reactiveView = VK_NULL_HANDLE);

    // GPU time of the last completed frames (ms, averaged); 0 when unmeasured.
    double aoMilliseconds() const { return timed_ > 0 ? aoTotal_ / timed_ : 0.0; }
    double bloomMilliseconds() const { return timed_ > 0 ? bloomTotal_ / timed_ : 0.0; }
    std::uint64_t timedFrames() const { return timed_; }

private:
    struct Target {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;              // every mip
        std::vector<VkImageView> mips;                  // one view per mip
        VkExtent2D extent{};
        std::uint32_t levels = 0;
    };
    struct SlotSets {
        VkDescriptorSet gtao = VK_NULL_HANDLE;    // depth
        VkDescriptorSet apply = VK_NULL_HANDLE;   // visibility, depth, reactive (or the visibility again)
        VkDescriptorSet down0 = VK_NULL_HANDLE;   // scene colour
        VkImageView depthView = VK_NULL_HANDLE;
        VkImageView colourView = VK_NULL_HANDLE;
        VkImageView reactiveView = VK_NULL_HANDLE;
    };

    bool createPipelines(std::string& error);
    VkPipeline makePipeline(VkShaderModule fragment, VkPipelineLayout layout, VkFormat format, int blend);
    bool createTarget(Target& target, VkFormat format, VkExtent2D extent, std::uint32_t levels, std::string& error);
    void destroyTarget(Target& target);
    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const;
    void writeSet(VkDescriptorSet set, std::uint32_t binding, VkSampler sampler, VkImageView view, VkImageLayout layout);
    void readTimings(std::uint32_t slot);

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkFormat colourFormat_ = VK_FORMAT_UNDEFINED;
    VkFormat bloomFormat_ = VK_FORMAT_R16G16B16A16_SFLOAT;
    Settings settings_;
    VkExtent2D extent_{};
    std::uint32_t slots_ = 0;

    VkDescriptorSetLayout setLayout1_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout2_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout3_ = VK_NULL_HANDLE; // the AO apply: visibility, depth, reactive
    VkPipelineLayout pipelineLayout1_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout2_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout3_ = VK_NULL_HANDLE;
    VkPipeline gtaoPipeline_ = VK_NULL_HANDLE;
    VkPipeline applyPipeline_ = VK_NULL_HANDLE;
    VkPipeline downPipeline_ = VK_NULL_HANDLE;
    VkPipeline upPipeline_ = VK_NULL_HANDLE;
    VkPipeline compositePipeline_ = VK_NULL_HANDLE;
    VkSampler linear_ = VK_NULL_HANDLE;
    VkSampler nearest_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    std::vector<SlotSets> slotSets_;
    std::vector<VkDescriptorSet> downSets_; // level i samples mip i - 1 (index 0 unused)
    std::vector<VkDescriptorSet> upSets_;   // level i samples mip i + 1
    VkDescriptorSet compositeSet_ = VK_NULL_HANDLE; // scene copy, bloom level 0
    Target visibility_;
    Target bloom_;
    Target sceneCopy_; // what the composite reads while it writes the scene target

    VkQueryPool queries_ = VK_NULL_HANDLE;
    float timestampPeriod_ = 0.0f;
    std::vector<bool> queryWritten_;
    double aoTotal_ = 0.0;
    double bloomTotal_ = 0.0;
    std::uint64_t timed_ = 0;
};

} // namespace ke
