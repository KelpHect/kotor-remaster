#include "render/VulkanFrame.h"

#include "render/VulkanFrameGen.h"
#include "render/VulkanFsr.h"
#include "core/Log.h"

#include <SDL3/SDL.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <vector>

namespace ke {

namespace {

std::vector<char> readShader(const char* name)
{
    const char* base = SDL_GetBasePath();
    const std::filesystem::path path = std::filesystem::path(base != nullptr ? base : ".") / "shaders" / name;
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    if (!file) {
        return {};
    }
    const std::streamoff size = file.tellg();
    file.seekg(0, std::ios::beg);
    std::vector<char> bytes(static_cast<std::size_t>(size));
    if (!bytes.empty() && !file.read(bytes.data(), size)) {
        return {};
    }
    return bytes;
}

// Halton radical inverse (FSR's jitter sequence is Halton(2, 3): super-resolution-ml.md "Camera jitter").
float halton(std::uint32_t index, std::uint32_t base)
{
    float f = 1.0f;
    float result = 0.0f;
    for (std::uint32_t i = index; i > 0; i /= base) {
        f /= static_cast<float>(base);
        result += f * static_cast<float>(i % base);
    }
    return result;
}

struct ComposePush {
    float source[4];
    float view[4];
};

} // namespace

std::uint32_t VulkanFrame::findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
{
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
        if ((typeBits & (1u << i)) != 0 && (memory.memoryTypes[i].propertyFlags & properties) == properties) {
            return i;
        }
    }
    return UINT32_MAX;
}

bool VulkanFrame::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat outputFormat,
                             VkFormat depthFormat, std::string& error, int hdrMode, VkFormat uiFormat)
{
    hdrMode_ = hdrMode;
    uiFormat_ = uiFormat == VK_FORMAT_UNDEFINED ? outputFormat : uiFormat;
    device_ = device;
    physicalDevice_ = physicalDevice;
    outputFormat_ = outputFormat;
    depthFormat_ = depthFormat;
    for (const VkFormat format : {kColourFormat, kMotionFormat, kReactiveFormat}) {
        VkFormatProperties support{};
        vkGetPhysicalDeviceFormatProperties(physicalDevice_, format, &support);
        const VkFormatFeatureFlags needed = VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT | VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT
            | (format == kReactiveFormat ? 0u : VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT);
        if ((support.optimalTilingFeatures & needed) != needed) {
            error = concat("format ", static_cast<int>(format), " lacks attachment/sample support");
            return false;
        }
    }
    VkSamplerCreateInfo sampler{};
    sampler.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    sampler.magFilter = VK_FILTER_LINEAR;
    sampler.minFilter = VK_FILTER_LINEAR;
    sampler.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    sampler.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sampler.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sampler.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    if (vkCreateSampler(device_, &sampler, nullptr, &linear_) != VK_SUCCESS) {
        error = "vkCreateSampler(remaster linear) failed";
        return false;
    }
    sampler.magFilter = VK_FILTER_NEAREST;
    sampler.minFilter = VK_FILTER_NEAREST;
    if (vkCreateSampler(device_, &sampler, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(remaster nearest) failed";
        return false;
    }
    // The SDR compose (debug views and SDR output) renders to the output format; with HDR on it is only used
    // for the debug views, which then show raw values.
    if (!createComposePipeline(error)) {
        return false;
    }
    return hdrMode_ == 0 || createHdrPipeline(error);
}

bool VulkanFrame::createHdrPipeline(std::string& error)
{
    VkDescriptorSetLayoutBinding bindings[2]{};
    for (std::uint32_t i = 0; i < 2; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo setInfo{};
    setInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    setInfo.bindingCount = 2;
    setInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &setInfo, nullptr, &hdrSetLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(hdr) failed";
        return false;
    }
    VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 4};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = 2;
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &size;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &hdrPool_) != VK_SUCCESS) {
        error = "vkCreateDescriptorPool(hdr) failed";
        return false;
    }
    const VkDescriptorSetLayout layouts[2] = {hdrSetLayout_, hdrSetLayout_};
    VkDescriptorSet sets[2]{};
    VkDescriptorSetAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    allocate.descriptorPool = hdrPool_;
    allocate.descriptorSetCount = 2;
    allocate.pSetLayouts = layouts;
    if (vkAllocateDescriptorSets(device_, &allocate, sets) != VK_SUCCESS) {
        error = "vkAllocateDescriptorSets(hdr) failed";
        return false;
    }
    hdrSceneSet_ = sets[0];
    hdrUpscaledSet_ = sets[1];
    VkPushConstantRange push{VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(float) * 12u};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 1;
    layoutInfo.pSetLayouts = &hdrSetLayout_;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &hdrLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(hdr) failed";
        return false;
    }
    return createFullscreenPipeline("remaster_hdr.frag.spv", hdrLayout_, outputFormat_, hdrPipeline_, error);
}

bool VulkanFrame::createComposePipeline(std::string& error)
{
    VkDescriptorSetLayoutBinding bindings[4]{};
    for (std::uint32_t i = 0; i < 4; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo setInfo{};
    setInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    setInfo.bindingCount = 4;
    setInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &setInfo, nullptr, &setLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(compose) failed";
        return false;
    }
    VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 8};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = 2;
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &size;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "vkCreateDescriptorPool(compose) failed";
        return false;
    }
    const VkDescriptorSetLayout layouts[2] = {setLayout_, setLayout_};
    VkDescriptorSet sets[2]{};
    VkDescriptorSetAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    allocate.descriptorPool = pool_;
    allocate.descriptorSetCount = 2;
    allocate.pSetLayouts = layouts;
    if (vkAllocateDescriptorSets(device_, &allocate, sets) != VK_SUCCESS) {
        error = "vkAllocateDescriptorSets(compose) failed";
        return false;
    }
    composeSet_ = sets[0];
    upscaledSet_ = sets[1];
    VkPushConstantRange push{VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(ComposePush)};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 1;
    layoutInfo.pSetLayouts = &setLayout_;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &layout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(compose) failed";
        return false;
    }
    return createFullscreenPipeline("remaster_compose.frag.spv", layout_, outputFormat_, compose_, error);
}

bool VulkanFrame::createFullscreenPipeline(const char* fragmentName, VkPipelineLayout layout, VkFormat format,
                                           VkPipeline& pipeline, std::string& error)
{
    const std::vector<char> vertexCode = readShader("effect.vert.spv");
    const std::vector<char> fragmentCode = readShader(fragmentName);
    if (vertexCode.empty() || fragmentCode.empty()) {
        error = concat("effect.vert.spv / ", fragmentName, " missing");
        return false;
    }
    VkShaderModuleCreateInfo moduleInfo{};
    moduleInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    moduleInfo.codeSize = vertexCode.size();
    moduleInfo.pCode = reinterpret_cast<const std::uint32_t*>(vertexCode.data());
    VkShaderModule vertex = VK_NULL_HANDLE;
    VkShaderModule fragment = VK_NULL_HANDLE;
    vkCreateShaderModule(device_, &moduleInfo, nullptr, &vertex);
    moduleInfo.codeSize = fragmentCode.size();
    moduleInfo.pCode = reinterpret_cast<const std::uint32_t*>(fragmentCode.data());
    vkCreateShaderModule(device_, &moduleInfo, nullptr, &fragment);
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    stages[1].pName = "main";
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
    attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT
        | VK_COLOR_COMPONENT_A_BIT;
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = 1;
    blend.pAttachments = &attachment;
    const VkDynamicState states[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = 2;
    dynamic.pDynamicStates = states;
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
    info.pColorBlendState = &blend;
    info.pDynamicState = &dynamic;
    info.layout = layout;
    const VkResult result = vertex != VK_NULL_HANDLE && fragment != VK_NULL_HANDLE
        ? vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline)
        : VK_ERROR_INITIALIZATION_FAILED;
    if (vertex != VK_NULL_HANDLE) {
        vkDestroyShaderModule(device_, vertex, nullptr);
    }
    if (fragment != VK_NULL_HANDLE) {
        vkDestroyShaderModule(device_, fragment, nullptr);
    }
    if (result != VK_SUCCESS) {
        error = concat(concat("vkCreateGraphicsPipelines(", fragmentName, ") failed: "), static_cast<int>(result));
        return false;
    }
    return true;
}

bool VulkanFrame::createImage(Image& target, VkExtent2D extent, VkFormat format, VkImageUsageFlags usage,
                              VkImageAspectFlags aspect, std::string& error)
{
    VkImageCreateInfo& info = target.info;
    info = {};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.imageType = VK_IMAGE_TYPE_2D;
    info.extent = {extent.width, extent.height, 1};
    info.mipLevels = 1;
    info.arrayLayers = 1;
    info.format = format;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    info.usage = usage;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &info, nullptr, &target.image) != VK_SUCCESS) {
        error = "vkCreateImage(remaster target) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, target.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (allocate.memoryTypeIndex == UINT32_MAX
        || vkAllocateMemory(device_, &allocate, nullptr, &target.memory) != VK_SUCCESS) {
        error = "vkAllocateMemory(remaster target) failed";
        return false;
    }
    vkBindImageMemory(device_, target.image, target.memory, 0);
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = target.image;
    view.viewType = VK_IMAGE_VIEW_TYPE_2D;
    view.format = format;
    view.subresourceRange = {aspect, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &view, nullptr, &target.view) != VK_SUCCESS) {
        error = "vkCreateImageView(remaster target) failed";
        return false;
    }
    return true;
}

void VulkanFrame::destroyImage(Image& target)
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
    target = Image{};
}

void VulkanFrame::destroyTargets()
{
    destroyImage(colour_);
    destroyImage(motion_);
    destroyImage(reactive_);
    destroyImage(outputDepth_);
    destroyImage(upscaled_);
    destroyImage(exposure_);
    exposureFilled_ = false;
    destroyImage(uiLayer_);
    destroyImage(hudless_);
    composeDepth_ = VK_NULL_HANDLE;
}

bool VulkanFrame::configure(const RemasterSettings& settings, VkExtent2D output, std::string& error)
{
    settings_ = settings;
    // The scene depth view is remade around every configure (VulkanScene::resize) and a new handle can equal
    // the destroyed one: the compose set is rewritten on the next frame instead of trusting the handle.
    composeDepth_ = VK_NULL_HANDLE;
    const float ratio = std::max(remasterUpscaleRatio(settings), 1.0f);
    const VkExtent2D render{std::max(1u, static_cast<std::uint32_t>(std::floor(output.width / ratio))),
                            std::max(1u, static_cast<std::uint32_t>(std::floor(output.height / ratio)))};
    if (render.width == render_.width && render.height == render_.height && output.width == output_.width
        && output.height == output_.height && colour_.image != VK_NULL_HANDLE) {
        return true;
    }
    destroyTargets();
    render_ = render;
    output_ = output;
    resetRequested_ = true;
    const VkImageUsageFlags sampled = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    if (!createImage(colour_, render_, kColourFormat,
                     sampled | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
                     VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(motion_, render_, kMotionFormat, sampled, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(reactive_, render_, kReactiveFormat, sampled, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(outputDepth_, output_, depthFormat_, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT,
                        VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, error)
        || !createImage(upscaled_, output_, kColourFormat, VK_IMAGE_USAGE_STORAGE_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                        VK_IMAGE_ASPECT_COLOR_BIT, error)
        || !createImage(exposure_, VkExtent2D{1, 1}, VK_FORMAT_R32_SFLOAT,
                        VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_ASPECT_COLOR_BIT, error)
        || (hdrMode_ != 0
            && !createImage(uiLayer_, output_, uiFormat_, sampled, VK_IMAGE_ASPECT_COLOR_BIT, error))) {
        destroyTargets();
        return false;
    }
    logInfo(concat("Remaster frame: render ", render_.width, "x", render_.height, " output ", output_.width, "x",
                   output_.height, " (", describeRemaster(settings_), ")"));
    return true;
}

void VulkanFrame::updateComposeSet(VkImageView colour, VkImageView depth)
{
    if (composeDepth_ == depth && depth != VK_NULL_HANDLE) {
        return;
    }
    composeDepth_ = depth;
    VkDescriptorImageInfo images[8] = {
        {linear_, colour, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL}, // bilinear when scaled; texelFetch at 1:1
        {nearest_, motion_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        {nearest_, reactive_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        {nearest_, depth, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        {linear_, upscaled_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        {nearest_, motion_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        {nearest_, reactive_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        {nearest_, depth, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
    };
    // A bilinear resample needs the linear sampler on the scene colour.
    images[0].sampler = render_.width == output_.width && render_.height == output_.height ? nearest_ : linear_;
    VkWriteDescriptorSet writes[8]{};
    for (std::uint32_t i = 0; i < 8; ++i) {
        writes[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writes[i].dstSet = i < 4 ? composeSet_ : upscaledSet_;
        writes[i].dstBinding = i % 4;
        writes[i].descriptorCount = 1;
        writes[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        writes[i].pImageInfo = &images[i];
    }
    vkUpdateDescriptorSets(device_, 8, writes, 0, nullptr);
    if (hdrMode_ != 0 && hdrSceneSet_ != VK_NULL_HANDLE) {
        VkDescriptorImageInfo hdrImages[4] = {
            {images[0].sampler, colour, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
            {nearest_, uiLayer_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
            {nearest_, upscaled_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
            {nearest_, uiLayer_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL},
        };
        VkWriteDescriptorSet hdrWrites[4]{};
        for (std::uint32_t i = 0; i < 4; ++i) {
            hdrWrites[i].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            hdrWrites[i].dstSet = i < 2 ? hdrSceneSet_ : hdrUpscaledSet_;
            hdrWrites[i].dstBinding = i % 2;
            hdrWrites[i].descriptorCount = 1;
            hdrWrites[i].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
            hdrWrites[i].pImageInfo = &hdrImages[i];
        }
        vkUpdateDescriptorSets(device_, 4, hdrWrites, 0, nullptr);
    }
}

const SceneMotion& VulkanFrame::beginFrame(const SceneCamera& camera, bool sceneChanged, double frameMs)
{
    frameMs_ = frameMs > 0.0 ? frameMs : 16.7;
    const float aspect = render_.height > 0 ? static_cast<float>(render_.width) / static_cast<float>(render_.height) : 1.0f;
    float unjittered[16];
    VulkanScene::viewProjectionFor(camera, aspect, unjittered);
    // A cut: a new scene, a teleport, or a camera that turned or zoomed too far for any history to apply
    // (dialogue shot changes). Engine thresholds, not retail values.
    bool cut = sceneChanged || !hasPrevious_ || resetRequested_;
    resetRequested_ = false;
    if (!cut) {
        const kotor::Vec3 moved = camera.eye - previousCamera_.eye;
        const float turn = kotor::dot(kotor::normalize(camera.forward), kotor::normalize(previousCamera_.forward));
        cut = kotor::length(moved) > 4.0f || turn < 0.85f || std::abs(camera.fovYDegrees - previousCamera_.fovYDegrees) > 5.0f;
    }
    reset_ = cut;
    // Jitter only when a temporal upscaler consumes it; Halton(2, 3) over ceil(8 ratio^2) phases.
    jitterPixels_[0] = 0.0f;
    jitterPixels_[1] = 0.0f;
    if (temporal() && settings_.jitter && render_.width > 0 && output_.width > 0) {
        const float ratio = static_cast<float>(output_.width) / static_cast<float>(render_.width);
        const std::uint32_t phases = std::max(1u, static_cast<std::uint32_t>(std::ceil(8.0f * ratio * ratio)));
        const std::uint32_t index = static_cast<std::uint32_t>(jitterIndex_++ % phases) + 1u;
        jitterPixels_[0] = halton(index, 2) - 0.5f;
        jitterPixels_[1] = halton(index, 3) - 0.5f;
    }
    SceneMotion& m = motionState_;
    std::memcpy(m.unjittered, unjittered, sizeof(unjittered));
    std::memcpy(m.previous, cut ? unjittered : previousUnjittered_, sizeof(unjittered));
    // Pixels to clip units. The scene's projection flips Y, so clip Y already runs down the image.
    m.jitterClip[0] = render_.width > 0 ? 2.0f * jitterPixels_[0] / static_cast<float>(render_.width) : 0.0f;
    m.jitterClip[1] = render_.height > 0 ? 2.0f * jitterPixels_[1] / static_cast<float>(render_.height) : 0.0f;
    // FSR's recommended texture LOD bias (super-resolution-ml.md "Mipmap biasing"): log2(render / output) - 1.
    m.mipBias = temporal() && output_.width > 0
        ? std::log2(static_cast<float>(render_.width) / static_cast<float>(output_.width)) - 1.0f : 0.0f;
    std::memcpy(m.viewProjection, unjittered, sizeof(unjittered));
    for (int column = 0; column < 4; ++column) {
        m.viewProjection[column * 4 + 0] += m.jitterClip[0] * unjittered[column * 4 + 3];
        m.viewProjection[column * 4 + 1] += m.jitterClip[1] * unjittered[column * 4 + 3];
    }
    m.cut = cut;
    std::memcpy(previousUnjittered_, unjittered, sizeof(unjittered));
    previousCamera_ = camera;
    hasPrevious_ = true;
    return m;
}

void VulkanFrame::prepareTargets(VkCommandBuffer commandBuffer)
{
    VkImageMemoryBarrier barriers[3]{};
    const VkImage images[3] = {colour_.image, motion_.image, reactive_.image};
    for (int i = 0; i < 3; ++i) {
        barriers[i].sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barriers[i].oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        barriers[i].newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        barriers[i].srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barriers[i].dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barriers[i].image = images[i];
        barriers[i].subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        barriers[i].srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
        barriers[i].dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT;
    }
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0, nullptr, 0, nullptr, 3, barriers);
    if (exposure_.image != VK_NULL_HANDLE && !exposureFilled_) {
        // Once per image: 1.0, then read-only for good (FSR reads it in SHADER_READ_ONLY_OPTIMAL, as its inputs).
        VkImageMemoryBarrier toFill{};
        toFill.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        toFill.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        toFill.newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
        toFill.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toFill.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toFill.image = exposure_.image;
        toFill.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        toFill.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &toFill);
        VkClearColorValue one{};
        one.float32[0] = 1.0f;
        vkCmdClearColorImage(commandBuffer, exposure_.image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, &one, 1,
                             &toFill.subresourceRange);
        VkImageMemoryBarrier toRead = toFill;
        toRead.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
        toRead.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        toRead.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        toRead.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &toRead);
        exposureFilled_ = true;
    }
}

void VulkanFrame::prepareOutputDepth(VkCommandBuffer commandBuffer)
{
    if (outputDepth_.image == VK_NULL_HANDLE) {
        return;
    }
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    barrier.newLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = outputDepth_.image;
    barrier.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
    barrier.srcAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT, VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT,
                         0, 0, nullptr, 0, nullptr, 1, &barrier);
}

void VulkanFrame::resolve(VkCommandBuffer commandBuffer, VulkanScene& scene, VkImage outputImage,
                          VkImageView outputView, const SceneCamera& camera)
{
    (void)outputImage;
    (void)camera;
    // Scene targets and depth become readable.
    VkImageMemoryBarrier barriers[4]{};
    const VkImage images[3] = {colour_.image, motion_.image, reactive_.image};
    for (int i = 0; i < 3; ++i) {
        barriers[i].sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barriers[i].oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        barriers[i].newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        barriers[i].srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barriers[i].dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barriers[i].image = images[i];
        barriers[i].subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        barriers[i].srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        barriers[i].dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    }
    barriers[3] = barriers[0];
    barriers[3].oldLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    barriers[3].newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    barriers[3].image = scene.depthImage();
    barriers[3].subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
    barriers[3].srcAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT; // FSR reads it in this layout too
    const std::uint32_t count = scene.depthImage() != VK_NULL_HANDLE ? 4u : 3u;
    vkCmdPipelineBarrier(commandBuffer,
                         VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                         VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0, nullptr,
                         0, nullptr, count, barriers);
    updateComposeSet(colour_.view, scene.depthSampleView());

    // FSR: the scene, depth, motion and reactive mask in, the output-size image out (SHADER_READ_ONLY on both
    // sides of the dispatch; the runtime moves the output to GENERAL and back itself).
    bool upscaled = false;
    upscaledThisFrame_ = false;
    if (fsr_ != nullptr && fsr_->ready() && settings_.debugView == RemasterDebugView::None) {
        VkImageMemoryBarrier toRead{};
        toRead.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        toRead.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        toRead.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        toRead.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toRead.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toRead.image = upscaled_.image;
        toRead.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        toRead.srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
        toRead.dstAccessMask = VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_SHADER_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                             0, 0, nullptr, 0, nullptr, 1, &toRead);
        VulkanFsr::Inputs in;
        in.colour = colour_.image;
        in.colourInfo = colour_.info;
        in.depth = scene.depthImage();
        in.depthInfo = scene.depthImageInfo();
        in.motion = motion_.image;
        in.motionInfo = motion_.info;
        in.reactive = reactive_.image;
        in.reactiveInfo = reactive_.info;
        in.exposure = exposureFilled_ ? exposure_.image : VK_NULL_HANDLE;
        in.exposureInfo = exposure_.info;
        in.output = upscaled_.image;
        in.outputInfo = upscaled_.info;
        in.render = render_;
        in.upscale = output_;
        in.jitterX = jitterPixels_[0];
        in.jitterY = jitterPixels_[1];
        in.frameMs = static_cast<float>(frameMs_);
        in.reset = reset_;
        in.sharpness = settings_.sharpness;
        in.nearClip = camera.nearClip;
        in.farClip = camera.farClip;
        in.fovYRadians = camera.fovYDegrees * 3.14159265358979323846f / 180.0f;
        upscaled = fsr_->dispatch(commandBuffer, in);
        VkMemoryBarrier written{};
        written.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
        written.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
        written.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                             0, 1, &written, 0, nullptr, 0, nullptr);
    }

    // FSR frame generation: the same depth and motion vectors (readable here) as this frame's inputs.
    frameGenPrepared_ = false;
    if (frameGen_ != nullptr && frameGen_->ready() && hudless_.image != VK_NULL_HANDLE && frameGenId_ != 0
        && settings_.debugView == RemasterDebugView::None && scene.depthImage() != VK_NULL_HANDLE) {
        VulkanFrameGen::Prepare in;
        in.depth = scene.depthImage();
        in.depthInfo = scene.depthImageInfo();
        in.motion = motion_.image;
        in.motionInfo = motion_.info;
        in.render = render_;
        in.jitterX = temporal() ? jitterPixels_[0] : 0.0f;
        in.jitterY = temporal() ? jitterPixels_[1] : 0.0f;
        in.frameMs = static_cast<float>(frameMs_);
        in.reset = reset_;
        in.nearClip = camera.nearClip;
        in.farClip = camera.farClip;
        in.fovYRadians = camera.fovYDegrees * 3.14159265358979323846f / 180.0f;
        const kotor::Vec3 f = camera.forward;
        const kotor::Vec3 u = camera.up;
        float right[3] = {f.y * u.z - f.z * u.y, f.z * u.x - f.x * u.z, f.x * u.y - f.y * u.x};
        const float length = std::sqrt(right[0] * right[0] + right[1] * right[1] + right[2] * right[2]);
        for (float& c : right) {
            c = length > 0.0f ? c / length : 0.0f;
        }
        const float position[3] = {camera.eye.x, camera.eye.y, camera.eye.z};
        const float forward[3] = {f.x, f.y, f.z};
        const float up[3] = {u.x, u.y, u.z};
        std::copy(position, position + 3, in.position);
        std::copy(forward, forward + 3, in.forward);
        std::copy(up, up + 3, in.up);
        std::copy(right, right + 3, in.right);
        frameGenPrepared_ = frameGen_->prepare(commandBuffer, frameGenId_, in);
    }

    upscaledThisFrame_ = upscaled;
    // Compose over the whole output image (HDR output composes later, over the UI layer: composeHdr).
    if (hdrMode_ == 0) {
    VkRenderingAttachmentInfo colour{};
    colour.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    colour.imageView = outputView;
    colour.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    colour.loadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE;
    colour.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    VkRenderingInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    rendering.renderArea.extent = output_;
    rendering.layerCount = 1;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachments = &colour;
    vkCmdBeginRendering(commandBuffer, &rendering);
    VkViewport viewport{0.0f, 0.0f, static_cast<float>(output_.width), static_cast<float>(output_.height), 0.0f, 1.0f};
    VkRect2D scissor{{0, 0}, output_};
    vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
    vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, compose_);
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1,
                            upscaled ? &upscaledSet_ : &composeSet_, 0, nullptr);
    ComposePush push{};
    const VkExtent2D source = upscaled ? output_ : render_;
    push.source[0] = static_cast<float>(source.width);
    push.source[1] = static_cast<float>(source.height);
    push.source[2] = source.width == output_.width && source.height == output_.height ? 1.0f : 0.0f;
    push.view[0] = static_cast<float>(settings_.debugView);
    vkCmdPushConstants(commandBuffer, layout_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(push), &push);
    vkCmdDraw(commandBuffer, 3, 1, 0, 0);
    vkCmdEndRendering(commandBuffer);
    }

    // The scene depth back to an attachment (the stencil probe and the next frame expect it there).
    if (scene.depthImage() != VK_NULL_HANDLE) {
        VkImageMemoryBarrier back = barriers[3];
        back.oldLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        back.newLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        back.srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
        back.dstAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                             VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr,
                             0, nullptr, 1, &back);
    }
}

void VulkanFrame::prepareUiLayer(VkCommandBuffer commandBuffer)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    barrier.newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = uiLayer_.image;
    barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    barrier.srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
    barrier.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                         VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0, nullptr, 0, nullptr, 1, &barrier);
}

bool VulkanFrame::enableHudless(std::string& error)
{
    destroyImage(hudless_);
    // TRANSFER_SRC: frame generation copies its interpolation source (this image, as HUDLessColor) to its
    // previous-frame copy every frame (ffx_frameinterpolation.cpp: CURRENT_ to PREVIOUS_INTERPOLATION_SOURCE).
    return createImage(hudless_, output_, outputFormat_,
                       VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT
                           | VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
                       VK_IMAGE_ASPECT_COLOR_BIT, error);
}

void VulkanFrame::captureHudless(VkCommandBuffer commandBuffer, VkImage swapchainImage)
{
    VkImageMemoryBarrier barriers[2]{};
    for (VkImageMemoryBarrier& barrier : barriers) {
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    }
    barriers[1].image = hudless_.image;
    barriers[1].oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    barriers[1].srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
    if (hdrMode_ != 0) {
        // The scene alone, through the same output mapping as the presented frame.
        barriers[1].newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        barriers[1].dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                             VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0, nullptr, 0, nullptr, 1, &barriers[1]);
        composeHdr(commandBuffer, hudless_.view, true);
        barriers[1].oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        barriers[1].newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        barriers[1].srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        barriers[1].dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                             VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0, nullptr, 0, nullptr, 1, &barriers[1]);
        return;
    }
    barriers[0].image = swapchainImage;
    barriers[0].oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barriers[0].newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    barriers[0].srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    barriers[0].dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    barriers[1].newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    barriers[1].dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                         VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr, 0, nullptr, 2, barriers);
    VkImageCopy copy{};
    copy.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    copy.dstSubresource = copy.srcSubresource;
    copy.extent = {output_.width, output_.height, 1};
    vkCmdCopyImage(commandBuffer, swapchainImage, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, hudless_.image,
                   VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &copy);
    barriers[0].oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    barriers[0].newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    barriers[0].srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    barriers[0].dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT;
    barriers[1].oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    barriers[1].newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    barriers[1].srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    barriers[1].dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT,
                         VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 0,
                         nullptr, 0, nullptr, 2, barriers);
}

void VulkanFrame::composeHdr(VkCommandBuffer commandBuffer, VkImageView outputView, bool noUi)
{
    VkImageMemoryBarrier toRead{};
    toRead.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    toRead.oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    toRead.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    toRead.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    toRead.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    toRead.image = uiLayer_.image;
    toRead.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    toRead.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    toRead.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    if (!noUi) {
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                             VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, 0, 0, nullptr, 0, nullptr, 1, &toRead);
    }
    VkRenderingAttachmentInfo colour{};
    colour.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    colour.imageView = outputView;
    colour.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    colour.loadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE;
    colour.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    VkRenderingInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    rendering.renderArea.extent = output_;
    rendering.layerCount = 1;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachments = &colour;
    vkCmdBeginRendering(commandBuffer, &rendering);
    VkViewport viewport{0.0f, 0.0f, static_cast<float>(output_.width), static_cast<float>(output_.height), 0.0f, 1.0f};
    VkRect2D scissor{{0, 0}, output_};
    vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
    vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, hdrPipeline_);
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, hdrLayout_, 0, 1,
                            upscaledThisFrame_ ? &hdrUpscaledSet_ : &hdrSceneSet_, 0, nullptr);
    const VkExtent2D source = upscaledThisFrame_ ? output_ : render_;
    float push[12] = {
        static_cast<float>(source.width), static_cast<float>(source.height),
        source.width == output_.width && source.height == output_.height ? 1.0f : 0.0f, noUi ? 1.0f : 0.0f,
        hdrLevels_.paperWhite, hdrLevels_.peak, hdrLevels_.black, hdrLevels_.knee,
        hdrMode_ == 2 ? 1.0f : 0.0f, hdrLevels_.wideGamut ? 1.0f : 0.0f, hdrLevels_.calibrate ? 1.0f : 0.0f, 0.0f,
    };
    vkCmdPushConstants(commandBuffer, hdrLayout_, VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(push), push);
    vkCmdDraw(commandBuffer, 3, 1, 0, 0);
    vkCmdEndRendering(commandBuffer);
}

const char* VulkanFrame::upscalerLabel() const
{
    return temporal() ? "fsr" : (render_.width == output_.width ? "copy" : "bilinear");
    // (the FSR version is VulkanFsr::versionName)
}

void VulkanFrame::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    destroyTargets();
    if (compose_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, compose_, nullptr);
    }
    if (hdrPipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, hdrPipeline_, nullptr);
        hdrPipeline_ = VK_NULL_HANDLE;
    }
    if (hdrLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, hdrLayout_, nullptr);
        hdrLayout_ = VK_NULL_HANDLE;
    }
    if (hdrPool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, hdrPool_, nullptr);
        hdrPool_ = VK_NULL_HANDLE;
        hdrSceneSet_ = VK_NULL_HANDLE;
        hdrUpscaledSet_ = VK_NULL_HANDLE;
    }
    if (hdrSetLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, hdrSetLayout_, nullptr);
        hdrSetLayout_ = VK_NULL_HANDLE;
    }
    if (layout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, layout_, nullptr);
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
    }
    if (setLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
    }
    for (VkSampler sampler : {linear_, nearest_}) {
        if (sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, sampler, nullptr);
        }
    }
    compose_ = VK_NULL_HANDLE;
    layout_ = VK_NULL_HANDLE;
    pool_ = VK_NULL_HANDLE;
    setLayout_ = VK_NULL_HANDLE;
    linear_ = VK_NULL_HANDLE;
    nearest_ = VK_NULL_HANDLE;
    composeSet_ = VK_NULL_HANDLE;
    upscaledSet_ = VK_NULL_HANDLE;
    render_ = {};
    output_ = {};
    hasPrevious_ = false;
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
