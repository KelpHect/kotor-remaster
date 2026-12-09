// Remaster relight mode: the frame block and the key light's shadow cascades (see VulkanRelight.h).

#include "render/VulkanRelight.h"
#include "render/ShaderInterface.h"
#include "render/VulkanRelightShaders.h"
#include "render/SaberLights.h"
#include "render/VulkanScene.h"

#include "core/Log.h"
#include "kotor/Relight.h"
#include "kotor/SceneLight.h"

#include <SDL3/SDL.h>

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <cstddef>
#include <cstring>
#include <string_view>
#include <utility>

namespace ke {

namespace {

static_assert(sizeof(VulkanRelight::FrameBlock) == shader_interface::kSceneRelightFragSet5Binding0BlockBytes);
static_assert(VulkanRelight::kLights == 32 && VulkanRelight::kCascades == 3, "relight.glsl kRelightLights, kRelightCascades");

constexpr float kNearSplit = 0.5f;      // metres: where the first cascade starts
constexpr float kSplitBlend = 0.7f;     // practical split scheme: share of the logarithmic split
constexpr float kCasterReach = 120.0f;  // metres toward the light beyond a cascade's sphere that still cast into it
constexpr float kSecondSunReach = 90.0f; // metres of view the second sun's shadow map covers (lane worlds)
constexpr float kLightSize = 0.02f;     // tan of the key light's apparent radius at softness 1 (PCSS)
constexpr float kRetailLightSize = 0.25f; // an area light's source size, a share of its radius (soft near field)

// What a blade or hologram light gives the relit scene over its RT strength (tuned on danm14aa at night).
constexpr float kRelightSaberGain = 8.0f;
constexpr float kRelightSaberReach = 2.4f; // x the light's reach: at night the blade is the key light around its bearer
float toLinear(float c) { return std::pow(std::max(c, 0.0f), 2.2f); }
kotor::Vec3 toLinear(kotor::Vec3 c) { return {toLinear(c.x), toLinear(c.y), toLinear(c.z)}; }

void set4(float* out, kotor::Vec3 v, float w)
{
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    out[3] = w;
}

void imageBarrier(VkCommandBuffer cmd, VkImage image, VkImageLayout from, VkImageLayout to, VkPipelineStageFlags srcStage,
                  VkAccessFlags srcAccess, VkPipelineStageFlags dstStage, VkAccessFlags dstAccess)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = from;
    barrier.newLayout = to;
    barrier.srcAccessMask = srcAccess;
    barrier.dstAccessMask = dstAccess;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT, 0, 1, 0, VulkanRelight::kShadowLayers};
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
}

// A directional light's orthographic shadow transform around a bounding sphere (column major: x = side / r,
// y = up / r, depth = (cz + R - l . p) / 2R), its centre snapped to the map's texels so the edges do not crawl as the
// view moves. Returns the metres per unit of shadow depth.
float lightOrtho(kotor::Vec3 l, kotor::Vec3 centre, float radius, float texel, float* m)
{
    const kotor::Vec3 forward = l * -1.0f;
    const kotor::Vec3 up = std::fabs(l.z) > 0.99f ? kotor::Vec3{0.0f, 1.0f, 0.0f} : kotor::Vec3{0.0f, 0.0f, 1.0f};
    const kotor::Vec3 side = kotor::normalize(kotor::cross(forward, up));
    const kotor::Vec3 lightUp = kotor::cross(side, forward);
    const float cx = std::floor(kotor::dot(side, centre) / texel) * texel;
    const float cy = std::floor(kotor::dot(lightUp, centre) / texel) * texel;
    const float cz = kotor::dot(l, centre);
    const float range = radius + kCasterReach;
    std::fill(m, m + 16, 0.0f);
    m[0] = side.x / radius;
    m[4] = side.y / radius;
    m[8] = side.z / radius;
    m[12] = -cx / radius;
    m[1] = lightUp.x / radius;
    m[5] = lightUp.y / radius;
    m[9] = lightUp.z / radius;
    m[13] = -cy / radius;
    m[2] = -l.x / (2.0f * range);
    m[6] = -l.y / (2.0f * range);
    m[10] = -l.z / (2.0f * range);
    m[14] = (cz + range) / (2.0f * range);
    m[15] = 1.0f;
    return 2.0f * range;
}

int debugViewFromEnvironment()
{
    const char* value = SDL_getenv("KOTOR_RELIGHT_DEBUG");
    if (value == nullptr) {
        return 0;
    }
    const std::string_view view(value);
    return view == "shadow" ? 1 : view == "cascades" ? 2 : view == "light" ? 3 : view == "relit" ? 4 : view == "fill" ? 5 : 0;
}

bool skyRoom(const kotor::Scene& scene, std::int32_t room)
{
    if (room < 0 || static_cast<std::size_t>(room) >= scene.rooms.size()) {
        return false;
    }
    const std::string& name = scene.rooms[static_cast<std::size_t>(room)].room;
    return name.size() > 4u && std::equal(name.end() - 4, name.end(), "_sky", [](char a, char b) {
               return std::tolower(static_cast<unsigned char>(a)) == b;
           });
}

} // namespace

std::uint32_t VulkanRelight::findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
{
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
        if ((typeBits & (1u << i)) != 0 && (memory.memoryTypes[i].propertyFlags & properties) == properties) {
            return i;
        }
    }
    return 0;
}

bool VulkanRelight::wanted(const kotor::Scene* scene)
{
    return scene != nullptr && scene->relight != nullptr && scene->relight->relight;
}

bool VulkanRelight::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkDescriptorSetLayout textureSetLayout,
                               std::uint32_t frameSlots, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    slots_ = std::max(frameSlots, 1u);
    debugView_ = debugViewFromEnvironment();
    if (const char* size = SDL_getenv("KOTOR_RELIGHT_SHADOW_SIZE"); size != nullptr) {
        shadowSize_ = std::clamp<std::uint32_t>(static_cast<std::uint32_t>(std::atoi(size)), 256u, 8192u);
    }

    VkFormatProperties depthSupport{};
    vkGetPhysicalDeviceFormatProperties(physicalDevice_, kShadowFormat, &depthSupport);
    const VkFormatFeatureFlags needed = VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT;
    if ((depthSupport.optimalTilingFeatures & needed) != needed) {
        error = "D32_SFLOAT cannot be a sampled depth attachment";
        return false;
    }
    const bool linearCompare = (depthSupport.optimalTilingFeatures & VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT) != 0;
    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    samplerInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &depthSampler_) != VK_SUCCESS) {
        error = "vkCreateSampler(relight) failed";
        return false;
    }
    // Hardware 2x2 PCF under every filter tap where the device filters depth compares.
    samplerInfo.magFilter = linearCompare ? VK_FILTER_LINEAR : VK_FILTER_NEAREST;
    samplerInfo.minFilter = samplerInfo.magFilter;
    samplerInfo.compareEnable = VK_TRUE;
    samplerInfo.compareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &compareSampler_) != VK_SUCCESS) {
        error = "vkCreateSampler(relight shadow) failed";
        return false;
    }

    // Set 5: 0 the frame block, 1 the cascades with a depth compare, 2 the cascades' depth (the blocker search),
    // 3 the ray-traced GI and 4 the depth of the G-buffer it was traced from (attachGi; placeholders without it).
    VkDescriptorSetLayoutBinding bindings[kBindings]{};
    const VkDescriptorType types[kBindings] = {VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                                               VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                                               VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER};
    for (std::uint32_t i = 0; i < kBindings; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = types[i];
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = kBindings;
    layoutInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(relight) failed";
        return false;
    }
    VkPushConstantRange push{VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(ShadowPush)};
    static_assert(sizeof(ShadowPush) == shader_interface::kRelightShadowVertPushConstantBytes);
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 1;
    pipelineLayoutInfo.pSetLayouts = &textureSetLayout;
    pipelineLayoutInfo.pushConstantRangeCount = 1;
    pipelineLayoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &shadowLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(relight shadow) failed";
        return false;
    }
    if (!createShadowImage(error) || !createPipeline(error)) {
        return false;
    }

    giAttached_.assign(slots_, false);
    buffers_.assign(slots_, VK_NULL_HANDLE);
    memory_.assign(slots_, VK_NULL_HANDLE);
    mapped_.assign(slots_, nullptr);
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        VkBufferCreateInfo bufferInfo{};
        bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bufferInfo.size = sizeof(FrameBlock);
        bufferInfo.usage = VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT;
        bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        if (vkCreateBuffer(device_, &bufferInfo, nullptr, &buffers_[slot]) != VK_SUCCESS) {
            error = "vkCreateBuffer(relight frame) failed";
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device_, buffers_[slot], &requirements);
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                                                                                   | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        if (vkAllocateMemory(device_, &allocate, nullptr, &memory_[slot]) != VK_SUCCESS
            || vkBindBufferMemory(device_, buffers_[slot], memory_[slot], 0) != VK_SUCCESS
            || vkMapMemory(device_, memory_[slot], 0, VK_WHOLE_SIZE, 0, &mapped_[slot]) != VK_SUCCESS) {
            error = "relight frame block memory failed";
            return false;
        }
    }
    const VkDescriptorPoolSize sizes[2] = {{VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, slots_},
                                           {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, (kBindings - 1u) * slots_}};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = slots_;
    poolInfo.poolSizeCount = 2;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "vkCreateDescriptorPool(relight) failed";
        return false;
    }
    sets_.assign(slots_, VK_NULL_HANDLE);
    const std::vector<VkDescriptorSetLayout> layouts(slots_, setLayout_);
    VkDescriptorSetAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    allocate.descriptorPool = pool_;
    allocate.descriptorSetCount = slots_;
    allocate.pSetLayouts = layouts.data();
    if (vkAllocateDescriptorSets(device_, &allocate, sets_.data()) != VK_SUCCESS) {
        error = "vkAllocateDescriptorSets(relight) failed";
        return false;
    }
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        const VkDescriptorBufferInfo bufferInfo{buffers_[slot], 0, sizeof(FrameBlock)};
        const VkDescriptorImageInfo compare{compareSampler_, shadow_.arrayView, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        const VkDescriptorImageInfo depth{depthSampler_, shadow_.arrayView, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        VkWriteDescriptorSet writes[3]{};
        for (std::uint32_t i = 0; i < 3; ++i) {
            writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            writes[i].dstSet = sets_[slot];
            writes[i].dstBinding = i;
            writes[i].descriptorCount = 1;
            writes[i].descriptorType = types[i];
        }
        writes[0].pBufferInfo = &bufferInfo;
        writes[1].pImageInfo = &compare;
        writes[2].pImageInfo = &depth;
        vkUpdateDescriptorSets(device_, 3, writes, 0, nullptr);
        detachGi(slot);
    }
    logInfo(concat("Remaster relight: ready, ", kCascades, " shadow cascades of ", shadowSize_, "x", shadowSize_,
                   linearCompare ? "" : " (no filtered depth compare)",
                   debugView_ != 0 ? concat(", debug view ", debugView_) : std::string()));
    return true;
}

bool VulkanRelight::createShadowImage(std::string& error)
{
    VkImageCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.imageType = VK_IMAGE_TYPE_2D;
    info.extent = {shadowSize_, shadowSize_, 1};
    info.mipLevels = 1;
    info.arrayLayers = kShadowLayers;
    info.format = kShadowFormat;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    info.usage = VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &info, nullptr, &shadow_.image) != VK_SUCCESS) {
        error = "vkCreateImage(relight shadow) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, shadow_.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (vkAllocateMemory(device_, &allocate, nullptr, &shadow_.memory) != VK_SUCCESS
        || vkBindImageMemory(device_, shadow_.image, shadow_.memory, 0) != VK_SUCCESS) {
        error = "relight shadow memory failed";
        return false;
    }
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = shadow_.image;
    view.viewType = VK_IMAGE_VIEW_TYPE_2D_ARRAY;
    view.format = kShadowFormat;
    view.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT, 0, 1, 0, kShadowLayers};
    if (vkCreateImageView(device_, &view, nullptr, &shadow_.arrayView) != VK_SUCCESS) {
        error = "vkCreateImageView(relight shadow) failed";
        return false;
    }
    view.viewType = VK_IMAGE_VIEW_TYPE_2D;
    for (std::uint32_t layer = 0; layer < kShadowLayers; ++layer) {
        view.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT, 0, 1, layer, 1};
        if (vkCreateImageView(device_, &view, nullptr, &shadow_.layerViews[layer]) != VK_SUCCESS) {
            error = "vkCreateImageView(relight cascade) failed";
            return false;
        }
    }
    return true;
}

bool VulkanRelight::createPipeline(std::string& error)
{
    const auto module = [&](const std::uint32_t* code, std::size_t bytes) {
        VkShaderModuleCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
        info.codeSize = bytes;
        info.pCode = code;
        VkShaderModule made = VK_NULL_HANDLE;
        vkCreateShaderModule(device_, &info, nullptr, &made);
        return made;
    };
    const VkShaderModule vert = module(kRelightShadowVertSpv, sizeof(kRelightShadowVertSpv));
    const VkShaderModule frag = module(kRelightShadowFragSpv, sizeof(kRelightShadowFragSpv));
    bool ok = vert != VK_NULL_HANDLE && frag != VK_NULL_HANDLE;
    if (ok) {
        VkPipelineShaderStageCreateInfo stages[2]{};
        stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
        stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
        stages[0].module = vert;
        stages[0].pName = "main";
        stages[1] = stages[0];
        stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
        stages[1].module = frag;
        VkVertexInputBindingDescription binding{0, sizeof(kotor::SceneVertex), VK_VERTEX_INPUT_RATE_VERTEX};
        VkVertexInputAttributeDescription attributes[2]{};
        attributes[0] = {0, 0, VK_FORMAT_R32G32B32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, position))};
        attributes[1] = {1, 0, VK_FORMAT_R32G32_SFLOAT, static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, uv))};
        VkPipelineVertexInputStateCreateInfo vertexInput{};
        vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
        vertexInput.vertexBindingDescriptionCount = 1;
        vertexInput.pVertexBindingDescriptions = &binding;
        vertexInput.vertexAttributeDescriptionCount = 2;
        vertexInput.pVertexAttributeDescriptions = attributes;
        VkPipelineInputAssemblyStateCreateInfo assembly{};
        assembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
        assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
        VkPipelineViewportStateCreateInfo viewport{};
        viewport.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
        viewport.viewportCount = 1;
        viewport.scissorCount = 1;
        // Both faces (open room shells and cards cast from either side); a slope bias against acne where the
        // light grazes.
        VkPipelineRasterizationStateCreateInfo raster{};
        raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
        raster.polygonMode = VK_POLYGON_MODE_FILL;
        raster.cullMode = VK_CULL_MODE_NONE;
        raster.lineWidth = 1.0f;
        raster.depthBiasEnable = VK_TRUE;
        raster.depthBiasSlopeFactor = 1.5f;
        raster.depthBiasConstantFactor = 1.0f;
        VkPipelineMultisampleStateCreateInfo multisample{};
        multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
        multisample.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
        VkPipelineDepthStencilStateCreateInfo depth{};
        depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
        depth.depthTestEnable = VK_TRUE;
        depth.depthWriteEnable = VK_TRUE;
        depth.depthCompareOp = VK_COMPARE_OP_LESS;
        VkPipelineColorBlendStateCreateInfo blend{};
        blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dynamic{};
        dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
        dynamic.dynamicStateCount = 2;
        dynamic.pDynamicStates = dynamicStates;
        VkPipelineRenderingCreateInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        rendering.depthAttachmentFormat = kShadowFormat;
        VkGraphicsPipelineCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
        info.pNext = &rendering;
        info.stageCount = 2;
        info.pStages = stages;
        info.pVertexInputState = &vertexInput;
        info.pInputAssemblyState = &assembly;
        info.pViewportState = &viewport;
        info.pRasterizationState = &raster;
        info.pMultisampleState = &multisample;
        info.pDepthStencilState = &depth;
        info.pColorBlendState = &blend;
        info.pDynamicState = &dynamic;
        info.layout = shadowLayout_;
        ok = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &shadowPipeline_) == VK_SUCCESS;
    }
    for (VkShaderModule made : {vert, frag}) {
        if (made != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, made, nullptr);
        }
    }
    if (!ok) {
        error = "relight shadow pipeline could not be created";
    }
    return ok;
}

void VulkanRelight::fillBlock(const kotor::Scene& scene, const SceneCamera& camera, VkExtent2D extent)
{
    const kotor::SceneRelight& state = *scene.relight;
    const kotor::RelightSettings& s = state.settings;
    const kotor::SkyState& sky = state.sky;
    FrameBlock block{};

    // Key light and cascades: bounding spheres of the view's slices (stable as the camera turns), their centres
    // snapped to the map's texels so the edges do not crawl as it moves.
    const kotor::Vec3 l = kotor::normalize(sky.keyDirection);
    const float keyLevel = sky.keyRadiance.x + sky.keyRadiance.y + sky.keyRadiance.z;
    keyLights_ = keyLevel > 1e-4f && l.z > -0.02f;
    const float aspect = extent.height > 0 ? static_cast<float>(extent.width) / static_cast<float>(extent.height) : 1.0f;
    const float tanY = std::tan(camera.fovYDegrees * 0.5f * 3.14159265f / 180.0f);
    const float diagonal = std::sqrt(tanY * tanY * (1.0f + aspect * aspect));
    const float far = s.shadowDistance;
    float splits[kCascades + 1]{kNearSplit};
    for (std::uint32_t i = 1; i <= kCascades; ++i) {
        const float t = static_cast<float>(i) / static_cast<float>(kCascades);
        const float logarithmic = kNearSplit * std::pow(far / kNearSplit, t);
        const float linear = kNearSplit + (far - kNearSplit) * t;
        splits[i] = kSplitBlend * logarithmic + (1.0f - kSplitBlend) * linear;
    }
    const kotor::Vec3 view = kotor::normalize(camera.forward);
    for (std::uint32_t c = 0; c < kCascades; ++c) {
        const float n = splits[c];
        const float f = splits[c + 1];
        const float half = (f - n) * 0.5f;
        const float radius = std::ceil(std::sqrt(half * half + (diagonal * f) * (diagonal * f)));
        const kotor::Vec3 centre = camera.eye + view * (n + half);
        const float texel = 2.0f * radius / static_cast<float>(shadowSize_);
        block.cascadeSplit[c] = f;
        block.cascadeTexel[c] = texel;
        block.cascadeDepth[c] = lightOrtho(l, centre, radius, texel, block.cascadeViewProj[c]);
    }
    block.cascadeSplit[3] = splits[kCascades];
    // w (no fourth cascade): the scene file's exposure undone, for the object fill (scene.frag relightObjectFill):
    // Classic's object light is a level already on screen, and the exposure that lifts the relit rooms doubled it
    // on creatures (kas_m23aa at +1 stop: Wookiees twice as bright as Classic, their grey-olive fur teal).
    block.cascadeTexel[3] = scene.sceneLight != nullptr ? std::exp2(-scene.sceneLight->exposure) : 1.0f;
    block.cascadeDepth[3] = kLightSize * s.shadowSoftness;
    set4(block.keyDirection, l, keyLights_ ? 1.0f : 0.0f);
    set4(block.keyRadiance, sky.keyRadiance, keyLights_ ? 1.0f : 0.0f);
    set4(block.skyRadiance, sky.skyRadiance, s.lightmapAo);
    set4(block.groundRadiance, sky.groundRadiance, s.specular);
    // Lane worlds (relight.second_sun): the second disc of the file's sky.suns as a second key light by day, placed as
    // the atmosphere draws it (azimuth and elevation offsets from the key sun), with one shadow map of its own over
    // the near view. Tatooine's twin suns: two shadows from every figure.
    key2Lights_ = false;
    const kotor::SceneLight* file = scene.sceneLight.get();
    if (s.secondSun > 0.0f && keyLights_ && !sky.keyIsMoon && file != nullptr && file->sky.suns.size() >= 2u) {
        constexpr float kDegrees = 3.14159265f / 180.0f;
        const kotor::SunDisc& first = file->sky.suns[0];
        const kotor::SunDisc& second = file->sky.suns[1];
        const float azimuth = std::atan2(l.x, l.y) + second.azimuthOffset * kDegrees;
        const float elevation = std::asin(std::clamp(l.z, -1.0f, 1.0f)) + second.elevationOffset * kDegrees;
        const kotor::Vec3 l2{std::sin(azimuth) * std::cos(elevation), std::cos(azimuth) * std::cos(elevation),
                             std::sin(elevation)};
        // Risen as the discs (VulkanAtmosphere: full from half a degree up), its colour relative to the first disc's.
        const float risen = std::clamp((elevation / kDegrees + 1.0f) / 1.5f, 0.0f, 1.0f);
        const kotor::Vec3 c1 = toLinear(first.colour);
        const kotor::Vec3 c2 = toLinear(second.colour);
        const kotor::Vec3 hue{c2.x / std::max(c1.x, 1e-3f), c2.y / std::max(c1.y, 1e-3f), c2.z / std::max(c1.z, 1e-3f)};
        const kotor::Vec3 radiance{sky.keyRadiance.x * hue.x, sky.keyRadiance.y * hue.y, sky.keyRadiance.z * hue.z};
        const float level = s.secondSun * risen;
        if (level > 1e-3f) {
            key2Lights_ = true;
            const float reach = std::min(far, kSecondSunReach);
            const float half = (reach - kNearSplit) * 0.5f;
            const float radius = std::ceil(std::sqrt(half * half + (diagonal * reach) * (diagonal * reach)));
            const float texel = 2.0f * radius / static_cast<float>(shadowSize_);
            const kotor::Vec3 centre = camera.eye + view * (kNearSplit + half);
            const float depth = lightOrtho(l2, centre, radius, texel, block.cascadeViewProj[kCascades]);
            set4(block.key2Direction, l2, 1.0f);
            set4(block.key2Radiance, radiance * level, texel);
            block.key2Shadow[0] = depth;
            block.key2Shadow[1] = reach;
            block.key2Shadow[2] = kLightSize * s.shadowSoftness;
        }
    }
    if (s.sand && !s.sand->textures.empty()) {
        block.sand[0] = s.sand->retro;
        block.sand[1] = s.sand->glint;
        block.sand[2] = s.sand->glintDensity;
        block.sand[3] = 1.0f;
    }
    block.gi[2] = s.lightmapTint; // lane worlds: the lightmap's chroma on the albedo (attachGi keeps it)
    // Lane worlds: Classic's object light as the relit objects' floor, faded to the night block's object_floor.
    block.gi[3] = 1.0f;
    if (state.timeOfDay && state.timeOfDay->night) {
        block.gi[3] = 1.0f + (state.timeOfDay->night->objectFloor - 1.0f) * std::clamp(sky.night, 0.0f, 1.0f);
    }

    // Lights: the file's (lamps that light at night follow the dusk), then the area's own that are local lamps
    // rather than fill lights for the bake; the nearest to the eye first.
    struct Candidate {
        float reach;
        kotor::Vec3 position;
        kotor::Vec3 colour;
        float radius;
        const kotor::SceneLight::Light* file;
    };
    std::vector<Candidate> candidates;
    const kotor::Vec3 eye = camera.eye;
    const std::size_t fileFirst = state.firstFileLight;
    const std::size_t fileEnd = state.firstFileLight + state.fileLightCount;
    if (scene.sceneLight != nullptr) {
        const std::vector<kotor::SceneLight::Light>& lights = scene.sceneLight->lights;
        for (std::size_t i = 0; i < state.fileLightCount && i < lights.size(); ++i) {
            const kotor::SceneLight::Light& light = lights[i];
            const float scale = light.intensity * kotor::lampLevel(light, i, sky, scene.clock);
            if (scale <= 1e-4f) {
                continue;
            }
            candidates.push_back({kotor::length(light.position - eye) - light.radius, light.position,
                                  toLinear(light.colour) * scale, light.radius, &light});
        }
    }
    if (s.retailLights > 0.0f) {
        for (std::size_t i = 0; i < scene.lights.size(); ++i) {
            if (i >= fileFirst && i < fileEnd) {
                continue;
            }
            const kotor::Scene::WorldLight& light = scene.lights[i];
            if (light.ambientOnly || light.radius <= 0.0f || light.radius > s.retailLightRadius) {
                continue;
            }
            const kotor::Vec3 colour = toLinear(light.colour * light.multiplier) * s.retailLights;
            if (colour.x + colour.y + colour.z <= 1e-4f) {
                continue;
            }
            candidates.push_back({kotor::length(light.position - eye) - light.radius, light.position, colour,
                                  light.radius, nullptr});
        }
    }
    // The lit lightsaber blades and the holograms (render/SaberLights.h): the relit scene is lit only from this list, so
    // without them a drawn blade lit nothing around it (the RT passes and the unrelit remaster already take them).
    std::vector<SaberBladeLight> moving = saberBladeLights(scene);
    std::vector<SaberBladeLight> holograms = hologramLights(scene);
    moving.insert(moving.end(), holograms.begin(), holograms.end());
    for (const SaberBladeLight& light : moving) {
        // Already linear light (the RT passes take it as it is); a blade's strength is split over its points.
        const kotor::Vec3 colour = light.colour * kRelightSaberGain;
        if (colour.x + colour.y + colour.z <= 1e-4f) {
            continue;
        }
        // Nearest first, and a blade before any area light at the same reach: it is what the eye follows.
        candidates.push_back({kotor::length(light.position - eye) - light.radius - 1000.0f, light.position, colour,
                              light.radius, nullptr});
    }
    std::sort(candidates.begin(), candidates.end(), [](const Candidate& a, const Candidate& b) { return a.reach < b.reach; });
    std::size_t count = 0;
    for (const Candidate& candidate : candidates) {
        if (count >= kLights || candidate.reach > far * 2.0f) {
            break;
        }
        set4(block.lightPosition[count], candidate.position, candidate.radius);
        const bool spot = candidate.file != nullptr && candidate.file->spot;
        set4(block.lightColour[count], candidate.colour, spot ? 1.0f : 0.0f);
        // A point light's w of lightSpot (unused without a cone): its source size in metres, a soft near field
        // (relight.glsl, rt_gi.comp). The area's own lights sit just under the ceiling fixtures (tar_m02aa: white,
        // radius 4, 0.7 m below the ceiling); as points their full strength at the ceiling read as blown white
        // spots. The file's lights stay points, as authored.
        set4(block.lightSpot[count], kotor::Vec3{}, candidate.file == nullptr ? kRetailLightSize * candidate.radius : 0.0f);
        if (spot) {
            constexpr float kRadians = 3.14159265358979323846f / 180.0f;
            const float outer = candidate.file->coneDegrees * kRadians;
            const float inner = outer * (1.0f - std::clamp(candidate.file->softness, 0.0f, 1.0f));
            set4(block.lightSpot[count], candidate.file->direction, std::cos(outer));
            block.lightCone[count][0] = std::cos(inner);
        }
        ++count;
    }
    set4(block.eye, eye, static_cast<float>(count));
    block.params[0] = 1.0f / static_cast<float>(shadowSize_);
    block.params[1] = static_cast<float>(debugView_);
    block.params[2] = static_cast<float>(frameIndex_ % 4096u);
    block.params[3] = 1.0f;
    block_ = block;

    if (loggedFor_ != scene.relight.get()) {
        loggedFor_ = scene.relight.get();
        logInfo(concat("Remaster relight for ", scene.module, ": key ", sky.keyIsMoon ? "moon" : "sun", " elevation ",
                       sky.keyIsMoon ? sky.moonElevation : sky.sunElevation, ", ", count, " lights (",
                       candidates.size(), " candidates), cascades to ", splits[1], " / ", splits[2], " / ", splits[3],
                       " m, lightmap ao ", s.lightmapAo));
        if (debugView_ != 0) {
            for (std::size_t i = 0; i < count; ++i) {
                logInfo(concat("  relight light ", i, " at ", block.lightPosition[i][0], ",", block.lightPosition[i][1], ",",
                               block.lightPosition[i][2], " radius ", block.lightPosition[i][3], " colour ",
                               block.lightColour[i][0], ",", block.lightColour[i][1], ",", block.lightColour[i][2]));
            }
        }
    }
}

void VulkanRelight::renderCascades(VkCommandBuffer cmd, const kotor::Scene& scene, const VulkanScene& sceneRenderer)
{
    const std::vector<RemasterInstance> casters = keyLights_ ? sceneRenderer.collectShadowCasters()
                                                              : std::vector<RemasterInstance>{};
    for (std::uint32_t c = 0; c < kShadowLayers; ++c) {
        // Layer kCascades: the second sun's map (lane worlds), cleared and left empty while it does not light.
        const bool drawLayer = c < kCascades || key2Lights_;
        VkRenderingAttachmentInfo depth{};
        depth.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        depth.imageView = shadow_.layerViews[c];
        depth.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        depth.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        depth.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        depth.clearValue.depthStencil = {1.0f, 0};
        VkRenderingInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        rendering.renderArea.extent = {shadowSize_, shadowSize_};
        rendering.layerCount = 1;
        rendering.pDepthAttachment = &depth;
        vkCmdBeginRendering(cmd, &rendering);
        if (casters.empty() || !drawLayer) {
            vkCmdEndRendering(cmd);
            continue;
        }
        const VkViewport viewport{0.0f, 0.0f, static_cast<float>(shadowSize_), static_cast<float>(shadowSize_), 0.0f, 1.0f};
        const VkRect2D scissor{{0, 0}, {shadowSize_, shadowSize_}};
        vkCmdSetViewport(cmd, 0, 1, &viewport);
        vkCmdSetScissor(cmd, 0, 1, &scissor);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, shadowPipeline_);
        ShadowPush push{};
        std::memcpy(push.viewProj, block_.cascadeViewProj[c], sizeof(push.viewProj));
        // Lane perf: only casters inside this cascade's side planes (its depth range keeps those toward the light).
        const CullFrustum frustum(sceneRenderer.viewCulling() ? block_.cascadeViewProj[c] : nullptr);
        VkDescriptorSet bound = VK_NULL_HANDLE;
        for (const RemasterInstance& instance : casters) {
            if (instance.batches == nullptr || instance.vertexBuffer == VK_NULL_HANDLE || instance.indexBuffer == VK_NULL_HANDLE) {
                continue;
            }
            if (instance.batchBoxes == nullptr && !frustum.visible(instance.meshBox, instance.model.data())) {
                continue;
            }
            for (int row = 0; row < 3; ++row) {
                for (int column = 0; column < 4; ++column) {
                    push.modelRows[row * 4 + column] = instance.model[static_cast<std::size_t>(column * 4 + row)];
                }
            }
            const VkDeviceSize offset = 0;
            vkCmdBindVertexBuffers(cmd, 0, 1, &instance.vertexBuffer, &offset);
            vkCmdBindIndexBuffer(cmd, instance.indexBuffer, 0, VK_INDEX_TYPE_UINT32);
            for (const kotor::TextureBatch& batch : *instance.batches) {
                // Matter only: no glows, effects, flares, water, grass cards, or the sky dome.
                if (batch.indexCount < 3u || batch.blend == kotor::BlendMode::Additive || batch.shell != 0u || batch.unlit
                    || !batch.depthTest || !batch.writeDepth || batch.envOnlyAlpha >= 0.0f || batch.maxDistance > 0.0f
                    || skyRoom(scene, batch.room) || sceneRenderer.castsNoShadow(batch.texture)
                    || (instance.indexCount != 0u && batch.firstIndex + batch.indexCount > instance.indexCount)) {
                    continue;
                }
                if (instance.batchBoxes != nullptr) {
                    const std::size_t b = static_cast<std::size_t>(&batch - instance.batches->data());
                    if (b < instance.batchBoxes->size() && !frustum.visible((*instance.batchBoxes)[b], instance.model.data())) {
                        continue;
                    }
                }
                const VkDescriptorSet texture = sceneRenderer.textureDescriptor(batch.texture);
                if (texture == VK_NULL_HANDLE) {
                    continue;
                }
                // The rays' alpha test (kotor::matterAlphaRef): cutouts at their reference, blended surfaces from half alpha
                // up (their own reference of 0 let a leaf card's or a pane's faint texels block the key light).
                push.alpha[0] = kotor::matterAlphaRef(batch);
                vkCmdPushConstants(cmd, shadowLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0,
                                   sizeof(push), &push);
                if (texture != bound) {
                    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, shadowLayout_, 0, 1, &texture, 0, nullptr);
                    bound = texture;
                }
                vkCmdDrawIndexed(cmd, batch.indexCount, 1, batch.firstIndex, 0, 0);
            }
        }
        vkCmdEndRendering(cmd);
    }
}

VkDescriptorSet VulkanRelight::prepare(VkCommandBuffer cmd, std::uint32_t slot, const kotor::Scene& scene,
                                       const SceneCamera& camera, VkExtent2D extent, const VulkanScene& sceneRenderer)
{
    if (!ready() || !wanted(&scene) || slot >= slots_ || mapped_[slot] == nullptr) {
        return VK_NULL_HANDLE;
    }
    fillBlock(scene, camera, extent);
    // The emitters' glow this frame (lamps switch with the time of day: VulkanScene::updateLampGlow).
    std::memset(block_.emitters, 0, sizeof(block_.emitters));
    const std::vector<std::array<float, 4>>& emitters = sceneRenderer.relightEmitters();
    for (std::size_t i = 0; i < emitters.size() && i < std::size(block_.emitters); ++i) {
        std::memcpy(block_.emitters[i], emitters[i].data(), sizeof(block_.emitters[i]));
    }
    std::memcpy(mapped_[slot], &block_, sizeof(block_));
    if (giAttached_[slot]) {
        detachGi(slot);
    }
    // Last frame's scene pass read the cascades; this frame writes them, then the scene pass reads them.
    imageBarrier(cmd, shadow_.image, shadowInitialized_ ? VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL : VK_IMAGE_LAYOUT_UNDEFINED,
                 VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                 shadowInitialized_ ? VK_ACCESS_SHADER_READ_BIT : 0,
                 VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                 VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
    shadowInitialized_ = true;
    renderCascades(cmd, scene, sceneRenderer);
    imageBarrier(cmd, shadow_.image, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                 VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT, VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                 VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_ACCESS_SHADER_READ_BIT);
    ++frameIndex_;
    return sets_[slot];
}

void VulkanRelight::writeGiImages(std::uint32_t slot, VkImageView gi, VkImageView depth, VkImageLayout layout)
{
    const VkDescriptorImageInfo images[2] = {{depthSampler_, gi, layout}, {depthSampler_, depth, layout}};
    VkWriteDescriptorSet writes[2]{};
    for (std::uint32_t i = 0; i < 2; ++i) {
        writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writes[i].dstSet = sets_[slot];
        writes[i].dstBinding = 3u + i;
        writes[i].descriptorCount = 1;
        writes[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        writes[i].pImageInfo = &images[i];
    }
    vkUpdateDescriptorSets(device_, 2, writes, 0, nullptr);
}

// Placeholders the shader never reads (rl.gi.x is 0): a cascade's depth, which the scene pass samples anyway.
void VulkanRelight::detachGi(std::uint32_t slot)
{
    writeGiImages(slot, shadow_.layerViews[0], shadow_.layerViews[0], VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    block_.gi[0] = 0.0f;
    block_.gi[1] = 0.0f;
    if (mapped_[slot] != nullptr) {
        std::memcpy(static_cast<char*>(mapped_[slot]) + offsetof(FrameBlock, gi), block_.gi, sizeof(block_.gi));
    }
    giAttached_[slot] = false;
}

void VulkanRelight::attachGi(std::uint32_t slot, VkImageView gi, VkImageView depth, float strength)
{
    if (slot >= slots_ || sets_[slot] == VK_NULL_HANDLE || gi == VK_NULL_HANDLE || depth == VK_NULL_HANDLE) {
        return;
    }
    writeGiImages(slot, gi, depth, VK_IMAGE_LAYOUT_GENERAL);
    block_.gi[0] = 1.0f;
    block_.gi[1] = strength;
    std::memcpy(static_cast<char*>(mapped_[slot]) + offsetof(FrameBlock, gi), block_.gi, sizeof(block_.gi));
    giAttached_[slot] = true;
}

void VulkanRelight::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (std::size_t i = 0; i < buffers_.size(); ++i) {
        if (buffers_[i] != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, buffers_[i], nullptr);
        }
        if (memory_[i] != VK_NULL_HANDLE) {
            vkFreeMemory(device_, memory_[i], nullptr);
        }
    }
    buffers_.clear();
    memory_.clear();
    mapped_.clear();
    sets_.clear();
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    for (VkImageView& view : shadow_.layerViews) {
        if (view != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, view, nullptr);
        }
    }
    if (shadow_.arrayView != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, shadow_.arrayView, nullptr);
    }
    if (shadow_.image != VK_NULL_HANDLE) {
        vkDestroyImage(device_, shadow_.image, nullptr);
    }
    if (shadow_.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, shadow_.memory, nullptr);
    }
    shadow_ = Image{};
    shadowInitialized_ = false;
    if (shadowPipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, shadowPipeline_, nullptr);
        shadowPipeline_ = VK_NULL_HANDLE;
    }
    if (shadowLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, shadowLayout_, nullptr);
        shadowLayout_ = VK_NULL_HANDLE;
    }
    if (setLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
        setLayout_ = VK_NULL_HANDLE;
    }
    for (VkSampler* sampler : {&compareSampler_, &depthSampler_}) {
        if (*sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, *sampler, nullptr);
            *sampler = VK_NULL_HANDLE;
        }
    }
    loggedFor_ = nullptr;
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
