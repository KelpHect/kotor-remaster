#pragma once

// Remaster particles (lane vfx, Vulkan only, docs/remaster/vfx.md): the frame data the particle fragment shader
// (shaders/vfx_particle.frag) reads in set 5 (the scene depth and a block with the camera, the sun, the ambient and
// the nearest lights), built once a scene's light file asks for "particles". VulkanScene draws retail's emitter
// sprites with its own pipelines and that shader (VulkanScene::enableParticleVfx); the backend breaks the scene pass
// around them so the depth is read-only while they draw (soft particles).

#include "kotor/ParticleVfx.h"
#include "render/SceneView.h"

#include <volk.h>

#include <cstdint>
#include <string>
#include <vector>

namespace ke {

struct SceneMotion;
class VulkanRelight;

class VulkanParticleVfx {
public:
    static bool wanted(const kotor::Scene* scene);

    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, std::uint32_t frameSlots, std::string& error);
    bool ready() const { return setLayout_ != VK_NULL_HANDLE && uniformMapped_ != nullptr; }
    VkDescriptorSetLayout setLayout() const { return setLayout_; }
    void shutdown();

    // This frame's set: the depth view (read in DEPTH_STENCIL_READ_ONLY_OPTIMAL) and the block.
    VkDescriptorSet prepare(std::uint32_t slot, const kotor::Scene& scene, const SceneCamera& camera,
                            const SceneMotion& motion, VkExtent2D extent, VkImageView depthView,
                            const VulkanRelight* relight = nullptr);

private:
    struct SlotState {
        VkDescriptorSet set = VK_NULL_HANDLE;
        VkImageView depthView = VK_NULL_HANDLE;
        VkImageView shadowView = VK_NULL_HANDLE;
    };
    VkDevice device_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    std::uint32_t slots_ = 1;
    VkSampler nearest_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout setLayout_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    VkBuffer uniforms_ = VK_NULL_HANDLE;
    VkDeviceMemory uniformMemory_ = VK_NULL_HANDLE;
    void* uniformMapped_ = nullptr;
    VkDeviceSize uniformStride_ = 0;
    std::vector<SlotState> slotState_;
    std::string loggedModule_;
    std::vector<std::string> loggedTextures_;
};

} // namespace ke
