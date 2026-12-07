// Remaster S16-04: GTAO and physically based bloom on the linear HDR scene colour (see VulkanPostFx.h).

#include "render/VulkanPostFx.h"
#include "render/VulkanPostFxShaders.h"

#include "core/Log.h"

#include <algorithm>
#include <cmath>

namespace ke {

namespace {

enum Blend { kNoBlend = 0, kMultiply = 1, kConstantMix = 2 };

struct GtaoPush {
    float tanHalfFov[2];
    float texel[2];
    float nearClip;
    float farClip;
    float radius;
    float fadeStart;
    float fadeEnd;
    float pad[3];
};
struct ApplyPush {
    float texel[2];
    float nearClip;
    float farClip;
    float strength;
    float sceneGamma;
    float pad[2];
};
struct DownPush {
    float sourceTexel[2];
    float firstStep;
    float knee;
    float sceneGamma;
    float pad[3];
};
struct CompositePush {
    float intensity;
    float sceneGamma;
    float tonemap;
    float threshold;
};
struct UpPush {
    float sourceTexel[2];
    float radius;
    float pad;
};
constexpr std::uint32_t kPushBytes = 48;
static_assert(sizeof(GtaoPush) <= kPushBytes && sizeof(ApplyPush) <= kPushBytes && sizeof(DownPush) <= kPushBytes);

void imageBarrier(VkCommandBuffer cmd, VkImage image, VkImageAspectFlags aspect, std::uint32_t mip, std::uint32_t levels,
                  VkImageLayout from, VkImageLayout to, VkPipelineStageFlags srcStage, VkAccessFlags srcAccess,
                  VkPipelineStageFlags dstStage, VkAccessFlags dstAccess)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = from;
    barrier.newLayout = to;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = {aspect, mip, levels, 0, 1};
    barrier.srcAccessMask = srcAccess;
    barrier.dstAccessMask = dstAccess;
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
}

constexpr VkPipelineStageFlags kColourOut = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
constexpr VkPipelineStageFlags kFragment = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
constexpr VkAccessFlags kColourWrite = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
constexpr VkAccessFlags kColourReadWrite = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
constexpr VkAccessFlags kShaderRead = VK_ACCESS_SHADER_READ_BIT;

void fullscreen(VkCommandBuffer cmd, VkImageView view, VkExtent2D extent, bool load)
{
    VkRenderingAttachmentInfo attachment{};
    attachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    attachment.imageView = view;
    attachment.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    attachment.loadOp = load ? VK_ATTACHMENT_LOAD_OP_LOAD : VK_ATTACHMENT_LOAD_OP_DONT_CARE;
    attachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    VkRenderingInfo info{};
    info.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    info.renderArea.extent = extent;
    info.layerCount = 1;
    info.colorAttachmentCount = 1;
    info.pColorAttachments = &attachment;
    vkCmdBeginRendering(cmd, &info);
    VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent.width), static_cast<float>(extent.height), 0.0f, 1.0f};
    VkRect2D scissor{{0, 0}, extent};
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
}

} // namespace

std::uint32_t VulkanPostFx::findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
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

bool VulkanPostFx::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat,
                              const Settings& settings, std::uint32_t frameSlots, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    colourFormat_ = colourFormat;
    settings_ = settings;
    slots_ = std::max(frameSlots, 1u);
    if (!settings_.ao && !settings_.bloom && !settings_.tonemap) {
        return true; // nothing to build
    }
    VkFormatProperties support{};
    vkGetPhysicalDeviceFormatProperties(physicalDevice_, bloomFormat_, &support);
    const VkFormatFeatureFlags needed = VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT | VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT
        | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT;
    if ((support.optimalTilingFeatures & needed) != needed) {
        error = "R16G16B16A16_SFLOAT cannot be a blended, filtered render target";
        return false;
    }

    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_LINEAR;
    samplerInfo.minFilter = VK_FILTER_LINEAR;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    samplerInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.maxLod = VK_LOD_CLAMP_NONE;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &linear_) != VK_SUCCESS) {
        error = "vkCreateSampler(post linear) failed";
        return false;
    }
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(post nearest) failed";
        return false;
    }

    VkDescriptorSetLayoutBinding bindings[3]{};
    for (std::uint32_t i = 0; i < 3; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = 1;
    layoutInfo.pBindings = bindings;
    VkPushConstantRange push{VK_SHADER_STAGE_FRAGMENT_BIT, 0, kPushBytes};
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 1;
    pipelineLayoutInfo.pushConstantRangeCount = 1;
    pipelineLayoutInfo.pPushConstantRanges = &push;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout1_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(post) failed";
        return false;
    }
    layoutInfo.bindingCount = 2;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout2_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(post 2) failed";
        return false;
    }
    layoutInfo.bindingCount = 3;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout3_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(post 3) failed";
        return false;
    }
    pipelineLayoutInfo.pSetLayouts = &setLayout3_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout3_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(post 3) failed";
        return false;
    }
    pipelineLayoutInfo.pSetLayouts = &setLayout1_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout1_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(post) failed";
        return false;
    }
    pipelineLayoutInfo.pSetLayouts = &setLayout2_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout2_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(post 2) failed";
        return false;
    }
    if (!createPipelines(error)) {
        return false;
    }

    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    timestampPeriod_ = properties.limits.timestampPeriod;
    if (properties.limits.timestampComputeAndGraphics == VK_TRUE) {
        VkQueryPoolCreateInfo queryInfo{};
        queryInfo.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
        queryInfo.queryType = VK_QUERY_TYPE_TIMESTAMP;
        queryInfo.queryCount = 3u * slots_;
        if (vkCreateQueryPool(device_, &queryInfo, nullptr, &queries_) != VK_SUCCESS) {
            queries_ = VK_NULL_HANDLE;
        }
        queryWritten_.assign(slots_, false);
    }
    logInfo(concat("Remaster post: AO ", settings_.ao ? "on" : "off", " (radius ", settings_.aoRadius, " m, strength ",
                   settings_.aoStrength, "), bloom ", settings_.bloom ? "on" : "off", " (intensity ",
                   settings_.bloomIntensity, ", knee ", settings_.bloomKnee, "), tonemap ",
                   settings_.tonemap ? "PBR Neutral" : "off", ", scene gamma ", settings_.sceneGamma));
    return true;
}

VkPipeline VulkanPostFx::makePipeline(VkShaderModule fragment, VkPipelineLayout layout, VkFormat format, int blend)
{
    VkShaderModuleCreateInfo moduleInfo{};
    moduleInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    moduleInfo.codeSize = sizeof(kPostFullscreenVertSpv);
    moduleInfo.pCode = kPostFullscreenVertSpv;
    VkShaderModule vertex = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device_, &moduleInfo, nullptr, &vertex) != VK_SUCCESS) {
        return VK_NULL_HANDLE;
    }
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1] = stages[0];
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    VkPipelineInputAssemblyStateCreateInfo assembly{};
    assembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkPipelineViewportStateCreateInfo viewport{};
    viewport.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewport.viewportCount = 1;
    viewport.scissorCount = 1;
    VkPipelineRasterizationStateCreateInfo raster{};
    raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_NONE;
    raster.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo multisample{};
    multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisample.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
    VkPipelineDepthStencilStateCreateInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
    VkPipelineColorBlendAttachmentState attachment{};
    attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT;
    if (format != colourFormat_) {
        attachment.colorWriteMask |= VK_COLOR_COMPONENT_A_BIT;
    }
    if (blend == kMultiply) {
        attachment.blendEnable = VK_TRUE;
        attachment.srcColorBlendFactor = VK_BLEND_FACTOR_DST_COLOR; // colour x visibility
        attachment.dstColorBlendFactor = VK_BLEND_FACTOR_ZERO;
        attachment.colorBlendOp = VK_BLEND_OP_ADD;
        attachment.srcAlphaBlendFactor = VK_BLEND_FACTOR_ZERO;
        attachment.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        attachment.alphaBlendOp = VK_BLEND_OP_ADD;
    } else if (blend == kConstantMix) {
        attachment.blendEnable = VK_TRUE;
        attachment.srcColorBlendFactor = VK_BLEND_FACTOR_CONSTANT_ALPHA; // mix(dst, src, constant)
        attachment.dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_CONSTANT_ALPHA;
        attachment.colorBlendOp = VK_BLEND_OP_ADD;
        attachment.srcAlphaBlendFactor = VK_BLEND_FACTOR_ZERO;
        attachment.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        attachment.alphaBlendOp = VK_BLEND_OP_ADD;
    }
    VkPipelineColorBlendStateCreateInfo blendState{};
    blendState.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blendState.attachmentCount = 1;
    blendState.pAttachments = &attachment;
    const VkDynamicState dynamicStates[3] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR,
                                             VK_DYNAMIC_STATE_BLEND_CONSTANTS};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = blend == kConstantMix ? 3u : 2u;
    dynamic.pDynamicStates = dynamicStates;
    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachmentFormats = &format;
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
    info.pColorBlendState = &blendState;
    info.pDynamicState = &dynamic;
    info.layout = layout;
    VkPipeline pipeline = VK_NULL_HANDLE;
    if (vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline) != VK_SUCCESS) {
        pipeline = VK_NULL_HANDLE;
    }
    vkDestroyShaderModule(device_, vertex, nullptr);
    return pipeline;
}

bool VulkanPostFx::createPipelines(std::string& error)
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
    const VkShaderModule gtao = module(kPostGtaoFragSpv, sizeof(kPostGtaoFragSpv));
    const VkShaderModule apply = module(kPostGtaoApplyFragSpv, sizeof(kPostGtaoApplyFragSpv));
    const VkShaderModule down = module(kPostBloomDownFragSpv, sizeof(kPostBloomDownFragSpv));
    const VkShaderModule up = module(kPostBloomUpFragSpv, sizeof(kPostBloomUpFragSpv));
    const VkShaderModule composite = module(kPostCompositeFragSpv, sizeof(kPostCompositeFragSpv));
    bool ok = gtao != VK_NULL_HANDLE && apply != VK_NULL_HANDLE && down != VK_NULL_HANDLE && up != VK_NULL_HANDLE
        && composite != VK_NULL_HANDLE;
    if (ok) {
        if (settings_.ao) {
            gtaoPipeline_ = makePipeline(gtao, pipelineLayout1_, VK_FORMAT_R8_UNORM, kNoBlend);
            applyPipeline_ = makePipeline(apply, pipelineLayout3_, colourFormat_, kMultiply);
            ok = gtaoPipeline_ != VK_NULL_HANDLE && applyPipeline_ != VK_NULL_HANDLE;
        }
        if (ok && settings_.bloom) {
            downPipeline_ = makePipeline(down, pipelineLayout1_, bloomFormat_, kNoBlend);
            upPipeline_ = makePipeline(up, pipelineLayout1_, bloomFormat_, kConstantMix);
            ok = downPipeline_ != VK_NULL_HANDLE && upPipeline_ != VK_NULL_HANDLE;
        }
        if (ok && (settings_.bloom || settings_.tonemap)) {
            compositePipeline_ = makePipeline(composite, pipelineLayout2_, colourFormat_, kNoBlend);
            ok = compositePipeline_ != VK_NULL_HANDLE;
        }
    }
    for (VkShaderModule made : {gtao, apply, down, up, composite}) {
        if (made != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, made, nullptr);
        }
    }
    if (!ok) {
        error = "remaster post pipelines could not be created";
    }
    return ok;
}

bool VulkanPostFx::createTarget(Target& target, VkFormat format, VkExtent2D extent, std::uint32_t levels,
                                std::string& error)
{
    destroyTarget(target);
    VkImageCreateInfo imageInfo{};
    imageInfo.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    imageInfo.imageType = VK_IMAGE_TYPE_2D;
    imageInfo.extent = {extent.width, extent.height, 1};
    imageInfo.mipLevels = levels;
    imageInfo.arrayLayers = 1;
    imageInfo.format = format;
    imageInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
    imageInfo.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    imageInfo.usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    imageInfo.samples = VK_SAMPLE_COUNT_1_BIT;
    imageInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &imageInfo, nullptr, &target.image) != VK_SUCCESS) {
        error = "vkCreateImage(post) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, target.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (vkAllocateMemory(device_, &allocate, nullptr, &target.memory) != VK_SUCCESS) {
        error = "vkAllocateMemory(post) failed";
        return false;
    }
    vkBindImageMemory(device_, target.image, target.memory, 0);
    VkImageViewCreateInfo viewInfo{};
    viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    viewInfo.image = target.image;
    viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
    viewInfo.format = format;
    viewInfo.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, levels, 0, 1};
    if (vkCreateImageView(device_, &viewInfo, nullptr, &target.view) != VK_SUCCESS) {
        error = "vkCreateImageView(post) failed";
        return false;
    }
    target.mips.assign(levels, VK_NULL_HANDLE);
    for (std::uint32_t level = 0; level < levels; ++level) {
        viewInfo.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, level, 1, 0, 1};
        if (vkCreateImageView(device_, &viewInfo, nullptr, &target.mips[level]) != VK_SUCCESS) {
            error = "vkCreateImageView(post mip) failed";
            return false;
        }
    }
    target.extent = extent;
    target.levels = levels;
    return true;
}

void VulkanPostFx::destroyTarget(Target& target)
{
    for (VkImageView mip : target.mips) {
        if (mip != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, mip, nullptr);
        }
    }
    if (target.view != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, target.view, nullptr);
    }
    if (target.image != VK_NULL_HANDLE) {
        vkDestroyImage(device_, target.image, nullptr);
    }
    if (target.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, target.memory, nullptr);
    }
    target = Target{};
}

void VulkanPostFx::writeSet(VkDescriptorSet set, std::uint32_t binding, VkSampler sampler, VkImageView view,
                            VkImageLayout layout)
{
    VkDescriptorImageInfo image{sampler, view, layout};
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = set;
    write.dstBinding = binding;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    write.pImageInfo = &image;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
}

// The caller has waited for the device (a resize).
bool VulkanPostFx::resize(VkExtent2D extent, std::string& error)
{
    if (!active() || extent.width == 0 || extent.height == 0) {
        return true;
    }
    extent_ = extent;
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    slotSets_.assign(slots_, SlotSets{});
    downSets_.clear();
    upSets_.clear();
    compositeSet_ = VK_NULL_HANDLE;
    if (settings_.ao && !createTarget(visibility_, VK_FORMAT_R8_UNORM, extent, 1, error)) {
        return false;
    }
    std::uint32_t levels = 0;
    if (settings_.bloom) {
        const VkExtent2D half{std::max(extent.width / 2u, 1u), std::max(extent.height / 2u, 1u)};
        for (std::uint32_t side = std::min(half.width, half.height); side >= 8u && levels < 6u; side /= 2u) {
            ++levels;
        }
        levels = std::max(levels, 1u);
        if (!createTarget(bloom_, bloomFormat_, half, levels, error)) {
            return false;
        }
    }
    if ((settings_.bloom || settings_.tonemap) && !createTarget(sceneCopy_, colourFormat_, extent, 1, error)) {
        return false;
    }
    VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 8u * slots_ + 4u * levels + 4u};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = 4u * slots_ + 2u * levels + 2u;
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &size;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "vkCreateDescriptorPool(post) failed";
        return false;
    }
    const auto allocate = [&](VkDescriptorSetLayout layout) {
        VkDescriptorSetAllocateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        info.descriptorPool = pool_;
        info.descriptorSetCount = 1;
        info.pSetLayouts = &layout;
        VkDescriptorSet set = VK_NULL_HANDLE;
        vkAllocateDescriptorSets(device_, &info, &set);
        return set;
    };
    for (SlotSets& sets : slotSets_) {
        if (settings_.ao) {
            sets.gtao = allocate(setLayout1_);
            sets.apply = allocate(setLayout3_);
        }
        if (settings_.bloom) {
            sets.down0 = allocate(setLayout1_);
        }
    }
    if (settings_.bloom) {
        downSets_.assign(levels, VK_NULL_HANDLE);
        upSets_.assign(levels, VK_NULL_HANDLE);
        for (std::uint32_t level = 1; level < levels; ++level) {
            downSets_[level] = allocate(setLayout1_);
            writeSet(downSets_[level], 0, linear_, bloom_.mips[level - 1], VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }
        for (std::uint32_t level = 0; level + 1 < levels; ++level) {
            upSets_[level] = allocate(setLayout1_);
            writeSet(upSets_[level], 0, linear_, bloom_.mips[level + 1], VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        }
    }
    if (settings_.bloom || settings_.tonemap) {
        // Without bloom the second binding only has to be valid: the shader does not read it.
        compositeSet_ = allocate(setLayout2_);
        writeSet(compositeSet_, 0, nearest_, sceneCopy_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        writeSet(compositeSet_, 1, linear_, settings_.bloom ? bloom_.mips[0] : sceneCopy_.view,
                 VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    }
    queryWritten_.assign(slots_, false);
    return true;
}

void VulkanPostFx::readTimings(std::uint32_t slot)
{
    if (queries_ == VK_NULL_HANDLE || slot >= queryWritten_.size() || !queryWritten_[slot]) {
        return;
    }
    std::uint64_t stamps[3]{};
    // The fence of this slot's last frame has been waited on: its stamps are available.
    if (vkGetQueryPoolResults(device_, queries_, slot * 3u, 3u, sizeof(stamps), stamps, sizeof(std::uint64_t),
                              VK_QUERY_RESULT_64_BIT) == VK_SUCCESS) {
        aoTotal_ += static_cast<double>(stamps[1] - stamps[0]) * timestampPeriod_ * 1e-6;
        bloomTotal_ += static_cast<double>(stamps[2] - stamps[1]) * timestampPeriod_ * 1e-6;
        ++timed_;
    }
    queryWritten_[slot] = false;
}

void VulkanPostFx::recordAo(VkCommandBuffer cmd, std::uint32_t slot, VkImage colour, VkImageView colourView,
                            VkImageView depthView, VkImageLayout depthLayout, const Camera& camera, VkImage reactive,
                            VkImageView reactiveView)
{
    (void)colour;
    if (!active() || slot >= slotSets_.size() || extent_.width == 0 || colourView == VK_NULL_HANDLE) {
        return;
    }
    SlotSets& sets = slotSets_[slot];
    const float tanHalfY = std::tan(camera.fovYDegrees * 0.5f * 3.14159265f / 180.0f);
    const float texel[2] = {1.0f / static_cast<float>(extent_.width), 1.0f / static_cast<float>(extent_.height)};
    if (settings_.ao && depthView != VK_NULL_HANDLE) {
        if (sets.depthView != depthView) {
            writeSet(sets.gtao, 0, nearest_, depthView, depthLayout);
            writeSet(sets.apply, 0, nearest_, visibility_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            writeSet(sets.apply, 1, nearest_, depthView, depthLayout);
            sets.depthView = depthView;
            sets.reactiveView = VK_NULL_HANDLE;
        }
        const bool reactiveOn = reactive != VK_NULL_HANDLE && reactiveView != VK_NULL_HANDLE;
        const VkImageView reactiveBound = reactiveOn ? reactiveView : visibility_.view;
        if (sets.reactiveView != reactiveBound) {
            // Without a reactive mask the binding only has to be valid: the shader does not read it.
            writeSet(sets.apply, 2, nearest_, reactiveBound, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            sets.reactiveView = reactiveBound;
        }
        imageBarrier(cmd, visibility_.image, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_UNDEFINED,
                     VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, 0, kColourOut, kColourWrite);
        fullscreen(cmd, visibility_.mips[0], extent_, false);
        GtaoPush gtao{};
        gtao.tanHalfFov[0] = tanHalfY * camera.aspect;
        gtao.tanHalfFov[1] = tanHalfY;
        gtao.texel[0] = texel[0];
        gtao.texel[1] = texel[1];
        gtao.nearClip = camera.nearClip;
        gtao.farClip = camera.farClip;
        gtao.radius = std::max(settings_.aoRadius, 0.01f);
        gtao.fadeStart = settings_.aoFadeStart;
        gtao.fadeEnd = std::max(settings_.aoFadeEnd, settings_.aoFadeStart + 0.01f);
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, gtaoPipeline_);
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout1_, 0, 1, &sets.gtao, 0, nullptr);
        vkCmdPushConstants(cmd, pipelineLayout1_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(gtao), &gtao);
        vkCmdDraw(cmd, 3, 1, 0, 0);
        vkCmdEndRendering(cmd);
        imageBarrier(cmd, visibility_.image, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kColourOut, kColourWrite, kFragment, kShaderRead);
        {
            // The apply pass loads and blends over the scene colour the scene pass just wrote.
            VkMemoryBarrier scene{};
            scene.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
            scene.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
            scene.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
            vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 1, &scene, 0, nullptr, 0, nullptr);
        }
        if (reactiveOn) {
            imageBarrier(cmd, reactive, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                         VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kColourOut, kColourWrite, kFragment, kShaderRead);
        }
        fullscreen(cmd, colourView, extent_, true);
        ApplyPush apply{};
        apply.pad[0] = reactiveOn ? 1.0f : 0.0f;
        apply.texel[0] = texel[0];
        apply.texel[1] = texel[1];
        apply.nearClip = camera.nearClip;
        apply.farClip = camera.farClip;
        apply.strength = settings_.aoStrength;
        apply.sceneGamma = settings_.sceneGamma;
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, applyPipeline_);
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout3_, 0, 1, &sets.apply, 0, nullptr);
        vkCmdPushConstants(cmd, pipelineLayout3_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(apply), &apply);
        vkCmdDraw(cmd, 3, 1, 0, 0);
        vkCmdEndRendering(cmd);
        if (reactiveOn) {
            imageBarrier(cmd, reactive, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                         VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, kShaderRead, kColourOut, kColourWrite);
        }
    }
}

void VulkanPostFx::record(VkCommandBuffer cmd, std::uint32_t slot, VkImage colour, VkImageView colourView,
                          VkImageView depthView, VkImageLayout depthLayout, const Camera& camera,
                          const std::function<void()>& afterAo, VkImage reactive, VkImageView reactiveView,
                          bool aoDone)
{
    if (!active() || slot >= slotSets_.size() || extent_.width == 0 || colourView == VK_NULL_HANDLE) {
        return;
    }
    readTimings(slot);
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdResetQueryPool(cmd, queries_, slot * 3u, 3u);
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, queries_, slot * 3u);
    }
    SlotSets& sets = slotSets_[slot];
    if (!aoDone) {
        recordAo(cmd, slot, colour, colourView, depthView, depthLayout, camera, reactive, reactiveView);
    }
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queries_, slot * 3u + 1u);
    }
    if (afterAo) {
        afterAo();
    }

    if (settings_.bloom && bloom_.levels > 0) {
        if (sets.colourView != colourView) {
            writeSet(sets.down0, 0, linear_, colourView, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
            sets.colourView = colourView;
        }
        imageBarrier(cmd, colour, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kColourOut, kColourWrite, kFragment, kShaderRead);
        imageBarrier(cmd, bloom_.image, VK_IMAGE_ASPECT_COLOR_BIT, 0, bloom_.levels, VK_IMAGE_LAYOUT_UNDEFINED,
                     VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, 0, kColourOut, kColourWrite);
        // Down: level 0 from the scene colour, each next level from the one above.
        VkExtent2D size = bloom_.extent;
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, downPipeline_);
        for (std::uint32_t level = 0; level < bloom_.levels; ++level) {
            const VkExtent2D source = level == 0 ? extent_
                : VkExtent2D{std::max(bloom_.extent.width >> (level - 1u), 1u), std::max(bloom_.extent.height >> (level - 1u), 1u)};
            fullscreen(cmd, bloom_.mips[level], size, false);
            DownPush down{};
            down.sourceTexel[0] = 1.0f / static_cast<float>(source.width);
            down.sourceTexel[1] = 1.0f / static_cast<float>(source.height);
            down.firstStep = level == 0 ? 1.0f : 0.0f;
            down.knee = settings_.bloomKnee;
            down.sceneGamma = settings_.sceneGamma;
            const VkDescriptorSet set = level == 0 ? sets.down0 : downSets_[level];
            vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout1_, 0, 1, &set, 0, nullptr);
            vkCmdPushConstants(cmd, pipelineLayout1_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(down), &down);
            vkCmdDraw(cmd, 3, 1, 0, 0);
            vkCmdEndRendering(cmd);
            imageBarrier(cmd, bloom_.image, VK_IMAGE_ASPECT_COLOR_BIT, level, 1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                         VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kColourOut, kColourWrite, kFragment, kShaderRead);
            size = {std::max(size.width / 2u, 1u), std::max(size.height / 2u, 1u)};
        }
        // Up: level i = mix(level i, tent(level i + 1), scatter), from the smallest.
        const float scatter[4] = {0.0f, 0.0f, 0.0f, std::clamp(settings_.bloomScatter, 0.0f, 1.0f)};
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, upPipeline_);
        for (std::uint32_t level = bloom_.levels - 1u; level-- > 0;) {
            const VkExtent2D target{std::max(bloom_.extent.width >> level, 1u), std::max(bloom_.extent.height >> level, 1u)};
            const VkExtent2D source{std::max(bloom_.extent.width >> (level + 1u), 1u),
                                    std::max(bloom_.extent.height >> (level + 1u), 1u)};
            imageBarrier(cmd, bloom_.image, VK_IMAGE_ASPECT_COLOR_BIT, level, 1, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                         VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, kShaderRead, kColourOut, kColourReadWrite);
            fullscreen(cmd, bloom_.mips[level], target, true);
            vkCmdSetBlendConstants(cmd, scatter);
            UpPush up{};
            up.sourceTexel[0] = 1.0f / static_cast<float>(source.width);
            up.sourceTexel[1] = 1.0f / static_cast<float>(source.height);
            up.radius = 1.0f;
            vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout1_, 0, 1, &upSets_[level], 0,
                                    nullptr);
            vkCmdPushConstants(cmd, pipelineLayout1_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(up), &up);
            vkCmdDraw(cmd, 3, 1, 0, 0);
            vkCmdEndRendering(cmd);
            imageBarrier(cmd, bloom_.image, VK_IMAGE_ASPECT_COLOR_BIT, level, 1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                         VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kColourOut, kColourWrite, kFragment, kShaderRead);
        }
    }
    if (compositePipeline_ != VK_NULL_HANDLE && compositeSet_ != VK_NULL_HANDLE) {
        // The composite reads a copy of the scene and writes the scene: linear = mix(linear, bloom, intensity),
        // then the optional SDR tone map, encoded back as the target stores light.
        const bool sampled = settings_.bloom && bloom_.levels > 0; // the downsample left the colour sampled
        imageBarrier(cmd, colour, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1,
                     sampled ? VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL : VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                     VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, sampled ? kFragment : kColourOut,
                     sampled ? kShaderRead : kColourWrite, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT);
        imageBarrier(cmd, sceneCopy_.image, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_UNDEFINED,
                     VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, kFragment, 0, VK_PIPELINE_STAGE_TRANSFER_BIT,
                     VK_ACCESS_TRANSFER_WRITE_BIT);
        VkImageCopy region{};
        region.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        region.dstSubresource = region.srcSubresource;
        region.extent = {extent_.width, extent_.height, 1};
        vkCmdCopyImage(cmd, colour, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, sceneCopy_.image,
                       VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
        imageBarrier(cmd, sceneCopy_.image, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                     VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT,
                     VK_ACCESS_TRANSFER_WRITE_BIT, kFragment, kShaderRead);
        imageBarrier(cmd, colour, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                     VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT,
                     VK_ACCESS_TRANSFER_READ_BIT, kColourOut, kColourReadWrite);
        fullscreen(cmd, colourView, extent_, true);
        CompositePush composite{};
        composite.intensity = sampled ? std::clamp(settings_.bloomIntensity, 0.0f, 1.0f) : 0.0f;
        composite.sceneGamma = settings_.sceneGamma;
        composite.tonemap = settings_.tonemap ? 1.0f : 0.0f;
        composite.threshold = settings_.bloomKnee;
        vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, compositePipeline_);
        vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout2_, 0, 1, &compositeSet_, 0, nullptr);
        vkCmdPushConstants(cmd, pipelineLayout2_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(composite), &composite);
        vkCmdDraw(cmd, 3, 1, 0, 0);
        vkCmdEndRendering(cmd);
    } else if (settings_.bloom && bloom_.levels > 0) {
        imageBarrier(cmd, colour, VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                     VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, kShaderRead, kColourOut, kColourReadWrite);
    }
    if (queries_ != VK_NULL_HANDLE) {
        vkCmdWriteTimestamp(cmd, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, queries_, slot * 3u + 2u);
        queryWritten_[slot] = true;
    }
    // Later passes read and write the colour as an attachment.
    VkMemoryBarrier done{};
    done.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    done.srcAccessMask = kColourWrite;
    done.dstAccessMask = kColourReadWrite | kShaderRead | VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(cmd, kColourOut, kColourOut | kFragment | VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1, &done, 0,
                         nullptr, 0, nullptr);
}

void VulkanPostFx::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (timed_ > 0) {
        logInfo(concat("Remaster post GPU: AO ", aoMilliseconds(), " ms, bloom ", bloomMilliseconds(), " ms (", timed_,
                       " frames)"));
    }
    destroyTarget(visibility_);
    destroyTarget(bloom_);
    destroyTarget(sceneCopy_);
    if (queries_ != VK_NULL_HANDLE) {
        vkDestroyQueryPool(device_, queries_, nullptr);
        queries_ = VK_NULL_HANDLE;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    for (VkPipeline* pipeline : {&gtaoPipeline_, &applyPipeline_, &downPipeline_, &upPipeline_, &compositePipeline_}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    for (VkPipelineLayout* layout : {&pipelineLayout1_, &pipelineLayout2_, &pipelineLayout3_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    for (VkDescriptorSetLayout* layout : {&setLayout1_, &setLayout2_, &setLayout3_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyDescriptorSetLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    for (VkSampler* sampler : {&linear_, &nearest_}) {
        if (*sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, *sampler, nullptr);
            *sampler = VK_NULL_HANDLE;
        }
    }
    slotSets_.clear();
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
