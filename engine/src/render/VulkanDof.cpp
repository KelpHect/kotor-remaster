// Capture tooling: half-resolution gather depth of field on the remaster scene target (see VulkanDof.h).

#include "render/VulkanDof.h"
#include "render/VulkanDofShaders.h"
#include "render/VulkanPostFxShaders.h"

#include "core/Log.h"

#include <algorithm>
#include <cmath>

namespace ke {

namespace {

struct DofPush {
    float texel[2];
    float nearClip;
    float farClip;
    float focus;
    float cocScale;
    float maxCoc;
    float sceneGamma;
};
static_assert(sizeof(DofPush) == 32);

// The largest blur radius: 2% of the render height (21 px at 1080p), in half-resolution pixels.
constexpr float kMaxCocOfHeight = 0.01f;

void barrier(VkCommandBuffer cmd, VkImage image, VkImageLayout from, VkImageLayout to, VkPipelineStageFlags srcStage,
             VkAccessFlags srcAccess, VkPipelineStageFlags dstStage, VkAccessFlags dstAccess)
{
    VkImageMemoryBarrier b{};
    b.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    b.oldLayout = from;
    b.newLayout = to;
    b.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    b.image = image;
    b.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    b.srcAccessMask = srcAccess;
    b.dstAccessMask = dstAccess;
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &b);
}

void beginPass(VkCommandBuffer cmd, VkImageView view, VkExtent2D extent, bool load)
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
    const VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent.width), static_cast<float>(extent.height), 0.0f, 1.0f};
    const VkRect2D scissor{{0, 0}, extent};
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
}

constexpr VkPipelineStageFlags kColourOut = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
constexpr VkPipelineStageFlags kFragment = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
constexpr VkAccessFlags kColourWrite = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
constexpr VkAccessFlags kColourReadWrite = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
constexpr VkAccessFlags kShaderRead = VK_ACCESS_SHADER_READ_BIT;

} // namespace

float VulkanDof::cocScale(const DepthOfField& settings, float fovYDegrees, float heightPixels)
{
    const float sensor = std::max(settings.sensorHeight, 1e-4f);
    const float tanHalf = std::tan(std::clamp(fovYDegrees, 1.0f, 170.0f) * 0.5f * 3.14159265f / 180.0f);
    const float focal = sensor * 0.5f / tanHalf;
    const float aperture = focal / std::max(settings.fNumber, 0.1f);
    const float focus = std::max(settings.focusDistance, focal * 2.0f);
    // CoC diameter on the sensor per unit of (z - focus) / z, to a radius in pixels.
    return aperture * focal / (focus - focal) / sensor * heightPixels * 0.5f;
}

bool VulkanDof::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat,
                           std::uint32_t frameSlots, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    colourFormat_ = colourFormat;
    slots_ = std::max(frameSlots, 1u);
    VkFormatProperties support{};
    vkGetPhysicalDeviceFormatProperties(physicalDevice_, halfFormat_, &support);
    const VkFormatFeatureFlags needed = VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT;
    if ((support.optimalTilingFeatures & needed) != needed) {
        error = "R16G16B16A16_SFLOAT cannot be a filtered render target";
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
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &linear_) != VK_SUCCESS) {
        error = "vkCreateSampler(dof linear) failed";
        return false;
    }
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(dof nearest) failed";
        return false;
    }
    VkDescriptorSetLayoutBinding bindings[2]{};
    for (std::uint32_t i = 0; i < 2; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = 1;
    layoutInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &layout1_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(dof) failed";
        return false;
    }
    layoutInfo.bindingCount = 2;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &layout2_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(dof 2) failed";
        return false;
    }
    const VkPushConstantRange push{VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(DofPush)};
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 1;
    pipelineLayoutInfo.pushConstantRangeCount = 1;
    pipelineLayoutInfo.pPushConstantRanges = &push;
    pipelineLayoutInfo.pSetLayouts = &layout1_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout1_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(dof) failed";
        return false;
    }
    pipelineLayoutInfo.pSetLayouts = &layout2_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout2_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(dof 2) failed";
        return false;
    }
    prefilterPipeline_ = makePipeline(kDofPrefilterFragSpv, sizeof(kDofPrefilterFragSpv), pipelineLayout2_, halfFormat_, false);
    gatherPipeline_ = makePipeline(kDofGatherFragSpv, sizeof(kDofGatherFragSpv), pipelineLayout1_, halfFormat_, false);
    compositePipeline_ = makePipeline(kDofCompositeFragSpv, sizeof(kDofCompositeFragSpv), pipelineLayout2_, colourFormat_, true);
    if (prefilterPipeline_ == VK_NULL_HANDLE || gatherPipeline_ == VK_NULL_HANDLE || compositePipeline_ == VK_NULL_HANDLE) {
        error = "depth of field pipelines could not be created";
        shutdown();
        return false;
    }
    logInfo("Capture depth of field: half-resolution gather (48 taps), before bloom and the tone map");
    return true;
}

VkPipeline VulkanDof::makePipeline(const std::uint32_t* code, std::size_t bytes, VkPipelineLayout layout,
                                   VkFormat format, bool blend)
{
    const auto module = [&](const std::uint32_t* words, std::size_t size) {
        VkShaderModuleCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
        info.codeSize = size;
        info.pCode = words;
        VkShaderModule made = VK_NULL_HANDLE;
        vkCreateShaderModule(device_, &info, nullptr, &made);
        return made;
    };
    const VkShaderModule vertex = module(kPostFullscreenVertSpv, sizeof(kPostFullscreenVertSpv));
    const VkShaderModule fragment = module(code, bytes);
    VkPipeline pipeline = VK_NULL_HANDLE;
    if (vertex != VK_NULL_HANDLE && fragment != VK_NULL_HANDLE) {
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
        if (blend) {
            // scene = mix(scene, blurred, alpha); the scene's alpha is left alone.
            attachment.blendEnable = VK_TRUE;
            attachment.srcColorBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
            attachment.dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
            attachment.colorBlendOp = VK_BLEND_OP_ADD;
            attachment.srcAlphaBlendFactor = VK_BLEND_FACTOR_ZERO;
            attachment.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
            attachment.alphaBlendOp = VK_BLEND_OP_ADD;
        } else {
            attachment.colorWriteMask |= VK_COLOR_COMPONENT_A_BIT;
        }
        VkPipelineColorBlendStateCreateInfo blendState{};
        blendState.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        blendState.attachmentCount = 1;
        blendState.pAttachments = &attachment;
        const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dynamic{};
        dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
        dynamic.dynamicStateCount = 2;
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
        if (vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline) != VK_SUCCESS) {
            pipeline = VK_NULL_HANDLE;
        }
    }
    for (VkShaderModule made : {vertex, fragment}) {
        if (made != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, made, nullptr);
        }
    }
    return pipeline;
}

bool VulkanDof::createTarget(Target& target, VkExtent2D extent, std::string& error)
{
    destroyTarget(target);
    VkImageCreateInfo imageInfo{};
    imageInfo.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    imageInfo.imageType = VK_IMAGE_TYPE_2D;
    imageInfo.extent = {extent.width, extent.height, 1};
    imageInfo.mipLevels = 1;
    imageInfo.arrayLayers = 1;
    imageInfo.format = halfFormat_;
    imageInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
    imageInfo.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    imageInfo.usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    imageInfo.samples = VK_SAMPLE_COUNT_1_BIT;
    imageInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &imageInfo, nullptr, &target.image) != VK_SUCCESS) {
        target.image = VK_NULL_HANDLE;
        error = "vkCreateImage(dof) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, target.image, &requirements);
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    std::uint32_t type = UINT32_MAX;
    for (std::uint32_t i = 0; i < memory.memoryTypeCount && type == UINT32_MAX; ++i) {
        if ((requirements.memoryTypeBits & (1u << i)) != 0
            && (memory.memoryTypes[i].propertyFlags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0) {
            type = i;
        }
    }
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = type;
    if (type == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &target.memory) != VK_SUCCESS) {
        target.memory = VK_NULL_HANDLE;
        error = "vkAllocateMemory(dof) failed";
        return false;
    }
    vkBindImageMemory(device_, target.image, target.memory, 0);
    VkImageViewCreateInfo viewInfo{};
    viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    viewInfo.image = target.image;
    viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
    viewInfo.format = halfFormat_;
    viewInfo.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &viewInfo, nullptr, &target.view) != VK_SUCCESS) {
        target.view = VK_NULL_HANDLE;
        error = "vkCreateImageView(dof) failed";
        return false;
    }
    return true;
}

void VulkanDof::destroyTarget(Target& target)
{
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

void VulkanDof::writeSet(VkDescriptorSet set, std::uint32_t binding, VkSampler sampler, VkImageView view,
                         VkImageLayout layout)
{
    const VkDescriptorImageInfo image{sampler, view, layout};
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = set;
    write.dstBinding = binding;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    write.pImageInfo = &image;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
}

bool VulkanDof::resize(VkExtent2D extent, std::string& error)
{
    if (!ready() || extent.width == 0 || extent.height == 0) {
        return true;
    }
    extent_ = extent;
    half_ = {std::max((extent.width + 1u) / 2u, 1u), std::max((extent.height + 1u) / 2u, 1u)};
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    if (!createTarget(halfScene_, half_, error) || !createTarget(blur_, half_, error)) {
        return false;
    }
    const VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 4u * slots_ + 1u};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = 2u * slots_ + 1u;
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &size;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        pool_ = VK_NULL_HANDLE;
        error = "vkCreateDescriptorPool(dof) failed";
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
    slotSets_.assign(slots_, SlotSets{});
    for (SlotSets& sets : slotSets_) {
        sets.prefilter = allocate(layout2_);
        sets.composite = allocate(layout2_);
    }
    gatherSet_ = allocate(layout1_);
    writeSet(gatherSet_, 0, nearest_, halfScene_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    return true;
}

void VulkanDof::record(VkCommandBuffer cmd, std::uint32_t slot, VkImage colour, VkImageView colourView,
                       VkImageView depthView, VkImageLayout depthLayout, const Camera& camera,
                       const DepthOfField& settings)
{
    if (!ready() || !settings.on || slot >= slotSets_.size() || extent_.width == 0 || colourView == VK_NULL_HANDLE
        || depthView == VK_NULL_HANDLE || halfScene_.view == VK_NULL_HANDLE) {
        return;
    }
    SlotSets& sets = slotSets_[slot];
    if (sets.colourView != colourView || sets.depthView != depthView) {
        writeSet(sets.prefilter, 0, nearest_, colourView, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        writeSet(sets.prefilter, 1, nearest_, depthView, depthLayout);
        writeSet(sets.composite, 0, linear_, blur_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        writeSet(sets.composite, 1, nearest_, depthView, depthLayout);
        sets.colourView = colourView;
        sets.depthView = depthView;
    }
    DofPush push{};
    push.nearClip = camera.nearClip;
    push.farClip = camera.farClip;
    push.focus = std::max(settings.focusDistance, 0.01f);
    push.cocScale = cocScale(settings, camera.fovYDegrees, static_cast<float>(extent_.height));
    push.maxCoc = std::max(static_cast<float>(extent_.height) * kMaxCocOfHeight, 1.0f);
    push.sceneGamma = camera.sceneGamma;

    // 1. Prefilter: the scene (sampled) to half resolution.
    barrier(cmd, colour, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kColourOut,
            kColourWrite, kFragment, kShaderRead);
    barrier(cmd, halfScene_.image, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, 0,
            kColourOut, kColourWrite);
    beginPass(cmd, halfScene_.view, half_, false);
    push.texel[0] = 1.0f / static_cast<float>(extent_.width);
    push.texel[1] = 1.0f / static_cast<float>(extent_.height);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, prefilterPipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout2_, 0, 1, &sets.prefilter, 0, nullptr);
    vkCmdPushConstants(cmd, pipelineLayout2_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(push), &push);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
    barrier(cmd, halfScene_.image, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            kColourOut, kColourWrite, kFragment, kShaderRead);

    // 2. Gather at half resolution.
    barrier(cmd, blur_.image, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment, 0,
            kColourOut, kColourWrite);
    beginPass(cmd, blur_.view, half_, false);
    push.texel[0] = 1.0f / static_cast<float>(half_.width);
    push.texel[1] = 1.0f / static_cast<float>(half_.height);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, gatherPipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout1_, 0, 1, &gatherSet_, 0, nullptr);
    vkCmdPushConstants(cmd, pipelineLayout1_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(push), &push);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
    barrier(cmd, blur_.image, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            kColourOut, kColourWrite, kFragment, kShaderRead);

    // 3. Composite over the scene (an attachment again).
    barrier(cmd, colour, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, kFragment,
            kShaderRead, kColourOut, kColourReadWrite);
    beginPass(cmd, colourView, extent_, true);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, compositePipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout2_, 0, 1, &sets.composite, 0, nullptr);
    vkCmdPushConstants(cmd, pipelineLayout2_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(push), &push);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
    VkMemoryBarrier done{};
    done.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    done.srcAccessMask = kColourWrite;
    done.dstAccessMask = kColourReadWrite | kShaderRead | VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(cmd, kColourOut, kColourOut | kFragment | VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1, &done, 0,
                         nullptr, 0, nullptr);
}

void VulkanDof::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    destroyTarget(halfScene_);
    destroyTarget(blur_);
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    for (VkPipeline* pipeline : {&prefilterPipeline_, &gatherPipeline_, &compositePipeline_}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    for (VkPipelineLayout* layout : {&pipelineLayout1_, &pipelineLayout2_}) {
        if (*layout != VK_NULL_HANDLE) {
            vkDestroyPipelineLayout(device_, *layout, nullptr);
            *layout = VK_NULL_HANDLE;
        }
    }
    for (VkDescriptorSetLayout* layout : {&layout1_, &layout2_}) {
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
    gatherSet_ = VK_NULL_HANDLE;
    extent_ = {};
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
