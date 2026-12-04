#pragma once

// Capture tooling (app/Cinema.h `dof`): depth of field on the remaster frame's HDR scene target. Built only
// when a script first asks for it, so Classic and every remaster frame without it record nothing new.
//
// Three passes (shaders/dof_*.frag):
//   1. prefilter: the scene to half resolution in linear light, with the signed thin-lens circle of confusion
//      of the nearest of the four depths in alpha;
//   2. gather: a 48-tap golden-angle scatter-as-gather bokeh at half resolution, near and far fields sorted by
//      the signed CoC (a sample behind a texel cannot outgrow twice that texel's circle: no halo around a sharp
//      subject; a near-field sample spreads over what is behind it);
//   3. composite: at render resolution, blended over the scene by max(own CoC coverage, near-field coverage).
//
// Where it runs (docs/remaster/post.md): inside VulkanPostFx::record, after AO and before bloom and the tone
// map, at render resolution, before FSR. That is the only place the scene depth exists: FSR produces no
// upscaled depth, and the tone map is in the same post chain before FSR, so "after FSR, before the tone map"
// does not exist in this pipeline. Bloom then blooms the defocused image as a lens would, and the tone map
// compresses the bokeh highlights last. Under FSR the blur is jittered with the frame and accumulated with it.
//
// The CoC is radius in pixels: f = (sensor / 2) / tan(fovy / 2), aperture A = f / N,
// c(z) = A f (z - focus) / (z (focus - f)) / sensor * height / 2.

#include "render/Backend.h"

#include <volk.h>

#include <cstdint>
#include <string>
#include <vector>

namespace ke {

class VulkanDof {
public:
    struct Camera {
        float fovYDegrees = 60.0f;
        float nearClip = 0.1f;
        float farClip = 10000.0f;
        float sceneGamma = 2.2f;
    };

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat, std::uint32_t frameSlots,
                    std::string& error);
    bool ready() const { return compositePipeline_ != VK_NULL_HANDLE; }
    // The render extent; the caller has waited for the device when it changes.
    bool resize(VkExtent2D extent, std::string& error);
    void shutdown();

    // Outside a rendering scope; `colour` in COLOR_ATTACHMENT_OPTIMAL on entry and exit (SAMPLED usage),
    // `depthView` readable in `depthLayout` throughout.
    void record(VkCommandBuffer cmd, std::uint32_t slot, VkImage colour, VkImageView colourView, VkImageView depthView,
                VkImageLayout depthLayout, const Camera& camera, const DepthOfField& settings);

    // The thin-lens CoC scale for a render height (pixels of radius per unit of (z - focus) / z).
    static float cocScale(const DepthOfField& settings, float fovYDegrees, float heightPixels);

private:
    struct Target {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView view = VK_NULL_HANDLE;
    };
    struct SlotSets {
        VkDescriptorSet prefilter = VK_NULL_HANDLE; // scene, depth
        VkDescriptorSet composite = VK_NULL_HANDLE; // blur, depth
        VkImageView colourView = VK_NULL_HANDLE;
        VkImageView depthView = VK_NULL_HANDLE;
    };
    VkPipeline makePipeline(const std::uint32_t* code, std::size_t bytes, VkPipelineLayout layout, VkFormat format,
                            bool blend);
    bool createTarget(Target& target, VkExtent2D extent, std::string& error);
    void destroyTarget(Target& target);
    void writeSet(VkDescriptorSet set, std::uint32_t binding, VkSampler sampler, VkImageView view, VkImageLayout layout);

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkFormat colourFormat_ = VK_FORMAT_UNDEFINED;
    VkFormat halfFormat_ = VK_FORMAT_R16G16B16A16_SFLOAT;
    std::uint32_t slots_ = 1;
    VkExtent2D extent_{};
    VkExtent2D half_{};
    VkSampler linear_ = VK_NULL_HANDLE;
    VkSampler nearest_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout layout1_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout layout2_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout1_ = VK_NULL_HANDLE;
    VkPipelineLayout pipelineLayout2_ = VK_NULL_HANDLE;
    VkPipeline prefilterPipeline_ = VK_NULL_HANDLE;
    VkPipeline gatherPipeline_ = VK_NULL_HANDLE;
    VkPipeline compositePipeline_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    std::vector<SlotSets> slotSets_;
    VkDescriptorSet gatherSet_ = VK_NULL_HANDLE;
    Target halfScene_;
    Target blur_;
};

} // namespace ke
