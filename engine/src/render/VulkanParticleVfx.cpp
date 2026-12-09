// Remaster particles: set 5 of the particle fragment shader (see VulkanParticleVfx.h).

#include "render/VulkanParticleVfx.h"
#include "render/ShaderInterface.h"
#include "render/VulkanRelight.h"
#include "render/VulkanScene.h"

#include "core/Log.h"
#include "kotor/Relight.h"
#include "kotor/SceneLight.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace ke {

namespace {

constexpr int kMaxLights = 8;

struct VfxFrame {
    float invViewProj[16];
    float eyeTime[4];
    float forward[4];
    float right[4];
    float up[4];
    float sunDirection[4];
    float sunColour[4];
    float ambientColour[4];
    float skyColour[4];
    float lightPosition[kMaxLights][4];
    float lightColour[kMaxLights][4];
    // The relight key light's shadow cascades (VulkanRelight), for the ambient spores: world -> shadow clip, the
    // view distance where each cascade ends (w: where the shadows end), x: 1 when bound this frame.
    float shadowViewProj[3][16];
    float shadowSplit[4];
    float shadowParams[4];
};
static_assert(sizeof(VfxFrame) == shader_interface::kVfxParticleFragSet5Binding1BlockBytes);

void set4(float* out, kotor::Vec3 v, float w)
{
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    out[3] = w;
}

void inverse(const float* m, float* out)
{
    float inv[16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    const float det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    for (int i = 0; i < 16; ++i) {
        out[i] = std::fabs(det) < 1e-30f ? 0.0f : inv[i] / det;
    }
}

} // namespace

bool VulkanParticleVfx::wanted(const kotor::Scene* scene)
{
    return scene != nullptr && kotor::particleVfxForDraw(*scene) != nullptr;
}

bool VulkanParticleVfx::initialize(VkDevice device, VkPhysicalDevice physicalDevice, std::uint32_t frameSlots,
                                   std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    slots_ = std::max(frameSlots, 1u);
    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    samplerInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(particles) failed";
        return false;
    }
    // Binding 2 (the relight shadow cascades) is written only on relit frames: partially bound, read only when the
    // block says it is there.
    VkPhysicalDeviceVulkan12Features features12{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES};
    VkPhysicalDeviceFeatures2 features2{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
    features2.pNext = &features12;
    vkGetPhysicalDeviceFeatures2(physicalDevice_, &features2);
    if (features12.descriptorBindingPartiallyBound != VK_TRUE) {
        error = "descriptorBindingPartiallyBound unsupported (particles)";
        return false;
    }
    VkDescriptorSetLayoutBinding bindings[3]{};
    bindings[0].binding = 0;
    bindings[0].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    bindings[0].descriptorCount = 1;
    bindings[0].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    bindings[1] = bindings[0];
    bindings[1].binding = 1;
    bindings[1].descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
    bindings[2] = bindings[0];
    bindings[2].binding = 2;
    const VkDescriptorBindingFlags bindingFlags[3] = {0, 0, VK_DESCRIPTOR_BINDING_PARTIALLY_BOUND_BIT};
    VkDescriptorSetLayoutBindingFlagsCreateInfo flagInfo{};
    flagInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_BINDING_FLAGS_CREATE_INFO;
    flagInfo.bindingCount = 3;
    flagInfo.pBindingFlags = bindingFlags;
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.pNext = &flagInfo;
    layoutInfo.bindingCount = 3;
    layoutInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout_) != VK_SUCCESS) {
        setLayout_ = VK_NULL_HANDLE;
        error = "vkCreateDescriptorSetLayout(particles) failed";
        return false;
    }
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    const VkDeviceSize align = std::max<VkDeviceSize>(properties.limits.minUniformBufferOffsetAlignment, 16u);
    uniformStride_ = (sizeof(VfxFrame) + align - 1u) / align * align;
    VkBufferCreateInfo bufferInfo{};
    bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bufferInfo.size = uniformStride_ * slots_;
    bufferInfo.usage = VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT;
    bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_, &bufferInfo, nullptr, &uniforms_) != VK_SUCCESS) {
        uniforms_ = VK_NULL_HANDLE;
        error = "vkCreateBuffer(particles) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetBufferMemoryRequirements(device_, uniforms_, &requirements);
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    std::uint32_t type = UINT32_MAX;
    const VkMemoryPropertyFlags host = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
    for (std::uint32_t i = 0; i < memory.memoryTypeCount && type == UINT32_MAX; ++i) {
        if ((requirements.memoryTypeBits & (1u << i)) != 0 && (memory.memoryTypes[i].propertyFlags & host) == host) {
            type = i;
        }
    }
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = type;
    if (type == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &uniformMemory_) != VK_SUCCESS) {
        uniformMemory_ = VK_NULL_HANDLE;
        error = "vkAllocateMemory(particles) failed";
        return false;
    }
    vkBindBufferMemory(device_, uniforms_, uniformMemory_, 0);
    const VkDescriptorPoolSize sizes[2] = {{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, slots_ * 2u},
                                           {VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, slots_}};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = slots_;
    poolInfo.poolSizeCount = 2;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        pool_ = VK_NULL_HANDLE;
        error = "vkCreateDescriptorPool(particles) failed";
        return false;
    }
    slotState_.assign(slots_, SlotState{});
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        VkDescriptorSetAllocateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        info.descriptorPool = pool_;
        info.descriptorSetCount = 1;
        info.pSetLayouts = &setLayout_;
        if (vkAllocateDescriptorSets(device_, &info, &slotState_[slot].set) != VK_SUCCESS) {
            error = "vkAllocateDescriptorSets(particles) failed";
            return false;
        }
        const VkDescriptorBufferInfo buffer{uniforms_, uniformStride_ * slot, sizeof(VfxFrame)};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = slotState_[slot].set;
        write.dstBinding = 1;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
        write.pBufferInfo = &buffer;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    }
    if (vkMapMemory(device_, uniformMemory_, 0, VK_WHOLE_SIZE, 0, &uniformMapped_) != VK_SUCCESS) {
        uniformMapped_ = nullptr;
        error = "vkMapMemory(particles) failed";
        return false;
    }
    return true;
}

VkDescriptorSet VulkanParticleVfx::prepare(std::uint32_t slot, const kotor::Scene& scene, const SceneCamera& camera,
                                           const SceneMotion& motion, VkExtent2D extent, VkImageView depthView,
                                           const VulkanRelight* relight)
{
    const kotor::ParticleVfxSettings* settings = kotor::particleVfxForDraw(scene);
    if (!ready() || settings == nullptr || slot >= slotState_.size() || depthView == VK_NULL_HANDLE) {
        return VK_NULL_HANDLE;
    }
    SlotState& state = slotState_[slot];
    if (state.depthView != depthView) {
        const VkDescriptorImageInfo depth{nearest_, depthView, VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = state.set;
        write.dstBinding = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &depth;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        state.depthView = depthView;
    }
    VfxFrame block{};
    if (relight != nullptr && relight->shadowArrayView() != VK_NULL_HANDLE) {
        if (state.shadowView != relight->shadowArrayView()) {
            const VkDescriptorImageInfo shadow{relight->shadowCompareSampler(), relight->shadowArrayView(),
                                               VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
            VkWriteDescriptorSet write{};
            write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            write.dstSet = state.set;
            write.dstBinding = 2;
            write.descriptorCount = 1;
            write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
            write.pImageInfo = &shadow;
            vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
            state.shadowView = relight->shadowArrayView();
        }
        const VulkanRelight::FrameBlock& lit = relight->frameBlock();
        for (int c = 0; c < 3; ++c) {
            std::memcpy(block.shadowViewProj[c], lit.cascadeViewProj[c], sizeof(block.shadowViewProj[c]));
        }
        std::memcpy(block.shadowSplit, lit.cascadeSplit, sizeof(block.shadowSplit));
        block.shadowParams[0] = lit.keyRadiance[3] > 0.5f ? 1.0f : 0.0f;
    }
    inverse(motion.viewProjection, block.invViewProj);
    const kotor::Vec3 forward = kotor::normalize(camera.forward);
    const kotor::Vec3 right = kotor::normalize(kotor::cross(forward, camera.up));
    const kotor::Vec3 up = kotor::cross(right, forward);
    set4(block.eyeTime, camera.eye, std::fmod(scene.clock, 3600.0f));
    set4(block.right, right, static_cast<float>(std::max(extent.width, 1u)));
    set4(block.up, up, static_cast<float>(std::max(extent.height, 1u)));
    // The sun: on outdoors (a time of day, or a file that places the sun) unless the file says otherwise.
    const bool outdoors = scene.relight != nullptr || (scene.sceneLight != nullptr && scene.sceneLight->hasSun);
    const float sunShare = settings->sun.value_or(outdoors ? 1.0f : 0.0f);
    kotor::Vec3 sunColour = scene.diffuse;
    kotor::Vec3 sky = scene.ambient * 0.3f;
    if (scene.relight != nullptr) {
        // Display-referred like the particles' own colours.
        const auto display = [](kotor::Vec3 c) {
            return kotor::Vec3{std::pow(std::max(c.x, 0.0f), 1.0f / 2.2f), std::pow(std::max(c.y, 0.0f), 1.0f / 2.2f),
                               std::pow(std::max(c.z, 0.0f), 1.0f / 2.2f)};
        };
        sunColour = display(scene.relight->sky.keyRadiance);
        sky = display(scene.relight->sky.skyRadiance) * 0.5f;
    }
    set4(block.sunDirection, kotor::normalize(kotor::sunDirection(scene)), sunShare);
    set4(block.sunColour, sunColour, 0.0f);
    set4(block.ambientColour, scene.ambient, 0.0f);
    set4(block.skyColour, sky, 0.0f);

    // The nearest lights: the particles' own (fire, sparks) first, then the area's.
    const kotor::ParticleVfxFrame frame = kotor::gatherParticleVfx(scene, camera.eye);
    int count = 0;
    for (const kotor::ParticleLight& light : frame.lights) {
        if (count >= kMaxLights) {
            break;
        }
        set4(block.lightPosition[count], light.position, light.radius);
        set4(block.lightColour[count], light.colour, 0.0f);
        ++count;
    }
    std::vector<std::pair<float, std::size_t>> order;
    for (std::size_t i = 0; i < scene.lights.size(); ++i) {
        const kotor::Scene::WorldLight& light = scene.lights[i];
        if (light.ambientOnly || light.radius <= 0.0f || light.multiplier <= 0.0f) {
            continue;
        }
        order.emplace_back(kotor::length(light.position - camera.eye) - light.radius, i);
    }
    std::sort(order.begin(), order.end());
    for (const auto& [distance, index] : order) {
        (void)distance;
        if (count >= kMaxLights) {
            break;
        }
        const kotor::Scene::WorldLight& light = scene.lights[index];
        set4(block.lightPosition[count], light.position, light.radius);
        set4(block.lightColour[count], light.colour * light.multiplier, 0.0f);
        ++count;
    }
    set4(block.forward, forward, static_cast<float>(count));
    std::memcpy(static_cast<char*>(uniformMapped_) + uniformStride_ * slot, &block, sizeof(block));
    if (loggedModule_ != scene.module) {
        loggedTextures_.clear();
    }
    // Each emitter texture once, with the kind it is drawn as (tuning: which retail effects a scene has).
    for (const kotor::EmitterInstance& emitter : scene.emitters) {
        if (emitter.particles.empty() || emitter.texture >= scene.textures.size()) {
            continue;
        }
        const std::string& name = scene.textures[emitter.texture].name;
        if (std::find(loggedTextures_.begin(), loggedTextures_.end(), name) != loggedTextures_.end()) {
            continue;
        }
        loggedTextures_.push_back(name);
        static constexpr const char* kKinds[] = {"other", "smoke", "fire", "spark", "glow"};
        const kotor::ParticleLook look = kotor::particleLook(name, kotor::emitterBlend(emitter.header.blend));
        logInfo(concat("Remaster particles: emitter ", emitter.node, " texture ", name, " blend ", emitter.header.blend,
                       " render ", emitter.header.render, " -> ", kKinds[static_cast<int>(look.kind)],
                       look.lit ? " lit" : "", look.emissive ? " emissive" : "", look.billow ? " billow" : ""));
    }
    if (loggedModule_ != scene.module) {
        loggedModule_ = scene.module;
        logInfo(concat("Remaster particles for ", scene.module, ": soft ", settings->soft, " m, lit ", settings->lit,
                       ", sun share ", sunShare, ", emissive x", settings->emissive, ", billow ", settings->motion,
                       ", lights ", settings->lights ? "on" : "off", ", haze density x", settings->volumetric));
    }
    return state.set;
}

void VulkanParticleVfx::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (uniformMapped_ != nullptr) {
        vkUnmapMemory(device_, uniformMemory_);
        uniformMapped_ = nullptr;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    if (uniforms_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, uniforms_, nullptr);
        uniforms_ = VK_NULL_HANDLE;
    }
    if (uniformMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, uniformMemory_, nullptr);
        uniformMemory_ = VK_NULL_HANDLE;
    }
    if (setLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
        setLayout_ = VK_NULL_HANDLE;
    }
    if (nearest_ != VK_NULL_HANDLE) {
        vkDestroySampler(device_, nearest_, nullptr);
        nearest_ = VK_NULL_HANDLE;
    }
    slotState_.clear();
    loggedModule_.clear();
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
