// Remaster water: our own water surface (see VulkanWater.h).

#include "render/VulkanWater.h"
#include "render/ShaderInterface.h"
#include "render/VulkanPostFxShaders.h"
#include "render/VulkanScene.h"
#include "render/VulkanWaterShaders.h"

#include "core/Log.h"
#include "kotor/Relight.h"
#include "kotor/SceneLight.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstring>

namespace ke {

namespace {

constexpr std::size_t kWaves = 8;
constexpr std::size_t kBodies = kotor::kMaxWaterBodies;

// Mirrors water.frag WaterFrame (std140: every member a vec4 or a mat4).
struct WaterFrame {
    float invViewProj[16];
    float viewProj[16];
    float unjittered[16];
    float previous[16];
    float eye[4];
    float sunDirection[4];
    float sunRadiance[4];
    float skyZenith[4];
    float skyHorizon[4];
    float shallow[4];
    float deep[4];
    float absorption[4];
    float foam[4];
    float detail[4];
    float misc[4];
    float fogColour[4];
    float extent[4];
    float params[4];
    float optics[4];
    float waveA[kWaves][4];
    float waveB[kWaves][4];
    float bodyRect[kBodies][4];
    float bodyInfo[kBodies][4];
    float bodyWave[kBodies][4];
};
static_assert(sizeof(WaterFrame) == shader_interface::kWaterFragSet0Binding0BlockBytes);

// Offset of fogColour.w (1 = the traced reflection holds this frame's rays), patched by drawScene.
constexpr std::size_t kTracedFlagOffset = offsetof(WaterFrame, fogColour) + 3u * sizeof(float);

// Each wave a fraction of the longest, turned from the wind; fixed phases.
constexpr float kWaveLength[kWaves] = {1.0f, 0.73f, 0.53f, 0.39f, 0.28f, 0.205f, 0.15f, 0.11f};
constexpr float kWaveTurn[kWaves] = {0.0f, 0.42f, -0.35f, 0.85f, -0.75f, 0.2f, -0.55f, 1.1f};
constexpr float kWavePhase[kWaves] = {0.0f, 1.7f, 4.1f, 2.6f, 5.3f, 0.9f, 3.4f, 6.0f};

struct Mat4 {
    float m[16]{};
};

Mat4 inverse(const float* m)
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
    Mat4 out;
    if (std::fabs(det) < 1e-30f) {
        return out;
    }
    for (int i = 0; i < 16; ++i) {
        out.m[i] = inv[i] / det;
    }
    return out;
}

float toLinear(float c)
{
    return std::pow(std::max(c, 0.0f), 2.2f);
}
kotor::Vec3 toLinear(kotor::Vec3 c)
{
    return {toLinear(c.x), toLinear(c.y), toLinear(c.z)};
}

void set4(float* out, kotor::Vec3 v, float w)
{
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    out[3] = w;
}

void imageBarrier(VkCommandBuffer cmd, VkImage image, VkImageAspectFlags aspect, std::uint32_t layers, VkImageLayout from,
                  VkImageLayout to, VkPipelineStageFlags srcStage, VkAccessFlags srcAccess, VkPipelineStageFlags dstStage,
                  VkAccessFlags dstAccess)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = from;
    barrier.newLayout = to;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = {aspect, 0, 1, 0, layers};
    barrier.srcAccessMask = srcAccess;
    barrier.dstAccessMask = dstAccess;
    vkCmdPipelineBarrier(cmd, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
}

bool hasStencil(VkFormat format)
{
    return format == VK_FORMAT_D32_SFLOAT_S8_UINT || format == VK_FORMAT_D24_UNORM_S8_UINT
        || format == VK_FORMAT_D16_UNORM_S8_UINT;
}

constexpr VkPipelineStageFlags kFragment = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
constexpr VkPipelineStageFlags kColourOut = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
constexpr VkPipelineStageFlags kDepthTests = VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT;

} // namespace

std::uint32_t VulkanWater::findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
{
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
        if ((typeBits & (1u << i)) != 0u && (memory.memoryTypes[i].propertyFlags & properties) == properties) {
            return i;
        }
    }
    return UINT32_MAX;
}

bool VulkanWater::createImage(Image& image, VkFormat format, VkExtent2D extent, std::uint32_t layers,
                              VkImageUsageFlags usage, std::string& error)
{
    VkImageCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    info.imageType = VK_IMAGE_TYPE_2D;
    info.format = format;
    info.extent = {extent.width, extent.height, 1};
    info.mipLevels = 1;
    info.arrayLayers = layers;
    info.samples = VK_SAMPLE_COUNT_1_BIT;
    info.tiling = VK_IMAGE_TILING_OPTIMAL;
    info.usage = usage;
    info.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    if (vkCreateImage(device_, &info, nullptr, &image.image) != VK_SUCCESS) {
        error = "vkCreateImage(water) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, image.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (allocate.memoryTypeIndex == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &image.memory) != VK_SUCCESS
        || vkBindImageMemory(device_, image.image, image.memory, 0) != VK_SUCCESS) {
        error = "water image memory failed";
        return false;
    }
    VkImageViewCreateInfo view{};
    view.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    view.image = image.image;
    view.viewType = layers > 1 ? VK_IMAGE_VIEW_TYPE_2D_ARRAY : VK_IMAGE_VIEW_TYPE_2D;
    view.format = format;
    view.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, layers};
    if (vkCreateImageView(device_, &view, nullptr, &image.view) != VK_SUCCESS) {
        error = "vkCreateImageView(water) failed";
        return false;
    }
    return true;
}

void VulkanWater::destroyImage(Image& image)
{
    if (image.view != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, image.view, nullptr);
    }
    if (image.image != VK_NULL_HANDLE) {
        vkDestroyImage(device_, image.image, nullptr);
    }
    if (image.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, image.memory, nullptr);
    }
    image = {};
}

VkPipeline VulkanWater::createPipeline(const std::uint32_t* fragment, std::size_t bytes, const VkFormat* colours,
                                       std::uint32_t colourCount, VkFormat depth, VkFormat stencil, std::string& error)
{
    const auto module = [&](const std::uint32_t* code, std::size_t size) {
        VkShaderModuleCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
        info.codeSize = size;
        info.pCode = code;
        VkShaderModule out = VK_NULL_HANDLE;
        return vkCreateShaderModule(device_, &info, nullptr, &out) == VK_SUCCESS ? out : VK_NULL_HANDLE;
    };
    const VkShaderModule vertex = module(kPostFullscreenVertSpv, sizeof(kPostFullscreenVertSpv));
    const VkShaderModule frag = module(fragment, bytes);
    VkPipeline pipeline = VK_NULL_HANDLE;
    if (vertex != VK_NULL_HANDLE && frag != VK_NULL_HANDLE) {
        VkPipelineShaderStageCreateInfo stages[2]{};
        stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
        stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
        stages[0].module = vertex;
        stages[0].pName = "main";
        stages[1] = stages[0];
        stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
        stages[1].module = frag;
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
        raster.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
        raster.lineWidth = 1.0f;
        VkPipelineMultisampleStateCreateInfo multisample{};
        multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
        multisample.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
        VkPipelineDepthStencilStateCreateInfo depthState{};
        depthState.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
        depthState.depthTestEnable = depth != VK_FORMAT_UNDEFINED ? VK_TRUE : VK_FALSE;
        depthState.depthWriteEnable = depthState.depthTestEnable;
        depthState.depthCompareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
        std::array<VkPipelineColorBlendAttachmentState, 4> attachments{};
        for (auto& attachment : attachments) {
            attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT
                | VK_COLOR_COMPONENT_A_BIT;
        }
        VkPipelineColorBlendStateCreateInfo blend{};
        blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
        blend.attachmentCount = colourCount;
        blend.pAttachments = attachments.data();
        const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
        VkPipelineDynamicStateCreateInfo dynamic{};
        dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
        dynamic.dynamicStateCount = 2;
        dynamic.pDynamicStates = dynamicStates;
        VkPipelineRenderingCreateInfo rendering{};
        rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        rendering.colorAttachmentCount = colourCount;
        rendering.pColorAttachmentFormats = colours;
        rendering.depthAttachmentFormat = depth;
        rendering.stencilAttachmentFormat = stencil;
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
        info.pDepthStencilState = &depthState;
        info.pColorBlendState = &blend;
        info.pDynamicState = &dynamic;
        info.layout = layout_;
        if (vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &pipeline) != VK_SUCCESS) {
            pipeline = VK_NULL_HANDLE;
        }
    }
    if (vertex != VK_NULL_HANDLE) {
        vkDestroyShaderModule(device_, vertex, nullptr);
    }
    if (frag != VK_NULL_HANDLE) {
        vkDestroyShaderModule(device_, frag, nullptr);
    }
    if (pipeline == VK_NULL_HANDLE) {
        error = "water pipeline failed";
    }
    return pipeline;
}

bool VulkanWater::initialize(VkDevice device, VkPhysicalDevice physicalDevice, const Formats& formats,
                             std::uint32_t frameSlots, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    formats_ = formats;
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
        error = "vkCreateSampler(water) failed";
        return false;
    }
    samplerInfo.magFilter = VK_FILTER_NEAREST;
    samplerInfo.minFilter = VK_FILTER_NEAREST;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &nearest_) != VK_SUCCESS) {
        error = "vkCreateSampler(water nearest) failed";
        return false;
    }

    // Set 0: 0 the frame block, 1 the scene copy, 2 the scene depth, 3 the masks, 4 the sky table, 5 the traced
    // reflection.
    VkDescriptorSetLayoutBinding bindings[6]{};
    for (std::uint32_t i = 0; i < 6; ++i) {
        bindings[i].binding = i;
        bindings[i].descriptorCount = 1;
        bindings[i].descriptorType = i == 0 ? VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER : VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        bindings[i].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    }
    VkDescriptorSetLayoutCreateInfo setInfo{};
    setInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    setInfo.bindingCount = 6;
    setInfo.pBindings = bindings;
    if (vkCreateDescriptorSetLayout(device_, &setInfo, nullptr, &setLayout_) != VK_SUCCESS) {
        error = "water set layout failed";
        return false;
    }
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 1;
    layoutInfo.pSetLayouts = &setLayout_;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &layout_) != VK_SUCCESS) {
        error = "water pipeline layout failed";
        return false;
    }
    const VkDescriptorPoolSize sizes[2] = {{VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, slots_},
                                           {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, slots_ * 5u}};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = slots_;
    poolInfo.poolSizeCount = 2;
    poolInfo.pPoolSizes = sizes;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pool_) != VK_SUCCESS) {
        error = "water descriptor pool failed";
        return false;
    }
    sets_.assign(slots_, VK_NULL_HANDLE);
    frameBuffers_.assign(slots_, VK_NULL_HANDLE);
    frameMemory_.assign(slots_, VK_NULL_HANDLE);
    frameMapped_.assign(slots_, nullptr);
    for (std::uint32_t slot = 0; slot < slots_; ++slot) {
        VkDescriptorSetAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        allocate.descriptorPool = pool_;
        allocate.descriptorSetCount = 1;
        allocate.pSetLayouts = &setLayout_;
        if (vkAllocateDescriptorSets(device_, &allocate, &sets_[slot]) != VK_SUCCESS) {
            error = "water descriptor set failed";
            return false;
        }
        VkBufferCreateInfo bufferInfo{};
        bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bufferInfo.size = sizeof(WaterFrame);
        bufferInfo.usage = VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT;
        if (vkCreateBuffer(device_, &bufferInfo, nullptr, &frameBuffers_[slot]) != VK_SUCCESS) {
            error = "water frame buffer failed";
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device_, frameBuffers_[slot], &requirements);
        VkMemoryAllocateInfo memory{};
        memory.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        memory.allocationSize = requirements.size;
        memory.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                                                                                 | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        if (memory.memoryTypeIndex == UINT32_MAX || vkAllocateMemory(device_, &memory, nullptr, &frameMemory_[slot]) != VK_SUCCESS
            || vkBindBufferMemory(device_, frameBuffers_[slot], frameMemory_[slot], 0) != VK_SUCCESS
            || vkMapMemory(device_, frameMemory_[slot], 0, VK_WHOLE_SIZE, 0, &frameMapped_[slot]) != VK_SUCCESS) {
            error = "water frame memory failed";
            return false;
        }
        std::memset(frameMapped_[slot], 0, sizeof(WaterFrame));
    }

    // The masks (one layer per body) and their staging copy, and the 1x1 stand-in.
    const VkDeviceSize maskBytes = static_cast<VkDeviceSize>(kotor::kWaterMaskSize) * kotor::kWaterMaskSize * kBodies;
    if (!createImage(masks_, VK_FORMAT_R8_UNORM, {kotor::kWaterMaskSize, kotor::kWaterMaskSize}, kBodies,
                     VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, error)
        || !createImage(dummy_, VK_FORMAT_R16G16B16A16_SFLOAT, {1, 1}, 1,
                        VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT, error)) {
        return false;
    }
    VkBufferCreateInfo stagingInfo{};
    stagingInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    stagingInfo.size = maskBytes;
    stagingInfo.usage = VK_BUFFER_USAGE_TRANSFER_SRC_BIT;
    if (vkCreateBuffer(device_, &stagingInfo, nullptr, &staging_) != VK_SUCCESS) {
        error = "water staging buffer failed";
        return false;
    }
    VkMemoryRequirements stagingNeeds{};
    vkGetBufferMemoryRequirements(device_, staging_, &stagingNeeds);
    VkMemoryAllocateInfo stagingMemory{};
    stagingMemory.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    stagingMemory.allocationSize = stagingNeeds.size;
    stagingMemory.memoryTypeIndex = findMemoryType(stagingNeeds.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                                                                                    | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (stagingMemory.memoryTypeIndex == UINT32_MAX || vkAllocateMemory(device_, &stagingMemory, nullptr, &stagingMemory_) != VK_SUCCESS
        || vkBindBufferMemory(device_, staging_, stagingMemory_, 0) != VK_SUCCESS
        || vkMapMemory(device_, stagingMemory_, 0, VK_WHOLE_SIZE, 0, &stagingMapped_) != VK_SUCCESS) {
        error = "water staging memory failed";
        return false;
    }
    std::memset(stagingMapped_, 0, static_cast<std::size_t>(maskBytes));

    // Pipelines: the shaded pass, the two depth-only passes, the G-buffer and the mirror layer.
    const VkFormat sceneTargets[3] = {formats_.colour, formats_.motion, formats_.reactive};
    shadePipeline_ = createPipeline(kWaterFragSpv, sizeof(kWaterFragSpv), sceneTargets, 3, VK_FORMAT_UNDEFINED,
                                    VK_FORMAT_UNDEFINED, error);
    sceneDepthPipeline_ = createPipeline(kWaterDepthFragSpv, sizeof(kWaterDepthFragSpv), nullptr, 0, formats_.sceneDepth,
                                         hasStencil(formats_.sceneDepth) ? formats_.sceneDepth : VK_FORMAT_UNDEFINED, error);
    hazeDepthPipeline_ = createPipeline(kWaterDepthFragSpv, sizeof(kWaterDepthFragSpv), nullptr, 0, VK_FORMAT_D32_SFLOAT,
                                        VK_FORMAT_UNDEFINED, error);
    if (shadePipeline_ == VK_NULL_HANDLE || sceneDepthPipeline_ == VK_NULL_HANDLE || hazeDepthPipeline_ == VK_NULL_HANDLE) {
        shadePipeline_ = VK_NULL_HANDLE;
        return false;
    }
    if (formats_.gbuffer[0] != VK_FORMAT_UNDEFINED) {
        gbufferPipeline_ = createPipeline(kWaterGbufferFragSpv, sizeof(kWaterGbufferFragSpv), formats_.gbuffer.data(), 4,
                                          VK_FORMAT_D32_SFLOAT, VK_FORMAT_UNDEFINED, error);
        if (gbufferPipeline_ != VK_NULL_HANDLE && formats_.mirror) {
            const VkFormat mirror[2] = {formats_.gbuffer[2], formats_.gbuffer[3]};
            mirrorPipeline_ = createPipeline(kWaterMirrorFragSpv, sizeof(kWaterMirrorFragSpv), mirror, 2,
                                             VK_FORMAT_D32_SFLOAT, VK_FORMAT_UNDEFINED, error);
        }
        error.clear();
    }
    logInfo(concat("Remaster water: ready (G-buffer ", gbufferPipeline_ != VK_NULL_HANDLE ? "on" : "off",
                   ", mirror layer ", mirrorPipeline_ != VK_NULL_HANDLE ? "on" : "off", ")"));
    return true;
}

bool VulkanWater::resize(VkExtent2D extent, std::string& error)
{
    if (device_ == VK_NULL_HANDLE || (extent.width == extent_.width && extent.height == extent_.height && sceneCopy_.view != VK_NULL_HANDLE)) {
        return true;
    }
    destroyImage(sceneCopy_);
    extent_ = extent;
    if (extent.width == 0 || extent.height == 0) {
        return true;
    }
    return createImage(sceneCopy_, formats_.colour, extent, 1, VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
                       error);
}

void VulkanWater::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (VkPipeline* pipeline : {&shadePipeline_, &sceneDepthPipeline_, &hazeDepthPipeline_, &gbufferPipeline_, &mirrorPipeline_}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    if (layout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, layout_, nullptr);
        layout_ = VK_NULL_HANDLE;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    if (setLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, setLayout_, nullptr);
        setLayout_ = VK_NULL_HANDLE;
    }
    for (std::size_t i = 0; i < frameBuffers_.size(); ++i) {
        if (frameBuffers_[i] != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, frameBuffers_[i], nullptr);
        }
        if (frameMemory_[i] != VK_NULL_HANDLE) {
            vkFreeMemory(device_, frameMemory_[i], nullptr);
        }
    }
    frameBuffers_.clear();
    frameMemory_.clear();
    frameMapped_.clear();
    sets_.clear();
    if (staging_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, staging_, nullptr);
        staging_ = VK_NULL_HANDLE;
    }
    if (stagingMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, stagingMemory_, nullptr);
        stagingMemory_ = VK_NULL_HANDLE;
    }
    stagingMapped_ = nullptr;
    destroyImage(sceneCopy_);
    destroyImage(masks_);
    destroyImage(dummy_);
    for (VkSampler* sampler : {&linear_, &nearest_}) {
        if (*sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, *sampler, nullptr);
            *sampler = VK_NULL_HANDLE;
        }
    }
    device_ = VK_NULL_HANDLE;
    active_ = false;
}

void VulkanWater::setLayout(const kotor::Scene* scene, const kotor::WaterLayout* layout,
                            std::uint32_t materialRecord, float materialF0)
{
    scene_ = scene;
    bodies_.clear();
    active_ = false;
    if (scene == nullptr || layout == nullptr || layout->bodies.empty() || stagingMapped_ == nullptr) {
        return;
    }
    bodies_ = layout->bodies;
    materialRecord_ = materialRecord == UINT32_MAX ? 0.0f : static_cast<float>(materialRecord);
    materialF0_ = materialF0;
    const std::size_t layerBytes = static_cast<std::size_t>(kotor::kWaterMaskSize) * kotor::kWaterMaskSize;
    const std::size_t layers = std::min(layout->masks.size() / layerBytes, kBodies);
    std::memset(stagingMapped_, 0, layerBytes * kBodies);
    std::memcpy(stagingMapped_, layout->masks.data(), layers * layerBytes);
    masksDirty_ = true;
    active_ = true;
    for (const kotor::WaterBody& body : bodies_) {
        logInfo(concat("Remaster water body: height ", body.height, body.infinite ? " infinite" : "", " x ", body.minX,
                       "..", body.maxX, " y ", body.minY, "..", body.maxY, " mask ", body.mask, " area ", body.area,
                       " m2 waves ", body.waves));
    }
}

void VulkanWater::writeSet(std::uint32_t slot, VkImageView depthSample, const Inputs& inputs)
{
    const VkDescriptorSet set = sets_[slot];
    VkDescriptorBufferInfo frame{frameBuffers_[slot], 0, sizeof(WaterFrame)};
    VkDescriptorImageInfo copy{linear_, sceneCopy_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
    VkDescriptorImageInfo depth{nearest_, depthSample, VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL};
    VkDescriptorImageInfo masks{linear_, masks_.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
    VkDescriptorImageInfo sky{inputs.skyView != VK_NULL_HANDLE ? inputs.skySampler : linear_,
                              inputs.skyView != VK_NULL_HANDLE ? inputs.skyView : dummy_.view, VK_IMAGE_LAYOUT_GENERAL};
    VkDescriptorImageInfo reflection{nearest_, inputs.reflectionView != VK_NULL_HANDLE ? inputs.reflectionView : dummy_.view,
                                     VK_IMAGE_LAYOUT_GENERAL};
    VkWriteDescriptorSet writes[6]{};
    const VkDescriptorImageInfo* images[6] = {nullptr, &copy, &depth, &masks, &sky, &reflection};
    std::uint32_t count = 0;
    for (std::uint32_t i = 0; i < 6; ++i) {
        if ((i == 1 && sceneCopy_.view == VK_NULL_HANDLE) || (i == 2 && depthSample == VK_NULL_HANDLE)) {
            continue;
        }
        VkWriteDescriptorSet& write = writes[count++];
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.dstBinding = i;
        write.descriptorCount = 1;
        write.descriptorType = i == 0 ? VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER : VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        if (i == 0) {
            write.pBufferInfo = &frame;
        } else {
            write.pImageInfo = images[i];
        }
    }
    vkUpdateDescriptorSets(device_, count, writes, 0, nullptr);
}

void VulkanWater::beginFrame(VkCommandBuffer cmd, std::uint32_t slot, const kotor::Scene& scene, const SceneCamera& camera,
                             const SceneMotion& motion, VkExtent2D extent, const Inputs& inputs)
{
    if (!ready() || slot >= slots_) {
        return;
    }
    slot_ = slot;
    const kotor::WaterSettings* settings = scene.sceneLight != nullptr && scene.sceneLight->water
        ? &*scene.sceneLight->water
        : nullptr;
    if (settings == nullptr || !settings->enabled || scene_ != &scene || bodies_.empty()) {
        active_ = false;
        return;
    }
    active_ = true;
    if (!dummyReady_) {
        imageBarrier(cmd, dummy_.image, VK_IMAGE_ASPECT_COLOR_BIT, 1, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_LAYOUT_GENERAL,
                     VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, 0, kFragment, VK_ACCESS_SHADER_READ_BIT);
        dummyReady_ = true;
    }
    if (masksDirty_) {
        imageBarrier(cmd, masks_.image, VK_IMAGE_ASPECT_COLOR_BIT, kBodies, VK_IMAGE_LAYOUT_UNDEFINED,
                     VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, kFragment, 0, VK_PIPELINE_STAGE_TRANSFER_BIT,
                     VK_ACCESS_TRANSFER_WRITE_BIT);
        VkBufferImageCopy region{};
        region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, static_cast<std::uint32_t>(kBodies)};
        region.imageExtent = {kotor::kWaterMaskSize, kotor::kWaterMaskSize, 1};
        vkCmdCopyBufferToImage(cmd, staging_, masks_.image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
        imageBarrier(cmd, masks_.image, VK_IMAGE_ASPECT_COLOR_BIT, kBodies, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                     VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
                     kFragment, VK_ACCESS_SHADER_READ_BIT);
        masksDirty_ = false;
    }
    writeSet(slot, inputs.depthSampleView, inputs);

    const kotor::WaterSettings& w = *settings;
    WaterFrame block{};
    const Mat4 inv = inverse(motion.viewProjection);
    std::memcpy(block.invViewProj, inv.m, sizeof(block.invViewProj));
    std::memcpy(block.viewProj, motion.viewProjection, sizeof(block.viewProj));
    std::memcpy(block.unjittered, motion.unjittered, sizeof(block.unjittered));
    std::memcpy(block.previous, motion.previous, sizeof(block.previous));
    const float seconds = static_cast<float>(std::fmod(static_cast<double>(scene.clock) * w.speed, 3600.0));
    set4(block.eye, camera.eye, seconds);

    // Light: the shared key light (the time of day's sun or moon) and the relight sky, else retail's.
    const kotor::Vec3 sunDir = kotor::sunDirection(scene);
    const bool relit = scene.relight != nullptr;
    const float sunScale = relit ? scene.relight->settings.sunIntensity : 1.0f;
    const kotor::Vec3 sun = toLinear(scene.diffuse) * (1.6f * sunScale);
    set4(block.sunDirection, sunDir, sunDir.z > -0.02f ? 1.0f : 0.0f);
    set4(block.sunRadiance, sun, w.roughness);
    kotor::Vec3 zenith = toLinear(scene.ambient) * 1.2f;
    if (relit) {
        const kotor::SkyState& sky = scene.relight->sky;
        zenith = sky.skyRadiance * scene.relight->settings.skyIntensity;
        if (scene.relight->settings.skyColour) {
            const float luma = 0.2126f * zenith.x + 0.7152f * zenith.y + 0.0722f * zenith.z;
            const kotor::Vec3 hue = toLinear(*scene.relight->settings.skyColour);
            const float hueLuma = std::max(0.2126f * hue.x + 0.7152f * hue.y + 0.0722f * hue.z, 1e-3f);
            zenith = hue * (luma / hueLuma);
        }
    }
    const kotor::Vec3 horizon = scene.fogOn ? toLinear(scene.fogColor) : zenith * 1.4f + kotor::Vec3{0.05f, 0.05f, 0.05f};
    set4(block.skyZenith, zenith, inputs.skyView != VK_NULL_HANDLE ? inputs.skyScale : 0.0f);
    set4(block.skyHorizon, horizon, w.reflection);
    set4(block.shallow, toLinear(w.shallowColour), w.scattering);
    set4(block.deep, toLinear(w.deepColour), w.refraction);
    set4(block.absorption, w.absorption, w.subsurface);
    block.optics[0] = w.turbidity;
    block.optics[1] = w.reflectionBlur;
    block.optics[2] = w.wetSand;
    block.optics[3] = w.swash;
    block.foam[0] = w.foam;
    block.foam[1] = w.shoreFoamWidth;
    block.foam[2] = w.crestFoam;
    block.foam[3] = materialF0_;
    constexpr float kRadians = 3.14159265358979323846f / 180.0f;
    const float windAngle = w.windDirection * kRadians;
    const kotor::Vec3 wind{std::sin(windAngle), std::cos(windAngle), 0.0f};
    block.detail[0] = w.detail;
    block.detail[1] = 1.0f / (1.4f * w.detailScale);
    block.detail[2] = wind.x;
    block.detail[3] = wind.y;
    const float fovY = camera.fovYDegrees * kRadians;
    block.misc[0] = 2.0f * std::tan(0.5f * fovY) / static_cast<float>(std::max(extent.height, 1u));
    block.misc[1] = scene.fogOn ? scene.fogNear : 0.0f;
    block.misc[2] = scene.fogOn ? scene.fogFar : 0.0f;
    block.misc[3] = materialRecord_;
    set4(block.fogColour, scene.fogColor, 0.0f);
    block.extent[0] = static_cast<float>(extent.width);
    block.extent[1] = static_cast<float>(extent.height);
    block.extent[2] = 1.0f / static_cast<float>(std::max(extent.width, 1u));
    block.extent[3] = 1.0f / static_cast<float>(std::max(extent.height, 1u));

    // The waves: around the wind, each shorter one turned further and with its share of the height. Deep water
    // dispersion (omega^2 = g k); the steepness is split so the crests stay single-valued.
    float totalHeight = 0.0f;
    float totalLarge = 0.0f;
    for (std::size_t i = 0; i < kWaves; ++i) {
        const float length = std::max(w.wavelength * kWaveLength[i], 0.05f);
        const float k = 2.0f * 3.14159265358979323846f / length;
        const float angle = windAngle + kWaveTurn[i] * std::clamp(1.2f - w.windSpeed * 0.05f, 0.4f, 1.2f);
        const float amplitude = w.waveHeight * std::pow(kWaveLength[i], 1.15f);
        const float omega = std::sqrt(9.81f * k);
        const float steep = std::min(w.choppiness / (k * std::max(amplitude, 1e-4f) * static_cast<float>(kWaves)), 1.0f);
        block.waveA[i][0] = std::sin(angle);
        block.waveA[i][1] = std::cos(angle);
        block.waveA[i][2] = k;
        block.waveA[i][3] = amplitude;
        block.waveB[i][0] = omega;
        block.waveB[i][1] = steep;
        block.waveB[i][2] = kWavePhase[i];
        block.waveB[i][3] = length;
        totalHeight += amplitude;
        if (i < 4) {
            totalLarge += amplitude;
        }
    }
    const std::size_t bodyCount = std::min(bodies_.size(), kBodies);
    for (std::size_t i = 0; i < bodyCount; ++i) {
        const kotor::WaterBody& b = bodies_[i];
        block.bodyRect[i][0] = b.minX;
        block.bodyRect[i][1] = b.minY;
        block.bodyRect[i][2] = b.maxX;
        block.bodyRect[i][3] = b.maxY;
        block.bodyInfo[i][0] = b.height;
        block.bodyInfo[i][1] = b.mask >= 0 ? static_cast<float>(b.mask) : -1.0f;
        block.bodyInfo[i][2] = b.infinite ? 1.0f : 0.0f;
        block.bodyInfo[i][3] = totalLarge * b.waves + 0.01f;
        block.bodyWave[i][0] = b.waves;
        block.bodyWave[i][1] = 0.33f + 0.67f * b.waves; // ripples: a third stays on still water
        block.bodyWave[i][2] = w.shoreJitter;
        block.bodyWave[i][3] = 0.0f;
    }
    block.params[0] = static_cast<float>(bodyCount);
    block.params[1] = totalHeight;
    block.params[2] = 0.0f;
    block.params[3] = 0.35f; // reactive: the waves move on the still plane the motion vectors describe
    std::memcpy(frameMapped_[slot], &block, sizeof(block));

    if (loggedFor_ != settings || loggedModule_ != scene.module) {
        loggedFor_ = settings;
        loggedModule_ = scene.module;
        logInfo(concat("Remaster water for ", scene.module, ": ", bodyCount, " bodies, sun ", sun.x, ",", sun.y, ",", sun.z,
                       " sky ", zenith.x, ",", zenith.y, ",", zenith.z, ", sky table ",
                       inputs.skyView != VK_NULL_HANDLE ? "on" : "off", ", record ", materialRecord_, " f0 ", materialF0_));
    }
}

void VulkanWater::drawLayer(VkCommandBuffer cmd, bool mirror)
{
    const VkPipeline pipeline = mirror ? mirrorPipeline_ : gbufferPipeline_;
    if (!active() || pipeline == VK_NULL_HANDLE) {
        return;
    }
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1, &sets_[slot_], 0, nullptr);
    vkCmdDraw(cmd, 3, 1, 0, 0);
}

void VulkanWater::drawHazeDepth(VkCommandBuffer cmd)
{
    if (!active()) {
        return;
    }
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, hazeDepthPipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1, &sets_[slot_], 0, nullptr);
    vkCmdDraw(cmd, 3, 1, 0, 0);
}

void VulkanWater::drawScene(VkCommandBuffer cmd, const SceneTargets& targets, bool traced)
{
    if (!active() || sceneCopy_.view == VK_NULL_HANDLE || targets.extent.width != extent_.width
        || targets.extent.height != extent_.height) {
        return;
    }
    // Whether the traced reflection holds this frame's rays (the block is read when the frame runs).
    const float tracedFlag = traced ? 1.0f : 0.0f;
    std::memcpy(static_cast<char*>(frameMapped_[slot_]) + kTracedFlagOffset, &tracedFlag, sizeof(tracedFlag));

    const VkImageAspectFlags depthAspect = VK_IMAGE_ASPECT_DEPTH_BIT
        | (hasStencil(formats_.sceneDepth) ? VK_IMAGE_ASPECT_STENCIL_BIT : 0u);
    // The scene so far into the copy the shader reads.
    imageBarrier(cmd, targets.colour, VK_IMAGE_ASPECT_COLOR_BIT, 1, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                 VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, kColourOut, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                 VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT);
    imageBarrier(cmd, sceneCopy_.image, VK_IMAGE_ASPECT_COLOR_BIT, 1, VK_IMAGE_LAYOUT_UNDEFINED,
                 VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, kFragment, 0, VK_PIPELINE_STAGE_TRANSFER_BIT,
                 VK_ACCESS_TRANSFER_WRITE_BIT);
    VkImageCopy region{};
    region.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    region.dstSubresource = region.srcSubresource;
    region.extent = {extent_.width, extent_.height, 1};
    vkCmdCopyImage(cmd, targets.colour, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, sceneCopy_.image,
                   VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    imageBarrier(cmd, sceneCopy_.image, VK_IMAGE_ASPECT_COLOR_BIT, 1, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                 VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
                 kFragment, VK_ACCESS_SHADER_READ_BIT);
    imageBarrier(cmd, targets.colour, VK_IMAGE_ASPECT_COLOR_BIT, 1, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                 VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_ACCESS_TRANSFER_READ_BIT,
                 kColourOut, VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT);
    // The depth, read-only for the shaded pass.
    imageBarrier(cmd, targets.depth, depthAspect, 1, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                 VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL, kDepthTests, VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT,
                 kFragment, VK_ACCESS_SHADER_READ_BIT);

    const VkViewport viewport{0.0f, 0.0f, static_cast<float>(extent_.width), static_cast<float>(extent_.height), 0.0f, 1.0f};
    const VkRect2D scissor{{0, 0}, extent_};
    std::array<VkRenderingAttachmentInfo, 3> colours{};
    const VkImageView views[3] = {targets.colourView, targets.motionView, targets.reactiveView};
    for (std::size_t i = 0; i < 3; ++i) {
        colours[i].sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        colours[i].imageView = views[i];
        colours[i].imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        colours[i].loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
        colours[i].storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    }
    VkRenderingInfo info{};
    info.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    info.renderArea.extent = extent_;
    info.layerCount = 1;
    info.colorAttachmentCount = 3;
    info.pColorAttachments = colours.data();
    vkCmdBeginRendering(cmd, &info);
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, shadePipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1, &sets_[slot_], 0, nullptr);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);

    // Then the water's depth into the scene depth.
    imageBarrier(cmd, targets.depth, depthAspect, 1, VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL,
                 VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL, kFragment, VK_ACCESS_SHADER_READ_BIT, kDepthTests,
                 VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT);
    VkRenderingAttachmentInfo depthAttachment{};
    depthAttachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    depthAttachment.imageView = targets.depthView;
    depthAttachment.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
    depthAttachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    VkRenderingInfo depthInfo{};
    depthInfo.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    depthInfo.renderArea.extent = extent_;
    depthInfo.layerCount = 1;
    depthInfo.pDepthAttachment = &depthAttachment;
    depthInfo.pStencilAttachment = hasStencil(formats_.sceneDepth) ? &depthAttachment : nullptr;
    vkCmdBeginRendering(cmd, &depthInfo);
    vkCmdSetViewport(cmd, 0, 1, &viewport);
    vkCmdSetScissor(cmd, 0, 1, &scissor);
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, sceneDepthPipeline_);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_GRAPHICS, layout_, 0, 1, &sets_[slot_], 0, nullptr);
    vkCmdDraw(cmd, 3, 1, 0, 0);
    vkCmdEndRendering(cmd);
}

} // namespace ke
