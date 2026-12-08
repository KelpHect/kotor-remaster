// Remaster heat haze: a refraction pass on the HDR scene target before the upscaler (see VulkanHeatHaze.h).

#include "render/VulkanHeatHaze.h"
#include "render/ShaderInterface.h"
#include "render/VulkanPostFxShaders.h"
#include "render/VulkanScene.h"
#include "render/VulkanVfxShaders.h"

#include "core/Log.h"
#include "kotor/SceneLight.h"

#include <algorithm>
#include <cmath>
#include <cstring>

namespace ke {

namespace {

constexpr int kMaxSources = 16;

struct HazeFrame {
    float invViewProj[16];
    float eye[4];
    float shape[4];
    float params[4];
    float extent[4];
    float source[kMaxSources][4];
    float sourceShape[kMaxSources][4];
    float mirage[4]; // lane worlds: x strength, y tan of the band's depth below the horizon, z start (m), w far (m)
};
static_assert(sizeof(HazeFrame) == shader_interface::kHeatHazeFragSet0Binding2BlockBytes);
static_assert(kMaxSources == static_cast<int>(kotor::kMaxHeatSources));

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

std::uint32_t memoryType(VkPhysicalDevice physical, std::uint32_t bits, VkMemoryPropertyFlags wanted)
{
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physical, &memory);
    for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
        if ((bits & (1u << i)) != 0 && (memory.memoryTypes[i].propertyFlags & wanted) == wanted) {
            return i;
        }
    }
    return UINT32_MAX;
}

void imageBarrier(VkCommandBuffer cmd, VkImage image, VkImageLayout from, VkImageLayout to,
                  VkPipelineStageFlags srcStage, VkAccessFlags srcAccess, VkPipelineStageFlags dstStage,
                  VkAccessFlags dstAccess)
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

VkShaderModule makeModule(VkDevice device, const std::uint32_t* words, std::size_t bytes)
{
    VkShaderModuleCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    info.codeSize = bytes;
    info.pCode = words;
    VkShaderModule made = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device, &info, nullptr, &made) != VK_SUCCESS) {
        return VK_NULL_HANDLE;
    }
    return made;
}

} // namespace

bool VulkanHeatHaze::wanted(const kotor::Scene* scene)
{
    if (scene == nullptr) {
        return false;
    }
    const kotor::HeatHazeSettings* haze = kotor::sceneHeatHaze(*scene);
    return haze != nullptr && (haze->strength > 0.0f || !haze->sources.empty() || haze->fires);
}

bool VulkanHeatHaze::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkFormat colourFormat,
                                VkFormat reactiveFormat, std::uint32_t frameSlots, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    colourFormat_ = colourFormat;
    reactiveFormat_ = reactiveFormat;
    slots_ = std::max(frameSlots, 1u);

    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_LINEAR;
    samplerInfo.minFilter = VK_FILTER_LINEAR;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_NEAREST;
    samplerInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &linear_) != VK_SUCCESS) {
        error = "vkCreateSampler(heat haze linear) failed";
        return false;
    }
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(heat haze nearest) failed";
        return false;
    }
    VkDescriptorSetLayoutBinding bindings[3]{};
    for (std::uint32_t i = 0; i < 3; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorType = i == 2 ? VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER : VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        bindings[i].descriptorCount = 1;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = 3;
    layoutInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &setLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(heat haze) failed";
        return false;
    }
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 1;
    pipelineLayoutInfo.pSetLayouts = &setLayout_;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(heat haze) failed";
        return false;
    }

    // One uniform block per frame slot, host visible.
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    const VkDeviceSize align = std::max<VkDeviceSize>(properties.limits.minUniformBufferOffsetAlignment, 16u);
    uniformStride_ = (sizeof(HazeFrame) + align - 1u) / align * align;
    VkBufferCreateInfo bufferInfo{};
    bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bufferInfo.size = uniformStride_ * slots_;
    bufferInfo.usage = VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT;
    bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_, &bufferInfo, nullptr, &uniforms_) != VK_SUCCESS) {
        uniforms_ = VK_NULL_HANDLE;
        error = "vkCreateBuffer(heat haze) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetBufferMemoryRequirements(device_, uniforms_, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = memoryType(physicalDevice_, requirements.memoryTypeBits,
                                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (allocate.memoryTypeIndex == UINT32_MAX
        || vkAllocateMemory(device_, &allocate, nullptr, &uniformMemory_) != VK_SUCCESS) {
        uniformMemory_ = VK_NULL_HANDLE;
        error = "vkAllocateMemory(heat haze) failed";
        return false;
    }
    vkBindBufferMemory(device_, uniforms_, uniformMemory_, 0);
    if (vkMapMemory(device_, uniformMemory_, 0, VK_WHOLE_SIZE, 0, &uniformMapped_) != VK_SUCCESS) {
        uniformMapped_ = nullptr;
        error = "vkMapMemory(heat haze) failed";
        return false;
    }

    const VkShaderModule vertex = makeModule(device_, kPostFullscreenVertSpv, sizeof(kPostFullscreenVertSpv));
    const VkShaderModule fragment = makeModule(device_, kHeatHazeFragSpv, sizeof(kHeatHazeFragSpv));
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
        VkPipelineColorBlendAttachmentState attachments[2]{};
        attachments[0].colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT
            | VK_COLOR_COMPONENT_A_BIT;
        // The reactive mask: MAX with what the scene's blended surfaces wrote (docs/remaster/frame.md).
        attachments[1].colorWriteMask = VK_COLOR_COMPONENT_R_BIT;
        attachments[1].blendEnable = VK_TRUE;
        attachments[1].srcColorBlendFactor = VK_BLEND_FACTOR_ONE;
        attachments[1].dstColorBlendFactor = VK_BLEND_FACTOR_ONE;
        attachments[1].colorBlendOp = VK_BLEND_OP_MAX;
        attachments[1].srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        attachments[1].dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        attachments[1].alphaBlendOp = VK_BLEND_OP_MAX;
        VkPipelineColorBlendStateCreateInfo blendState{};
        blendState.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        blendState.attachmentCount = 2;
        blendState.pAttachments = attachments;
        const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dynamic{};
        dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
        dynamic.dynamicStateCount = 2;
        dynamic.pDynamicStates = dynamicStates;
        const VkFormat formats[2] = {colourFormat_, reactiveFormat_};
        VkPipelineRenderingCreateInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        rendering.colorAttachmentCount = 2;
        rendering.pColorAttachmentFormats = formats;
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
        info.layout = pipelineLayout_;
        if (vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline_) != VK_SUCCESS) {
            pipeline_ = VK_NULL_HANDLE;
        }
    }
    for (VkShaderModule made : {vertex, fragment}) {
        if (made != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, made, nullptr);
        }
    }
    if (pipeline_ == VK_NULL_HANDLE) {
        error = "heat haze pipeline could not be created";
        shutdown();
        return false;
    }
    logInfo("Remaster heat haze: screen-space refraction before the upscaler (scene light file \"heat_haze\")");
    return true;
}

void VulkanHeatHaze::destroyTargets()
{
    if (copyView_ != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, copyView_, nullptr);
        copyView_ = VK_NULL_HANDLE;
    }
    if (copy_ != VK_NULL_HANDLE) {
        vkDestroyImage(device_, copy_, nullptr);
        copy_ = VK_NULL_HANDLE;
    }
    if (copyMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, copyMemory_, nullptr);
        copyMemory_ = VK_NULL_HANDLE;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    slotState_.clear();
}

bool VulkanHeatHaze::resize(VkExtent2D extent, std::string& error)
{
    if (!ready() || extent.width == 0 || extent.height == 0) {
        return true;
    }
    destroyTargets();
    extent_ = extent;
    VkImageCreateInfo imageInfo{};
    imageInfo.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    imageInfo.imageType = VK_IMAGE_TYPE_2D;
    imageInfo.extent = {extent.width, extent.height, 1};
    imageInfo.mipLevels = 1;
    imageInfo.arrayLayers = 1;
    imageInfo.format = colourFormat_;
    imageInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
    imageInfo.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    imageInfo.usage = VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    imageInfo.samples = VK_SAMPLE_COUNT_1_BIT;
    imageInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &imageInfo, nullptr, &copy_) != VK_SUCCESS) {
        copy_ = VK_NULL_HANDLE;
        error = "vkCreateImage(heat haze copy) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, copy_, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = memoryType(physicalDevice_, requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (allocate.memoryTypeIndex == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &copyMemory_) != VK_SUCCESS) {
        copyMemory_ = VK_NULL_HANDLE;
        error = "vkAllocateMemory(heat haze copy) failed";
        return false;
    }
    vkBindImageMemory(device_, copy_, copyMemory_, 0);
    VkImageViewCreateInfo viewInfo{};
    viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    viewInfo.image = copy_;
    viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
    viewInfo.format = colourFormat_;
    viewInfo.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &viewInfo, nullptr, &copyView_) != VK_SUCCESS) {
        copyView_ = VK_NULL_HANDLE;
        error = "vkCreateImageView(heat haze copy) failed";
        return false;
    }
    const VkDescriptorPoolSize sizes[2] = {{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 2u * slots_},
                                           {VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, slots_}};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = slots_;
    poolInfo.poolSizeCount = 2;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        pool_ = VK_NULL_HANDLE;
        error = "vkCreateDescriptorPool(heat haze) failed";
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
            error = "vkAllocateDescriptorSets(heat haze) failed";
            return false;
        }
        const VkDescriptorImageInfo copyImage{linear_, copyView_, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        const VkDescriptorBufferInfo buffer{uniforms_, uniformStride_ * slot, sizeof(HazeFrame)};
        VkWriteDescriptorSet writes[2]{};
        writes[0].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writes[0].dstSet = slotState_[slot].set;
        writes[0].dstBinding = 0;
        writes[0].descriptorCount = 1;
        writes[0].descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        writes[0].pImageInfo = &copyImage;
        writes[1] = writes[0];
        writes[1].dstBinding = 2;
        writes[1].descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
        writes[1].pImageInfo = nullptr;
        writes[1].pBufferInfo = &buffer;
        vkUpdateDescriptorSets(device_, 2, writes, 0, nullptr);
    }
    return true;
}

void VulkanHeatHaze::record(VkCommandBuffer cmd, std::uint32_t slot, const Frame& frame)
{
    if (!ready() || slot >= slotState_.size() || frame.scene == nullptr || frame.motion == nullptr
        || copy_ == VK_NULL_HANDLE || frame.depthView == VK_NULL_HANDLE || frame.reactiveView == VK_NULL_HANDLE
        || frame.extent.width != extent_.width || frame.extent.height != extent_.height) {
        return;
    }
    const kotor::HeatHazeSettings* settings = kotor::sceneHeatHaze(*frame.scene);
    if (settings == nullptr) {
        return;
    }
    SlotState& state = slotState_[slot];
    if (state.depthView != frame.depthView) {
        const VkDescriptorImageInfo depth{nearest_, frame.depthView, frame.depthLayout};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = state.set;
        write.dstBinding = 1;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &depth;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        state.depthView = frame.depthView;
    }

    // The block.
    HazeFrame block{};
    inverse(frame.motion->viewProjection, block.invViewProj);
    const kotor::Scene& scene = *frame.scene;
    const kotor::Vec3 eye = frame.camera.eye;
    block.eye[0] = eye.x;
    block.eye[1] = eye.y;
    block.eye[2] = eye.z;
    block.eye[3] = std::fmod(scene.clock, 3600.0f);
    block.shape[0] = settings->strength;
    block.shape[1] = settings->height;
    block.shape[2] = settings->speed;
    block.shape[3] = settings->distance;
    float base = scene.entry.z;
    if (settings->baseHeight) {
        base = *settings->baseHeight;
    } else if (scene.sceneLight != nullptr && scene.sceneLight->volumetrics.baseHeight) {
        base = *scene.sceneLight->volumetrics.baseHeight;
    }
    block.params[0] = base;
    block.params[1] = settings->nearDistance;
    const kotor::ParticleVfxFrame vfx = kotor::gatherParticleVfx(scene, eye);
    const std::size_t sources = std::min<std::size_t>(vfx.heat.size(), kMaxSources);
    for (std::size_t i = 0; i < sources; ++i) {
        const kotor::HeatSource& source = vfx.heat[i];
        block.source[i][0] = source.position.x;
        block.source[i][1] = source.position.y;
        block.source[i][2] = source.position.z;
        block.source[i][3] = source.radius;
        block.sourceShape[i][0] = source.height;
        block.sourceShape[i][1] = source.strength;
    }
    block.params[3] = static_cast<float>(sources);
    block.mirage[0] = settings->mirage;
    block.mirage[1] = std::tan(settings->mirageAngle * 3.14159265f / 180.0f);
    block.mirage[2] = settings->mirageStart;
    block.mirage[3] = settings->farDistance;
    block.extent[0] = static_cast<float>(extent_.width);
    block.extent[1] = static_cast<float>(extent_.height);
    block.extent[2] = 1.0f / static_cast<float>(extent_.width);
    block.extent[3] = 1.0f / static_cast<float>(extent_.height);
    std::memcpy(static_cast<char*>(uniformMapped_) + uniformStride_ * slot, &block, sizeof(block));
    if (!logged_) {
        logged_ = true;
        logInfo(concat("Remaster heat haze for ", scene.module, ": strength ", settings->strength, " px, layer ",
                       settings->height, " m from z ", base, ", full over ", settings->distance, " m, speed ",
                       settings->speed, ", near ", settings->nearDistance, " m, heat sources ", sources));
    }

    // 1. Copy the scene.
    constexpr VkPipelineStageFlags kColourOut = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    constexpr VkPipelineStageFlags kTransfer = VK_PIPELINE_STAGE_TRANSFER_BIT;
    constexpr VkPipelineStageFlags kFragment = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
    imageBarrier(cmd, frame.colour, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                 kColourOut, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, kTransfer, VK_ACCESS_TRANSFER_READ_BIT);
    imageBarrier(cmd, copy_, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, kFragment, 0, kTransfer,
                 VK_ACCESS_TRANSFER_WRITE_BIT);
    VkImageCopy region{};
    region.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.dstSubresource = region.srcSubresource;
    region.extent = {extent_.width, extent_.height, 1};
    vkCmdCopyImage(cmd, frame.colour, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, copy_, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1,
                   &region);
    imageBarrier(cmd, copy_, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, kTransfer,
                 VK_ACCESS_TRANSFER_WRITE_BIT, kFragment, VK_ACCESS_SHADER_READ_BIT);
    imageBarrier(cmd, frame.colour, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                 kTransfer, VK_ACCESS_TRANSFER_READ_BIT, kColourOut,
                 VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT);

    // 2. Draw it back through the distortion, with the reactive mask.
    VkRenderingAttachmentInfo attachments[2]{};
    attachments[0].sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    attachments[0].imageView = frame.colourView;
    attachments[0].imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    attachments[0].loadOp = VK_ATTACHMENT_LOAD_OP_DONT_CARE;
    attachments[0].storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    attachments[1] = attachments[0];
    attachments[1].imageView = frame.reactiveView;
    attachments[1].loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
    VkRenderingInfo info{};
    info.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    info.renderArea.extent = extent_;
    info.layerCount = 1;
    info.colorAttachmentCount = 2;
    info.pColorAttachments = attachments;
    vkCmdBeginRendering(cmd, &info);
    const VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent_.width), static_cast<float>(extent_.height), 0.0f, 1.0f};
    const VkRect2D scissor{{0, 0}, extent_};
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipelineLayout_, 0, 1, &state.set, 0, nullptr);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
    VkMemoryBarrier done{};
    done.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    done.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
    done.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
        | VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(cmd, kColourOut, kColourOut | kFragment | kTransfer, 0, 1, &done, 0, nullptr, 0, nullptr);
}

void VulkanHeatHaze::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    destroyTargets();
    if (pipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, pipeline_, nullptr);
        pipeline_ = VK_NULL_HANDLE;
    }
    if (pipelineLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, pipelineLayout_, nullptr);
        pipelineLayout_ = VK_NULL_HANDLE;
    }
    if (setLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
        setLayout_ = VK_NULL_HANDLE;
    }
    if (uniformMapped_ != nullptr) {
        vkUnmapMemory(device_, uniformMemory_);
        uniformMapped_ = nullptr;
    }
    if (uniforms_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, uniforms_, nullptr);
        uniforms_ = VK_NULL_HANDLE;
    }
    if (uniformMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, uniformMemory_, nullptr);
        uniformMemory_ = VK_NULL_HANDLE;
    }
    for (VkSampler* sampler : {&linear_, &nearest_}) {
        if (*sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, *sampler, nullptr);
            *sampler = VK_NULL_HANDLE;
        }
    }
    extent_ = {};
    logged_ = false;
    device_ = VK_NULL_HANDLE;
}

} // namespace ke
