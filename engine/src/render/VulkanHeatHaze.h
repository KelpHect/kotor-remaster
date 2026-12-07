#pragma once

// Remaster heat haze (lane vfx, Vulkan only, docs/remaster/vfx.md): a screen-space refraction pass on the HDR scene
// target, after the atmosphere (haze, grade) and before AO, bloom, the tone map and the upscaler. Asked per scene by
// the scene light file's "heat_haze" block (kotor/ParticleVfx.h); built the first time a scene asks, so Classic and
// every remaster frame without it record nothing new.
//
// One copy and one full-screen pass (shaders/heat_haze.frag): the scene is copied, then drawn back through an
// animated distortion whose strength follows the view ray's path through the hot air above the ground and the
// columns above local heat sources (the file's, and fire emitters with "particles"). The same pass writes FSR's
// reactive mask (blend MAX into the frame's reactive target), so the upscaler does not average the shimmer away.

#include "kotor/ParticleVfx.h"
#include "render/Backend.h"

#include <volk.h>

#include <cstdint>
#include <string>
#include <vector>

namespace ke {

struct SceneMotion;

class VulkanHeatHaze {
public:
    struct Frame {
        const kotor::Scene* scene = nullptr;
        SceneCamera camera;
        const SceneMotion* motion = nullptr;
        VkExtent2D extent{};
        VkImage colour = VK_NULL_HANDLE;          // COLOR_ATTACHMENT_OPTIMAL on entry and exit
        VkImageView colourView = VK_NULL_HANDLE;
        VkImageView reactiveView = VK_NULL_HANDLE; // COLOR_ATTACHMENT_OPTIMAL throughout
        VkImageView depthView = VK_NULL_HANDLE;    // depth aspect, readable in depthLayout throughout
        VkImageLayout depthLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
    };

    // Whether a scene asks for the pass.
    static bool wanted(const kotor::Scene* scene);

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat, VkFormat reactiveFormat,
                    std::uint32_t frameSlots, std::string& error);
    bool ready() const { return pipeline_ != VK_NULL_HANDLE; }
    // The render extent; the caller has waited for the device when it changes.
    bool resize(VkExtent2D extent, std::string& error);
    void shutdown();

    // Outside a rendering scope.
    void record(VkCommandBuffer cmd, std::uint32_t slot, const Frame& frame);

private:
    struct SlotState {
        VkDescriptorSet set = VK_NULL_HANDLE;
        VkImageView depthView = VK_NULL_HANDLE;
    };
    void destroyTargets();

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkFormat colourFormat_ = VK_FORMAT_UNDEFINED;
    VkFormat reactiveFormat_ = VK_FORMAT_UNDEFINED;
    std::uint32_t slots_ = 1;
    VkExtent2D extent_{};
    VkSampler linear_ = VK_NULL_HANDLE;
    VkSampler nearest_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout_ = VK_NULL_HANDLE;
    VkPipeline pipeline_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    VkBuffer uniforms_ = VK_NULL_HANDLE;
    VkDeviceMemory uniformMemory_ = VK_NULL_HANDLE;
    void* uniformMapped_ = nullptr;
    VkDeviceSize uniformStride_ = 0;
    VkImage copy_ = VK_NULL_HANDLE;
    VkDeviceMemory copyMemory_ = VK_NULL_HANDLE;
    VkImageView copyView_ = VK_NULL_HANDLE;
    std::vector<SlotState> slotState_;
    bool logged_ = false;
};

} // namespace ke
