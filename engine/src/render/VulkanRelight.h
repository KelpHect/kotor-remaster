#pragma once

#include "kotor/Formats.h"
#include "render/SceneView.h"

#include <volk.h>

#include <array>
#include <cstdint>
#include <string>
#include <vector>

namespace ke {

class VulkanScene;

// Remaster relight mode (lane relight, Vulkan only, docs/remaster/relight.md). A scene light file with a
// "relight" block lights the world live instead of by its baked lightmaps: the key light (the sun, or the moon at
// night, kotor/Relight.h) through cascaded shadow maps with PCSS soft shadows, a sky / ground hemisphere, the
// file's and the area's point and spot lights, and a GGX lobe. The scene pass draws with scene_relight.frag
// (VulkanScene::enableRelight); this class owns its set 5: the frame block and the shadow cascades.
//
// Records nothing for a scene without the block: the remaster frame stays as it was.
class VulkanRelight {
public:
    // The frame block (relight.glsl RelightFrame, std140). Public so the ray tracer can read the same sky
    // (sky / ground radiance) when its GI replaces the hemisphere.
    static constexpr std::size_t kLights = 32;
    static constexpr std::uint32_t kCascades = 3;
    struct FrameBlock {
        float cascadeViewProj[4][16];
        float cascadeSplit[4];
        float cascadeTexel[4]; // w: 2^-exposure of the scene file (the object fill)
        float cascadeDepth[4];
        float keyDirection[4];
        float keyRadiance[4];
        float skyRadiance[4];
        float groundRadiance[4];
        float eye[4];
        float params[4];
        float lightPosition[kLights][4];
        float lightColour[kLights][4];
        float lightSpot[kLights][4];
        float lightCone[kLights][4];
        float gi[4]; // x 1: the ray-traced GI is bound (attachGi), y its strength
        // The glowing batches' emission now (VulkanScene::relightEmitters, slot = motion.w's emitter - 1): strength,
        // luminance threshold, chroma (1/0), unused.
        float emitters[128][4];
    };

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkDescriptorSetLayout textureSetLayout,
                    std::uint32_t frameSlots, std::string& error);
    void shutdown();
    bool ready() const { return shadowPipeline_ != VK_NULL_HANDLE; }
    // Set 5 of the relight scene pipelines.
    VkDescriptorSetLayout setLayout() const { return setLayout_; }

    // Whether the scene asks for relight (a scene light file with a "relight" block).
    static bool wanted(const kotor::Scene* scene);
    // Outside a rendering scope, before the scene pass: the frame block and the shadow cascades. Returns the set
    // to bind as set 5, or VK_NULL_HANDLE when this frame is not relit.
    VkDescriptorSet prepare(VkCommandBuffer cmd, std::uint32_t slot, const kotor::Scene& scene,
                            const SceneCamera& camera, VkExtent2D extent, const VulkanScene& sceneRenderer);
    // This frame's block (after prepare), for other passes that light with the same sky.
    const FrameBlock& frameBlock() const { return block_; }
    // The key light's shadow cascades (a 2D array, SHADER_READ_ONLY after prepare) and their compare sampler, for
    // other passes (the particles' spores); null before the first relit frame.
    VkImageView shadowArrayView() const { return shadowInitialized_ ? shadow_.arrayView : VK_NULL_HANDLE; }
    VkSampler shadowCompareSampler() const { return compareSampler_; }
    // After prepare and the ray tracer's screen passes, before the scene pass: the relit surfaces take this frame's
    // ray-traced GI (rt_gi.comp, denoised; both images in GENERAL) in place of the unoccluded sky hemisphere.
    void attachGi(std::uint32_t slot, VkImageView gi, VkImageView depth, float strength);

private:
    struct Image {
        VkImage image = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkImageView arrayView = VK_NULL_HANDLE;
        std::array<VkImageView, kCascades> layerViews{};
    };
    struct ShadowPush {
        float viewProj[16];
        float modelRows[12];
        float alpha[4];
    };

    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const;
    bool createShadowImage(std::string& error);
    bool createPipeline(std::string& error);
    void fillBlock(const kotor::Scene& scene, const SceneCamera& camera, VkExtent2D extent);
    void renderCascades(VkCommandBuffer cmd, const kotor::Scene& scene, const VulkanScene& sceneRenderer);
    void writeGiImages(std::uint32_t slot, VkImageView gi, VkImageView depth, VkImageLayout layout);
    void detachGi(std::uint32_t slot);

    static constexpr std::uint32_t kBindings = 5;

    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    std::uint32_t slots_ = 0;
    std::uint32_t shadowSize_ = 2048;
    int debugView_ = 0;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkPipelineLayout shadowLayout_ = VK_NULL_HANDLE;
    VkPipeline shadowPipeline_ = VK_NULL_HANDLE;
    VkSampler compareSampler_ = VK_NULL_HANDLE;
    VkSampler depthSampler_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    std::vector<VkDescriptorSet> sets_;
    std::vector<VkBuffer> buffers_;
    std::vector<VkDeviceMemory> memory_;
    std::vector<void*> mapped_;
    std::vector<bool> giAttached_;
    Image shadow_;
    bool shadowInitialized_ = false;
    FrameBlock block_{};
    bool keyLights_ = false;
    std::uint64_t frameIndex_ = 0;
    const void* loggedFor_ = nullptr;

    static constexpr VkFormat kShadowFormat = VK_FORMAT_D32_SFLOAT;
};

} // namespace ke
