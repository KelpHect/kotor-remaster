#include "render/VulkanScene.h"
#include "render/GpuProfiler.h"
#include "render/VulkanShadowShaders.h"
#include "render/ShaderInterface.h"
#include "render/VulkanMemoryBudget.h"
#include "render/VulkanVfxShaders.h"

#include "core/Log.h"
#include "kotor/SceneLight.h"
#include "kotor/Relight.h"
#include "kotor/SceneLight.h"
#include "render/GpuFatal.h"

#include <SDL3/SDL.h>

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <functional>
#include <limits>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <unordered_map>
#include <vector>

namespace ke {

namespace {

struct Mat4 {
    float m[16]{};
};

Mat4 perspective(float fovYDegrees, float aspect, float nearPlane, float farPlane)
{
    const float f = 1.0f / std::tan(fovYDegrees * 3.14159265358979323846f / 360.0f);
    Mat4 out;
    out.m[0] = f / aspect;
    out.m[5] = f;
    // Vulkan clip depth runs 0..1. The GL form (-1..1) would clip at about twice the near plane
    // and give different depth values, so the backends would disagree on near-coplanar faces.
    out.m[10] = farPlane / (nearPlane - farPlane);
    out.m[11] = -1.0f;
    out.m[14] = (farPlane * nearPlane) / (nearPlane - farPlane);
    return out;
}

Mat4 lookAt(kotor::Vec3 eye, kotor::Vec3 forward, kotor::Vec3 up)
{
    const kotor::Vec3 f = kotor::normalize(forward);
    const kotor::Vec3 s = kotor::normalize(kotor::cross(f, up));
    const kotor::Vec3 u = kotor::cross(s, f);
    Mat4 out;
    out.m[0] = s.x; out.m[4] = s.y; out.m[8] = s.z; out.m[12] = -kotor::dot(s, eye);
    out.m[1] = u.x; out.m[5] = u.y; out.m[9] = u.z; out.m[13] = -kotor::dot(u, eye);
    out.m[2] = -f.x; out.m[6] = -f.y; out.m[10] = -f.z; out.m[14] = kotor::dot(f, eye);
    out.m[3] = 0.0f; out.m[7] = 0.0f; out.m[11] = 0.0f; out.m[15] = 1.0f;
    return out;
}

Mat4 multiply(const Mat4& a, const Mat4& b)
{
    Mat4 out;
    for (int column = 0; column < 4; ++column) {
        for (int row = 0; row < 4; ++row) {
            float sum = 0.0f;
            for (int k = 0; k < 4; ++k) {
                sum += a.m[k * 4 + row] * b.m[column * 4 + k];
            }
            out.m[column * 4 + row] = sum;
        }
    }
    return out;
}

std::vector<char> readFile(const std::filesystem::path& path)
{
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

std::filesystem::path shaderDirectory()
{
    const char* base = SDL_GetBasePath();
    return std::filesystem::path(base != nullptr ? base : ".") / "shaders";
}

// Scene textures only ever bound as a lightmap (never as a base, environment or bump map): they keep the
// Classic sampler in the remaster (low-resolution, smooth light; anisotropy there costs taps and shows nothing).
std::vector<bool> lightmapOnlyTextures(const kotor::Scene& scene)
{
    std::vector<std::uint8_t> roles(scene.textures.size(), 0u); // bit 0: lightmap, bit 1: anything else
    const auto mark = [&roles](const std::vector<kotor::TextureBatch>& batches) {
        const auto set = [&roles](std::uint32_t index, std::uint8_t role) {
            if (index < roles.size()) {
                roles[index] = static_cast<std::uint8_t>(roles[index] | role);
            }
        };
        for (const kotor::TextureBatch& batch : batches) {
            set(batch.lightmap, 1u);
            set(batch.texture, 2u);
            set(batch.envmap, 2u);
            set(batch.bumpmap, 2u);
        }
    };
    mark(scene.batches);
    for (const kotor::EntityMesh& entityMesh : scene.entityMeshes) {
        mark(entityMesh.batches);
    }
    std::vector<bool> out(roles.size());
    for (std::size_t i = 0; i < roles.size(); ++i) {
        out[i] = roles[i] == 1u;
    }
    return out;
}

} // namespace

std::uint32_t VulkanScene::findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
{
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
    for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
        if ((typeBits & (1u << i)) != 0
            && (memory.memoryTypes[i].propertyFlags & properties) == properties) {
            return i;
        }
    }
    throw std::runtime_error("no Vulkan memory type for scene resource");
}

bool VulkanScene::createBuffer(VkDeviceSize size, VkBufferUsageFlags usage, VkMemoryPropertyFlags properties,
                               VkBuffer& buffer, VkDeviceMemory& memory, std::string& error)
{
    VkBufferCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    info.size = size;
    info.usage = usage;
    info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_, &info, nullptr, &buffer) != VK_SUCCESS) {
        error = "vkCreateBuffer failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetBufferMemoryRequirements(device_, buffer, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    // Remaster ray tracing reads mesh buffers by device address (uploadMesh adds the usage only then).
    VkMemoryAllocateFlagsInfo addressFlags{};
    addressFlags.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO;
    addressFlags.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT;
    if ((usage & VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT) != 0) {
        allocate.pNext = &addressFlags;
    }
    try {
        allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, properties);
    } catch (const std::exception& exception) {
        error = exception.what();
        return false;
    }
    if (vkAllocateMemory(device_, &allocate, nullptr, &memory) != VK_SUCCESS) {
        error = "vkAllocateMemory failed for scene buffer";
        return false;
    }
    vkBindBufferMemory(device_, buffer, memory, 0);
    return true;
}

bool VulkanScene::initialize(VkDevice device, VkPhysicalDevice physicalDevice, VkCommandPool commandPool,
                             VkQueue queue, VkFormat colorFormat, std::string& error)
{
    device_ = device;
    physicalDevice_ = physicalDevice;
    commandPool_ = commandPool;
    queue_ = queue;
    colorFormat_ = colorFormat;
    // The stencil shadows need 8 stencil bits beside the depth (retail asks GL for them,
    // AurGetAvailableStencilBits 0045fd00). D32 keeps the depth the scene had before.
    for (const VkFormat candidate : {VK_FORMAT_D32_SFLOAT_S8_UINT, VK_FORMAT_D24_UNORM_S8_UINT}) {
        VkFormatProperties support{};
        vkGetPhysicalDeviceFormatProperties(physicalDevice_, candidate, &support);
        if ((support.optimalTilingFeatures & VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT) != 0) {
            depthFormat_ = candidate;
            break;
        }
    }

    // The push block against every scene shader's reflection (ShaderInterface.h, scripts/shaders.py).
    static_assert(sizeof(PushConstants) == shader_interface::kSceneVertPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kSceneFragPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kSceneRmVertPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kSceneRmFragPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kRtSceneRtFragRmTracedPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kRtSceneRtFragRmShadowMapPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kRtGbufferFragPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kRtGbufferFragRmTracedPushConstantBytes
                  && sizeof(PushConstants) == shader_interface::kRtGbufferFragRmMirrorPushConstantBytes);
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    if (properties.limits.maxPushConstantsSize < sizeof(PushConstants)) {
        error = concat("device maxPushConstantsSize ", properties.limits.maxPushConstantsSize,
                       " is below the scene block ", sizeof(PushConstants));
        return false;
    }

    VkDescriptorSetLayoutBinding binding{};
    binding.binding = 0;
    binding.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    binding.descriptorCount = 1;
    binding.stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = 1;
    layoutInfo.pBindings = &binding;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &descriptorSetLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout failed";
        return false;
    }

    VkPushConstantRange push{};
    push.stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    push.offset = 0;
    push.size = sizeof(PushConstants);
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    const VkDescriptorSetLayout setLayouts[4] = {descriptorSetLayout_, descriptorSetLayout_, descriptorSetLayout_,
                                                 descriptorSetLayout_};
    pipelineLayoutInfo.setLayoutCount = 4;
    pipelineLayoutInfo.pSetLayouts = setLayouts;
    pipelineLayoutInfo.pushConstantRangeCount = 1;
    pipelineLayoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &pipelineLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout failed";
        return false;
    }

    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_LINEAR;
    samplerInfo.minFilter = VK_FILTER_LINEAR;
    samplerInfo.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.anisotropyEnable = VK_FALSE;
    samplerInfo.borderColor = VK_BORDER_COLOR_INT_OPAQUE_BLACK;
    samplerInfo.unnormalizedCoordinates = VK_FALSE;
    samplerInfo.compareEnable = VK_FALSE;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_LINEAR;
    samplerInfo.maxLod = VK_LOD_CLAMP_NONE;
    if (vkCreateSampler(device_, &samplerInfo, nullptr, &sampler_) != VK_SUCCESS) {
        error = "vkCreateSampler failed";
        return false;
    }
    // Retail repeats a texture unless its TXI clamps an axis (retail 00424980, 00424dd0).
    for (int flags = 0; flags < 3; ++flags) {
        samplerInfo.addressModeU = (flags & 1) != 0 ? VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE
                                                     : VK_SAMPLER_ADDRESS_MODE_REPEAT;
        samplerInfo.addressModeV = (flags & 2) != 0 ? VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE
                                                     : VK_SAMPLER_ADDRESS_MODE_REPEAT;
        if (vkCreateSampler(device_, &samplerInfo, nullptr, &wrapSamplers_[flags]) != VK_SUCCESS) {
            error = "vkCreateSampler (wrap) failed";
            return false;
        }
    }
    if (!createPipeline(VK_SAMPLE_COUNT_1_BIT, pipeline_, alphaPipeline_, additivePipeline_, error)) {
        return false;
    }
    std::string shadowError;
    if (!createShadowPipelines(VK_SAMPLE_COUNT_1_BIT, shadowVolumePipeline_, shadowFanPipeline_, shadowError)) {
        logWarn(concat("Stencil shadows unavailable on Vulkan: ", shadowError));
    }
    if (!previewMode_) {
        applyQuality(properties);
    }
    return true;
}

// Remaster S16-03, Vulkan only. Classic (msaa 1, anisotropy 1) creates nothing here, so its samplers,
// pipelines and passes stay the ones above. Each request falls back to the largest the device has.
void VulkanScene::applyQuality(const VkPhysicalDeviceProperties& properties)
{
    VkPhysicalDeviceFeatures features{};
    vkGetPhysicalDeviceFeatures(physicalDevice_, &features);
    anisotropy_ = 1.0f;
    const bool supported = features.samplerAnisotropy == VK_TRUE && !quality_.anisotropyFallback;
    maxAnisotropy_ = supported ? std::max(properties.limits.maxSamplerAnisotropy, 1.0f) : 1.0f;
    if (quality_.anisotropy > 1) {
        setWorldSampling(quality_.anisotropy, 0.0f);
        logInfo(concat("Remaster anisotropy: requested ", quality_.anisotropy, "x, using ", anisotropy_, "x",
                       supported ? "" : " (fallback: samplerAnisotropy unavailable)"));
    }
    msaaSamples_ = VK_SAMPLE_COUNT_1_BIT;
    if (quality_.msaa > 1) {
        const VkSampleCountFlags counts = quality_.msaaFallback ? VK_SAMPLE_COUNT_1_BIT
            : properties.limits.framebufferColorSampleCounts & properties.limits.framebufferDepthSampleCounts
                & properties.limits.framebufferStencilSampleCounts;
        for (int count = std::min(quality_.msaa, 64); count > 1; count /= 2) {
            if ((counts & static_cast<VkSampleCountFlags>(count)) != 0) {
                msaaSamples_ = static_cast<VkSampleCountFlagBits>(count);
                break;
            }
        }
        if (msaaSamples_ != VK_SAMPLE_COUNT_1_BIT) {
            std::string pipelineError;
            if (!createPipeline(msaaSamples_, msaa_.opaque, msaa_.alpha, msaa_.additive, pipelineError)) {
                logWarn(concat("Remaster MSAA pipelines failed, staying single-sample: ", pipelineError));
                destroyMsaaPipelines();
                msaaSamples_ = VK_SAMPLE_COUNT_1_BIT;
            } else if (shadowLayout_ != VK_NULL_HANDLE
                       && !createShadowPipelines(msaaSamples_, msaa_.shadowVolume, msaa_.shadowFan, pipelineError)) {
                logWarn(concat("Remaster MSAA stencil shadows unavailable: ", pipelineError));
            }
        }
        logInfo(concat("Remaster MSAA: requested ", quality_.msaa, "x, using ", static_cast<int>(msaaSamples_), "x"));
    }
}

void VulkanScene::destroyMsaaPipelines()
{
    for (VkPipeline* pipeline : {&msaa_.opaque, &msaa_.alpha, &msaa_.additive, &msaa_.shadowVolume, &msaa_.shadowFan}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
}

bool VulkanScene::createShadowPipelines(VkSampleCountFlagBits samples, VkPipeline& volumePipeline,
                                        VkPipeline& fanPipeline, std::string& error)
{
    VkPushConstantRange range{};
    range.stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    range.size = sizeof(ShadowPush);
    static_assert(sizeof(ShadowPush) == shader_interface::kShadowVertPushConstantBytes
                  && sizeof(ShadowPush) >= shader_interface::kShadowFragPushConstantBytes);
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &range;
    if (shadowLayout_ == VK_NULL_HANDLE
        && vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &shadowLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(shadow) failed";
        return false;
    }
    return createShadowVariants(&colorFormat_, 1, samples, volumePipeline, fanPipeline, error);
}

bool VulkanScene::createShadowVariants(const VkFormat* formats, std::uint32_t formatCount,
                                       VkSampleCountFlagBits samples, VkPipeline& volume, VkPipeline& fan,
                                       std::string& error)
{
    VkShaderModuleCreateInfo moduleInfo{};
    moduleInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    moduleInfo.codeSize = sizeof(kShadowVertSpv);
    moduleInfo.pCode = kShadowVertSpv;
    VkShaderModule vertex = VK_NULL_HANDLE;
    VkShaderModule fragment = VK_NULL_HANDLE;
    vkCreateShaderModule(device_, &moduleInfo, nullptr, &vertex);
    moduleInfo.codeSize = sizeof(kShadowFragSpv);
    moduleInfo.pCode = kShadowFragSpv;
    vkCreateShaderModule(device_, &moduleInfo, nullptr, &fragment);
    if (vertex == VK_NULL_HANDLE || fragment == VK_NULL_HANDLE) {
        if (vertex != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, vertex, nullptr);
        }
        if (fragment != VK_NULL_HANDLE) {
            vkDestroyShaderModule(device_, fragment, nullptr);
        }
        error = "vkCreateShaderModule(shadow) failed";
        return false;
    }
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    stages[1].pName = "main";
    VkVertexInputBindingDescription binding{0, 4u * sizeof(float), VK_VERTEX_INPUT_RATE_VERTEX};
    VkVertexInputAttributeDescription attribute{0, 0, VK_FORMAT_R32G32B32A32_SFLOAT, 0};
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInput.vertexBindingDescriptionCount = 1;
    vertexInput.pVertexBindingDescriptions = &binding;
    vertexInput.vertexAttributeDescriptionCount = 1;
    vertexInput.pVertexAttributeDescriptions = &attribute;
    VkPipelineInputAssemblyStateCreateInfo assembly{};
    assembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkPipelineViewportStateCreateInfo viewport{};
    viewport.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewport.viewportCount = 1;
    viewport.scissorCount = 1;
    // Culling as the scene's (back faces, counter-clockwise front); the volume passes change which
    // winding is the front (00426660's glFrontFace) through the dynamic state.
    VkPipelineRasterizationStateCreateInfo raster{};
    raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_BACK_BIT;
    raster.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
    raster.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo multisample{};
    multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisample.rasterizationSamples = samples;
    // 00451a50: depth test on (GL_LEQUAL), no depth writes, stencil always passing with 0xff written;
    // the volume passes set the depth-fail op (GL_INCR, then GL_DECR) through the dynamic state.
    VkPipelineDepthStencilStateCreateInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
    depth.depthTestEnable = VK_TRUE;
    depth.depthWriteEnable = VK_FALSE;
    depth.depthCompareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
    depth.stencilTestEnable = VK_TRUE;
    depth.front.failOp = VK_STENCIL_OP_KEEP;
    depth.front.passOp = VK_STENCIL_OP_KEEP;
    depth.front.depthFailOp = VK_STENCIL_OP_INCREMENT_AND_CLAMP;
    depth.front.compareOp = VK_COMPARE_OP_ALWAYS;
    depth.front.compareMask = 0x0Fu;
    depth.front.writeMask = 0xFFu;
    depth.front.reference = 0x0Fu;
    depth.back = depth.front;
    // glColorMask(0, 0, 0, 0); the remaster pass's motion and reactive targets are never written here.
    std::array<VkPipelineColorBlendAttachmentState, 3> masked{};
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = formatCount;
    blend.pAttachments = masked.data();
    const VkDynamicState volumeStates[4] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR,
                                            VK_DYNAMIC_STATE_FRONT_FACE, VK_DYNAMIC_STATE_STENCIL_OP};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = 4;
    dynamic.pDynamicStates = volumeStates;
    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = formatCount;
    rendering.pColorAttachmentFormats = formats;
    rendering.depthAttachmentFormat = depthFormat_;
    rendering.stencilAttachmentFormat = depthFormat_;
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
    const VkResult volumeResult = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &volume);
    // 00450730: the fan, stencil GL_LEQUAL against 1 << (bits - 1) with nothing written (glStencilMask(0)),
    // depth test off, SRC_ALPHA / ONE_MINUS_SRC_ALPHA, as a fan.
    VkPipelineInputAssemblyStateCreateInfo fanAssembly = assembly;
    fanAssembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_FAN;
    VkPipelineDepthStencilStateCreateInfo fanDepth = depth;
    fanDepth.depthTestEnable = VK_FALSE;
    fanDepth.front.depthFailOp = VK_STENCIL_OP_KEEP;
    fanDepth.front.compareOp = VK_COMPARE_OP_LESS_OR_EQUAL;
    fanDepth.front.compareMask = 0xFFFFFFFFu;
    fanDepth.front.writeMask = 0u;
    fanDepth.front.reference = 0x80u;
    fanDepth.back = fanDepth.front;
    VkPipelineColorBlendAttachmentState fanAttachment{};
    fanAttachment.blendEnable = VK_TRUE;
    fanAttachment.srcColorBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
    fanAttachment.dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    fanAttachment.colorBlendOp = VK_BLEND_OP_ADD;
    fanAttachment.srcAlphaBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
    fanAttachment.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    fanAttachment.alphaBlendOp = VK_BLEND_OP_ADD;
    fanAttachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT
        | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
    if (formatCount > 1u) {
        // Remaster: the HDR alpha is the cover of what is drawn (atmos_composite.frag lays the procedural sky under
        // it); a shadow darkens what is there and covers nothing.
        fanAttachment.colorWriteMask &= ~VK_COLOR_COMPONENT_A_BIT;
    }
    std::array<VkPipelineColorBlendAttachmentState, 3> fanAttachments{fanAttachment, masked[1], masked[2]};
    VkPipelineColorBlendStateCreateInfo fanBlend = blend;
    fanBlend.pAttachments = fanAttachments.data();
    VkPipelineDynamicStateCreateInfo fanDynamic = dynamic;
    fanDynamic.dynamicStateCount = 2;
    VkGraphicsPipelineCreateInfo fanInfo = info;
    fanInfo.pInputAssemblyState = &fanAssembly;
    fanInfo.pDepthStencilState = &fanDepth;
    fanInfo.pColorBlendState = &fanBlend;
    fanInfo.pDynamicState = &fanDynamic;
    const VkResult fanResult = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &fanInfo, nullptr, &fan);
    vkDestroyShaderModule(device_, vertex, nullptr);
    vkDestroyShaderModule(device_, fragment, nullptr);
    if (volumeResult != VK_SUCCESS || fanResult != VK_SUCCESS) {
        error = concat("vkCreateGraphicsPipelines(shadow) failed: ", static_cast<int>(volumeResult), " ",
                       static_cast<int>(fanResult));
        return false;
    }
    return true;
}

void VulkanScene::drawShadows(VkCommandBuffer commandBuffer, const SceneCamera& camera, const float* viewProjection)
{
    if (phase_ == Phase::GBuffer || phase_ == Phase::Mirror
        || (rt_ != nullptr && rtPrepared_ && motion_ != nullptr && rt_->modes().replacesStencilShadows())) {
        return; // the remaster shadows (ray traced or shadow maps) take the stencil volumes' place
    }
    const VkPipeline volumePipeline = motion_ != nullptr ? remaster_.shadowVolume
                                      : msaaActive_     ? msaa_.shadowVolume
                                                        : shadowVolumePipeline_;
    const VkPipeline fanPipeline = motion_ != nullptr ? remaster_.shadowFan
                                   : msaaActive_     ? msaa_.shadowFan
                                                     : shadowFanPipeline_;
    if (!shadowsOn_ || scene_ == nullptr || volumePipeline == VK_NULL_HANDLE
        || fanPipeline == VK_NULL_HANDLE || extent_.width == 0 || extent_.height == 0) {
        return;
    }
    kotor::ShadowView view;
    view.enabled = true;
    view.focus = shadowFocus_;
    view.eye = camera.eye;
    view.forward = camera.forward;
    view.farClip = camera.farClip;
    const kotor::ShadowFrame frame = kotor::buildShadowFrame(*scene_, view);
    if (!frame.active()) {
        return;
    }
    constexpr VkDeviceSize kSliceBytes = 4u * 1024u * 1024u;
    constexpr VkDeviceSize kSlices = 4u;
    if (shadowBuffer_ == VK_NULL_HANDLE) {
        std::string error;
        if (!createBuffer(kSliceBytes * kSlices, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                          shadowBuffer_, shadowMemory_, error)) {
            return;
        }
        vkMapMemory(device_, shadowMemory_, 0, VK_WHOLE_SIZE, 0, &shadowMapped_);
    }
    if (shadowMapped_ == nullptr) {
        return;
    }
    const std::size_t pointCount = frame.volume.size() + frame.disk.size();
    if (pointCount * 4u * sizeof(float) > kSliceBytes) {
        return;
    }
    const VkDeviceSize sliceOffset = kSliceBytes * (shadowFrame_++ % kSlices);
    float* out = reinterpret_cast<float*>(static_cast<char*>(shadowMapped_) + sliceOffset);
    for (const kotor::Vec3& point : frame.volume) {
        *out++ = point.x;
        *out++ = point.y;
        *out++ = point.z;
        *out++ = 0.0f;
    }
    for (std::size_t i = 0; i < frame.disk.size(); ++i) {
        *out++ = frame.disk[i].x;
        *out++ = frame.disk[i].y;
        *out++ = frame.disk[i].z;
        *out++ = i == 0 ? frame.diskAlpha : 0.0f;
    }
    ShadowPush push;
    std::memcpy(push.viewProjection, viewProjection, sizeof(push.viewProjection));
    push.fog[0] = fogColor_.x;
    push.fog[1] = fogColor_.y;
    push.fog[2] = fogColor_.z;
    push.fog[3] = fogOn_ ? 1.0f : 0.0f;
    push.eye[0] = camera.eye.x;
    push.eye[1] = camera.eye.y;
    push.eye[2] = camera.eye.z;
    push.eye[3] = fogNear_;
    push.range[0] = fogFar_;
    // Scene::Render clears the stencil to 2^(bits-1)-1 before RenderShadows (0045172e).
    VkClearAttachment clear{};
    clear.aspectMask = VK_IMAGE_ASPECT_STENCIL_BIT;
    clear.clearValue.depthStencil = {1.0f, 0x7Fu};
    VkClearRect rect{};
    rect.rect.extent = extent_;
    rect.layerCount = 1;
    vkCmdClearAttachments(commandBuffer, 1, &clear, 1, &rect);
    vkCmdBindVertexBuffers(commandBuffer, 0, 1, &shadowBuffer_, &sliceOffset);
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, volumePipeline);
    vkCmdPushConstants(commandBuffer, shadowLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0,
                       sizeof(push), &push);
    const VkStencilFaceFlags both = VK_STENCIL_FACE_FRONT_AND_BACK;
    for (const kotor::ShadowFrame::Run& run : frame.runs) {
        // 00426660: glFrontFace(GL_CW) with glStencilOp(KEEP, INCR, KEEP), then GL_CCW with DECR.
        vkCmdSetFrontFace(commandBuffer, VK_FRONT_FACE_CLOCKWISE);
        vkCmdSetStencilOp(commandBuffer, both, VK_STENCIL_OP_KEEP, VK_STENCIL_OP_KEEP,
                          VK_STENCIL_OP_INCREMENT_AND_CLAMP, VK_COMPARE_OP_ALWAYS);
        vkCmdDraw(commandBuffer, run.count, 1, run.first, 0);
        vkCmdSetFrontFace(commandBuffer, VK_FRONT_FACE_COUNTER_CLOCKWISE);
        vkCmdSetStencilOp(commandBuffer, both, VK_STENCIL_OP_KEEP, VK_STENCIL_OP_KEEP,
                          VK_STENCIL_OP_DECREMENT_AND_CLAMP, VK_COMPARE_OP_ALWAYS);
        vkCmdDraw(commandBuffer, run.count, 1, run.first, 0);
    }
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, fanPipeline);
    vkCmdPushConstants(commandBuffer, shadowLayout_, VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0,
                       sizeof(push), &push);
    vkCmdDraw(commandBuffer, static_cast<std::uint32_t>(frame.disk.size()), 1,
              static_cast<std::uint32_t>(frame.volume.size()), 0);
}

bool VulkanScene::recordShadowProbe(VkCommandBuffer commandBuffer)
{
    if (!shadowProbeRequested_ || depthImage_ == VK_NULL_HANDLE || extent_.width == 0 || extent_.height == 0) {
        return false;
    }
    shadowProbeRequested_ = false;
    const VkDeviceSize bytes = static_cast<VkDeviceSize>(extent_.width) * extent_.height;
    if (shadowProbeBytes_ < bytes) {
        if (shadowProbeBuffer_ != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, shadowProbeBuffer_, nullptr);
            vkFreeMemory(device_, shadowProbeMemory_, nullptr);
            shadowProbeBuffer_ = VK_NULL_HANDLE;
            shadowProbeMemory_ = VK_NULL_HANDLE;
        }
        std::string error;
        if (!createBuffer(bytes, VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                          shadowProbeBuffer_, shadowProbeMemory_, error)) {
            shadowProbeBytes_ = 0;
            return false;
        }
        shadowProbeBytes_ = bytes;
    }
    // The stencil as the frame left it (its attachment is stored); the next frame starts it from
    // UNDEFINED again (prepareDepth).
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    barrier.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = depthImage_;
    barrier.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
    barrier.srcAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0,
                         0, nullptr, 0, nullptr, 1, &barrier);
    VkBufferImageCopy region{};
    region.imageSubresource = {VK_IMAGE_ASPECT_STENCIL_BIT, 0, 0, 1};
    region.imageExtent = {extent_.width, extent_.height, 1};
    vkCmdCopyImageToBuffer(commandBuffer, depthImage_, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, shadowProbeBuffer_, 1, &region);
    shadowProbeRecorded_ = true;
    return true;
}

void VulkanScene::finishShadowProbe()
{
    if (!shadowProbeRecorded_ || shadowProbeMemory_ == VK_NULL_HANDLE) {
        return;
    }
    shadowProbeRecorded_ = false;
    void* mapped = nullptr;
    const VkDeviceSize bytes = static_cast<VkDeviceSize>(extent_.width) * extent_.height;
    if (vkMapMemory(device_, shadowProbeMemory_, 0, bytes, 0, &mapped) != VK_SUCCESS || mapped == nullptr) {
        return;
    }
    const auto* stencil = static_cast<const std::uint8_t*>(mapped);
    shadowProbeCovered_ = static_cast<std::size_t>(
        std::count_if(stencil, stencil + bytes, [](std::uint8_t value) { return value >= 0x80u; }));
    shadowProbeTotal_ = static_cast<std::size_t>(bytes);
    vkUnmapMemory(device_, shadowProbeMemory_);
    shadowProbeReady_ = true;
}

bool VulkanScene::createPipeline(VkSampleCountFlagBits samples, VkPipeline& opaquePipeline, VkPipeline& alphaPipeline,
                                 VkPipeline& additivePipeline, std::string& error)
{
    return createScenePipelines("scene.vert.spv", "scene.frag.spv", &colorFormat_, 1, false, pipelineLayout_, samples,
                                opaquePipeline, alphaPipeline, additivePipeline, error);
}

bool VulkanScene::createScenePipelines(const char* vertexFile, const char* fragmentFile, const VkFormat* formats,
                                       std::uint32_t formatCount, bool remaster, VkPipelineLayout layout,
                                       VkSampleCountFlagBits samples, VkPipeline& opaque, VkPipeline& alpha,
                                       VkPipeline& additive, std::string& error,
                                       std::span<const std::uint32_t> fragmentSpv, VkPipeline* modulate)
{
    const std::filesystem::path dir = shaderDirectory();
    const std::vector<char> vertexCode = readFile(dir / vertexFile);
    std::vector<char> fragmentCode;
    if (fragmentSpv.empty()) {
        fragmentCode = readFile(dir / fragmentFile);
    } else {
        // Remaster ray tracing: SPIR-V compiled into the engine (render/VulkanRemasterShaders.h).
        fragmentCode.resize(fragmentSpv.size_bytes());
        std::memcpy(fragmentCode.data(), fragmentSpv.data(), fragmentSpv.size_bytes());
    }
    if (vertexCode.empty() || fragmentCode.empty()) {
        error = concat(vertexFile, " / ", fragmentFile, " missing under ", dir.string());
        return false;
    }
    VkShaderModuleCreateInfo vertexInfo{};
    vertexInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    vertexInfo.codeSize = vertexCode.size();
    vertexInfo.pCode = reinterpret_cast<const std::uint32_t*>(vertexCode.data());
    VkShaderModule vertex = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device_, &vertexInfo, nullptr, &vertex) != VK_SUCCESS) {
        error = "vkCreateShaderModule(vertex) failed";
        return false;
    }
    VkShaderModuleCreateInfo fragmentInfo = vertexInfo;
    fragmentInfo.codeSize = fragmentCode.size();
    fragmentInfo.pCode = reinterpret_cast<const std::uint32_t*>(fragmentCode.data());
    VkShaderModule fragment = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device_, &fragmentInfo, nullptr, &fragment) != VK_SUCCESS) {
        vkDestroyShaderModule(device_, vertex, nullptr);
        error = "vkCreateShaderModule(fragment) failed";
        return false;
    }

    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vertex;
    stages[0].pName = "main";
    stages[1].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fragment;
    stages[1].pName = "main";

    // Binding 1 (remaster only): the vertex as the last frame drew it, a vec3 (previous position or
    // particle velocity). Its stride is dynamic: a mesh the CPU never re-poses reads its own positions.
    VkVertexInputBindingDescription bindings[2]{};
    bindings[0].binding = 0;
    bindings[0].stride = sizeof(kotor::SceneVertex);
    bindings[0].inputRate = VK_VERTEX_INPUT_RATE_VERTEX;
    bindings[1] = {1, 3u * sizeof(float), VK_VERTEX_INPUT_RATE_VERTEX};
    VkVertexInputAttributeDescription attributes[6]{};
    attributes[0] = {0, 0, VK_FORMAT_R32G32B32_SFLOAT,
                     static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, position))};
    attributes[1] = {1, 0, VK_FORMAT_R32G32B32_SFLOAT,
                     static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, normal))};
    attributes[2] = {2, 0, VK_FORMAT_R32G32_SFLOAT,
                     static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, uv))};
    attributes[3] = {3, 0, VK_FORMAT_R32G32_SFLOAT,
                     static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, uv1))};
    attributes[4] = {4, 0, VK_FORMAT_R32G32B32A32_SFLOAT,
                     static_cast<std::uint32_t>(offsetof(kotor::SceneVertex, selfIllum))};
    attributes[5] = {5, 1, VK_FORMAT_R32G32B32_SFLOAT, 0};
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInput.vertexBindingDescriptionCount = remaster ? 2 : 1;
    vertexInput.pVertexBindingDescriptions = bindings;
    vertexInput.vertexAttributeDescriptionCount = remaster ? 6 : 5;
    vertexInput.pVertexAttributeDescriptions = attributes;

    VkPipelineInputAssemblyStateCreateInfo inputAssembly{};
    inputAssembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    inputAssembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;

    VkPipelineViewportStateCreateInfo viewport{};
    viewport.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewport.viewportCount = 1;
    viewport.scissorCount = 1;
    VkPipelineRasterizationStateCreateInfo raster{};
    raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_BACK_BIT;
    raster.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
    raster.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo multisample{};
    multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisample.rasterizationSamples = samples;
    VkPipelineDepthStencilStateCreateInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
    depth.depthTestEnable = VK_TRUE;
    depth.depthWriteEnable = VK_TRUE;
    depth.depthCompareOp = VK_COMPARE_OP_LESS_OR_EQUAL; // GL_LEQUAL in retail (004513a6)
    VkPipelineColorBlendAttachmentState blendAttachment{};
    blendAttachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT
        | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
    blendAttachment.blendEnable = VK_FALSE;
    // Remaster targets 1 and 2: solid surfaces write their motion and a zero reactive value.
    std::array<VkPipelineColorBlendAttachmentState, 3> attachments{blendAttachment, blendAttachment, blendAttachment};
    attachments[1].colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT;
    attachments[2].colorWriteMask = VK_COLOR_COMPONENT_R_BIT;
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = remaster ? formatCount : 1;
    blend.pAttachments = remaster ? attachments.data() : &blendAttachment;
    const VkDynamicState dynamicStates[6] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR,
                                             VK_DYNAMIC_STATE_CULL_MODE, VK_DYNAMIC_STATE_DEPTH_WRITE_ENABLE,
                                             VK_DYNAMIC_STATE_DEPTH_TEST_ENABLE,
                                             VK_DYNAMIC_STATE_VERTEX_INPUT_BINDING_STRIDE};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = remaster ? 6 : 5;
    dynamic.pDynamicStates = dynamicStates;

    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = formatCount;
    rendering.pColorAttachmentFormats = formats;
    rendering.depthAttachmentFormat = depthFormat_;
    rendering.stencilAttachmentFormat = depthFormat_;

    VkGraphicsPipelineCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    info.pNext = &rendering;
    info.stageCount = 2;
    info.pStages = stages;
    info.pVertexInputState = &vertexInput;
    info.pInputAssemblyState = &inputAssembly;
    info.pViewportState = &viewport;
    info.pRasterizationState = &raster;
    info.pMultisampleState = &multisample;
    info.pDepthStencilState = &depth;
    info.pColorBlendState = &blend;
    info.pDynamicState = &dynamic;
    info.layout = layout;
    const VkResult result = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &info, nullptr, &opaque);
    auto createBlend = [&](VkPipeline& target, VkBlendFactor source, VkBlendFactor destination) {
        VkPipelineColorBlendAttachmentState attachment = blendAttachment;
        attachment.blendEnable = VK_TRUE;
        attachment.srcColorBlendFactor = source;
        attachment.dstColorBlendFactor = destination;
        attachment.colorBlendOp = VK_BLEND_OP_ADD;
        attachment.srcAlphaBlendFactor = source;
        attachment.dstAlphaBlendFactor = destination;
        attachment.alphaBlendOp = VK_BLEND_OP_ADD;
        // Remaster: what blends raises the reactive value. Its motion goes in by the shader's motion w (1 for a
        // solid texel: retail blends most walls and characters at alpha 1; 0 keeps the motion of the surface
        // behind a see-through one).
        std::array<VkPipelineColorBlendAttachmentState, 3> blended{attachment, attachments[1], attachments[2]};
        // The HDR alpha is the cover of what is drawn (atmos_composite.frag lays the procedural sky under it): an
        // alpha blend covers by its alpha (ONE, ONE_MINUS_SRC_ALPHA), an additive one adds light and covers nothing.
        blended[0].srcAlphaBlendFactor = destination == VK_BLEND_FACTOR_ONE ? VK_BLEND_FACTOR_ZERO : VK_BLEND_FACTOR_ONE;
        blended[0].dstAlphaBlendFactor = destination == VK_BLEND_FACTOR_ONE ? VK_BLEND_FACTOR_ONE
                                                                            : VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
        blended[1].blendEnable = VK_TRUE;
        blended[1].srcColorBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
        blended[1].dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
        blended[1].colorBlendOp = VK_BLEND_OP_ADD;
        blended[1].srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        blended[1].dstAlphaBlendFactor = VK_BLEND_FACTOR_ZERO;
        blended[1].alphaBlendOp = VK_BLEND_OP_ADD;
        blended[2].blendEnable = VK_TRUE;
        blended[2].srcColorBlendFactor = VK_BLEND_FACTOR_ONE;
        blended[2].dstColorBlendFactor = VK_BLEND_FACTOR_ONE;
        blended[2].colorBlendOp = VK_BLEND_OP_MAX;
        blended[2].srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        blended[2].dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
        blended[2].alphaBlendOp = VK_BLEND_OP_MAX;
        VkPipelineColorBlendStateCreateInfo blendState = blend;
        blendState.pAttachments = remaster ? blended.data() : &attachment;
        VkGraphicsPipelineCreateInfo variant = info;
        variant.pColorBlendState = &blendState;
        return vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &variant, nullptr, &target);
    };
    const VkResult alphaResult = createBlend(alpha, VK_BLEND_FACTOR_SRC_ALPHA,
                                             VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA);
    const VkResult additiveResult = createBlend(additive, VK_BLEND_FACTOR_SRC_ALPHA,
                                                VK_BLEND_FACTOR_ONE);
    (void)alphaResult;
    (void)additiveResult;
    if (modulate != nullptr) {
        // Lane holo's screen overlay: the colour target scaled by the fragment's colour (DST_COLOR / ZERO).
        (void)createBlend(*modulate, VK_BLEND_FACTOR_DST_COLOR, VK_BLEND_FACTOR_ZERO);
    }
    vkDestroyShaderModule(device_, fragment, nullptr);
    vkDestroyShaderModule(device_, vertex, nullptr);
    if (result != VK_SUCCESS) {
        error = concat("vkCreateGraphicsPipelines(scene) failed: ", static_cast<int>(result));
        return false;
    }
    return true;
}

namespace {

// Level 0 holds the new texels in TRANSFER_DST. Builds the mip chain, each level blitted from the
// one above, as glGenerateMipmap does on GL, and leaves every level ready for the shaders.
void recordMipChain(VkCommandBuffer command, VkImage image, std::int32_t width, std::int32_t height,
                    std::uint32_t mipLevels)
{
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    std::int32_t mipWidth = width;
    std::int32_t mipHeight = height;
    for (std::uint32_t level = 1; level < mipLevels; ++level) {
        barrier.subresourceRange.baseMipLevel = level - 1u;
        barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
        barrier.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        barrier.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &barrier);
        const std::int32_t nextWidth = std::max(mipWidth / 2, 1);
        const std::int32_t nextHeight = std::max(mipHeight / 2, 1);
        VkImageBlit blit{};
        blit.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, level - 1u, 0, 1};
        blit.srcOffsets[1] = {mipWidth, mipHeight, 1};
        blit.dstSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, level, 0, 1};
        blit.dstOffsets[1] = {nextWidth, nextHeight, 1};
        vkCmdBlitImage(command, image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, image,
                       VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &blit, VK_FILTER_LINEAR);
        barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        barrier.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        barrier.srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &barrier);
        mipWidth = nextWidth;
        mipHeight = nextHeight;
    }
    barrier.subresourceRange.baseMipLevel = mipLevels - 1u;
    barrier.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    barrier.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
    vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, 0, 0,
                         nullptr, 0, nullptr, 1, &barrier);
}

} // namespace

// An animated texture rewrote its image (retail 00462520 and 00461820 upload through the texture's
// vfunc +0xac). One staging slot per frame in flight: the fence of this slot's frame has been waited
// on, so nothing still reads it. The barrier orders the copy after the fragment reads of the frame
// before.
void VulkanScene::updateProceduralTextures(VkCommandBuffer commandBuffer, std::uint32_t frameSlot,
                                           std::uint32_t frameSlots)
{
    if (scene_ == nullptr || scene_->procedurals.empty()) {
        return;
    }
    for (const kotor::ProceduralTexture& state : scene_->procedurals) {
        if (state.texture + 1u >= textures_.size() || state.texture >= scene_->textures.size()) {
            continue;
        }
        const kotor::Texture& texture = scene_->textures[state.texture];
        ProceduralStaging* staging = nullptr;
        for (ProceduralStaging& held : proceduralStaging_) {
            staging = held.texture == state.texture ? &held : staging;
        }
        if (staging == nullptr) {
            ProceduralStaging created;
            created.texture = state.texture;
            created.slotBytes = texture.image.rgba.size();
            std::string error;
            if (!createBuffer(created.slotBytes * frameSlots, VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                              VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                              created.buffer, created.memory, error)) {
                logWarn(concat("animated texture ", texture.name, ": ", error));
                continue;
            }
            vkMapMemory(device_, created.memory, 0, created.slotBytes * frameSlots, 0, &created.mapped);
            proceduralStaging_.push_back(created);
            staging = &proceduralStaging_.back();
        }
        if (staging->revision == texture.revision || staging->slotBytes != texture.image.rgba.size()) {
            continue;
        }
        staging->revision = texture.revision;
        const VkDeviceSize offset = staging->slotBytes * frameSlot;
        std::memcpy(static_cast<char*>(staging->mapped) + offset, texture.image.rgba.data(), staging->slotBytes);
        std::uint32_t mipLevels = 1;
        for (int size = std::max(texture.image.width, texture.image.height); size > 1; size /= 2) {
            ++mipLevels;
        }
        const VkImage image = textures_[state.texture].image;
        VkImageMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.oldLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        barrier.newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
        barrier.srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
        barrier.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.image = image;
        barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, mipLevels, 0, 1};
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0,
                             0, nullptr, 0, nullptr, 1, &barrier);
        VkBufferImageCopy copy{};
        copy.bufferOffset = offset;
        copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        copy.imageExtent = {static_cast<std::uint32_t>(texture.image.width),
                            static_cast<std::uint32_t>(texture.image.height), 1};
        vkCmdCopyBufferToImage(commandBuffer, staging->buffer, image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &copy);
        recordMipChain(commandBuffer, image, texture.image.width, texture.image.height, mipLevels);
    }
}

bool VulkanScene::createTexture(const kotor::Texture& texture, GpuTexture& gpu, std::string& error)
{
    const kotor::Image& image = texture.image;
    if (image.width <= 0 || image.height <= 0 || image.rgba.empty()) {
        error = "empty scene texture " + texture.name;
        return false;
    }
    VkBuffer staging = VK_NULL_HANDLE;
    VkDeviceMemory stagingMemory = VK_NULL_HANDLE;
    if (!createBuffer(image.rgba.size(), VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                      staging, stagingMemory, error)) {
        return false;
    }
    void* mapped = nullptr;
    vkMapMemory(device_, stagingMemory, 0, image.rgba.size(), 0, &mapped);
    std::memcpy(mapped, image.rgba.data(), image.rgba.size());
    vkUnmapMemory(device_, stagingMemory);

    VkImageCreateInfo imageInfo{};
    imageInfo.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    imageInfo.imageType = VK_IMAGE_TYPE_2D;
    imageInfo.extent = {static_cast<std::uint32_t>(image.width), static_cast<std::uint32_t>(image.height), 1};
    std::uint32_t mipLevels = 1;
    for (int size = std::max(image.width, image.height); size > 1; size /= 2) {
        ++mipLevels;
    }
    imageInfo.mipLevels = mipLevels;
    imageInfo.arrayLayers = 1;
    imageInfo.format = VK_FORMAT_R8G8B8A8_UNORM;
    imageInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
    imageInfo.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    imageInfo.usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT;
    imageInfo.samples = VK_SAMPLE_COUNT_1_BIT;
    imageInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateImage(device_, &imageInfo, nullptr, &gpu.image) != VK_SUCCESS) {
        error = "vkCreateImage failed for " + texture.name;
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, gpu.image, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    vkAllocateMemory(device_, &allocate, nullptr, &gpu.memory);
    vkBindImageMemory(device_, gpu.image, gpu.memory, 0);

    const auto oneTime = [&](const std::function<void(VkCommandBuffer)>& body) -> bool {
        VkCommandBufferAllocateInfo allocateCmd{};
        allocateCmd.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
        allocateCmd.commandPool = commandPool_;
        allocateCmd.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        allocateCmd.commandBufferCount = 1;
        VkCommandBuffer command = VK_NULL_HANDLE;
        if (vkAllocateCommandBuffers(device_, &allocateCmd, &command) != VK_SUCCESS) {
            return false;
        }
        VkCommandBufferBeginInfo begin{};
        begin.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
        begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
        vkBeginCommandBuffer(command, &begin);
        body(command);
        vkEndCommandBuffer(command);
        VkSubmitInfo submit{};
        submit.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
        submit.commandBufferCount = 1;
        submit.pCommandBuffers = &command;
        vkQueueSubmit(queue_, 1, &submit, VK_NULL_HANDLE);
        gpuQueueIdle(device_, queue_, "vkQueueWaitIdle (scene createTexture)");
        vkFreeCommandBuffers(device_, commandPool_, 1, &command);
        return true;
    };
    const bool uploaded = oneTime([&](VkCommandBuffer command) {
        VkImageMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        barrier.newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
        barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.image = gpu.image;
        barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, mipLevels, 0, 1};
        barrier.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &barrier);
        VkBufferImageCopy copy{};
        copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        copy.imageExtent = {static_cast<std::uint32_t>(image.width), static_cast<std::uint32_t>(image.height), 1};
        vkCmdCopyBufferToImage(command, staging, gpu.image, VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &copy);
        recordMipChain(command, gpu.image, image.width, image.height, mipLevels);
    });
    vkDestroyBuffer(device_, staging, nullptr);
    vkFreeMemory(device_, stagingMemory, nullptr);
    if (!uploaded) {
        error = "scene texture upload command failed";
        return false;
    }

    VkImageViewCreateInfo viewInfo{};
    viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    viewInfo.image = gpu.image;
    viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
    viewInfo.format = VK_FORMAT_R8G8B8A8_UNORM;
    viewInfo.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, mipLevels, 0, 1};
    return vkCreateImageView(device_, &viewInfo, nullptr, &gpu.view) == VK_SUCCESS;
}

void VulkanScene::destroyTextures()
{
    for (ProceduralStaging& staging : proceduralStaging_) {
        vkDestroyBuffer(device_, staging.buffer, nullptr);
        vkFreeMemory(device_, staging.memory, nullptr);
    }
    proceduralStaging_.clear();
    for (GpuTexture& texture : textures_) {
        if (texture.view != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, texture.view, nullptr);
        }
        if (texture.image != VK_NULL_HANDLE) {
            vkDestroyImage(device_, texture.image, nullptr);
        }
        if (texture.memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_, texture.memory, nullptr);
        }
    }
    textures_.clear();
    destroyPbrMaps();
    hiresBytes_ = 0;
    hiresCapLogged_ = false;
    if (descriptorPool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, descriptorPool_, nullptr);
        descriptorPool_ = VK_NULL_HANDLE;
    }
}

void VulkanScene::padCullBox(CullBox& box) const
{
    if (!box.valid()) {
        return;
    }
    // Jitter and rounding; with lane nature the wind may move a plant's vertices by up to ~6 % of its height (a gale,
    // the most supple flex) plus the branch flutter, all in the vertex shader.
    float pad = 0.05f;
    if (natureCapable_) {
        pad += 0.5f + 0.06f * (box.high.z - box.low.z);
    }
    box.grow(pad);
}

void VulkanScene::buildCullBoxes(GpuMesh& mesh, const std::vector<kotor::SceneVertex>& vertices,
                                 const std::vector<std::uint32_t>& indices) const
{
    mesh.meshBox = {};
    for (const kotor::SceneVertex& vertex : vertices) {
        mesh.meshBox.add(vertex.position);
    }
    padCullBox(mesh.meshBox);
    // A moving mesh's vertex ring may draw a pose a frame older than the CPU's, and force shells grow along the normal.
    mesh.meshBox.grow(0.25f);
    mesh.cullBoxes.assign(mesh.batches.size(), CullBox{});
    mesh.batchVertexRange.assign(mesh.batches.size(), {UINT32_MAX, 0u});
    for (std::size_t b = 0; b < mesh.batches.size(); ++b) {
        const kotor::TextureBatch& batch = mesh.batches[b];
        const std::size_t end = std::min<std::size_t>(std::size_t{batch.firstIndex} + batch.indexCount, indices.size());
        CullBox& box = mesh.cullBoxes[b];
        std::array<std::uint32_t, 2>& range = mesh.batchVertexRange[b];
        for (std::size_t i = batch.firstIndex; i < end; ++i) {
            const std::uint32_t index = indices[i];
            if (index < vertices.size()) {
                box.add(vertices[index].position);
                range[0] = std::min(range[0], index);
                range[1] = std::max(range[1], index);
            }
        }
        padCullBox(box);
    }
}

VulkanScene::GpuMesh VulkanScene::uploadMesh(const std::vector<kotor::SceneVertex>& vertices,
                                             const std::vector<std::uint32_t>& indices,
                                             const std::vector<kotor::TextureBatch>& batches,
                                             std::uint32_t entity, std::string& error)
{
    GpuMesh mesh;
    mesh.entity = entity;
    mesh.batches = batches;
    filterWaterBatches(mesh.batches);
    mesh.vertexBytes = vertices.size() * sizeof(kotor::SceneVertex);
    buildCullBoxes(mesh, vertices, indices);
    if (natureCapable_) {
        // Lane nature: where each batch stands (its sway weights run from its lowest to its highest point).
        // Ground tells itself apart by its shape: most of its area faces up and it spreads far wider than it rises.
        mesh.batchBounds.assign(batches.size(), {0.0f, 0.0f, 0.0f, 0.0f});
        for (std::size_t b = 0; b < batches.size(); ++b) {
            kotor::Vec3 low{std::numeric_limits<float>::max(), std::numeric_limits<float>::max(), std::numeric_limits<float>::max()};
            kotor::Vec3 high{std::numeric_limits<float>::lowest(), std::numeric_limits<float>::lowest(), std::numeric_limits<float>::lowest()};
            double area = 0.0;
            double up = 0.0;
            const std::size_t end = std::min<std::size_t>(std::size_t{batches[b].firstIndex} + batches[b].indexCount, indices.size());
            for (std::size_t i = batches[b].firstIndex; i + 2u < end; i += 3u) {
                if (indices[i] >= vertices.size() || indices[i + 1u] >= vertices.size() || indices[i + 2u] >= vertices.size()) {
                    continue;
                }
                const kotor::Vec3& a = vertices[indices[i]].position;
                const kotor::Vec3& c1 = vertices[indices[i + 1u]].position;
                const kotor::Vec3& c2 = vertices[indices[i + 2u]].position;
                for (const kotor::Vec3* p : {&a, &c1, &c2}) {
                    low = {std::min(low.x, p->x), std::min(low.y, p->y), std::min(low.z, p->z)};
                    high = {std::max(high.x, p->x), std::max(high.y, p->y), std::max(high.z, p->z)};
                }
                const kotor::Vec3 n = kotor::cross(c1 - a, c2 - a);
                const double twice = static_cast<double>(kotor::length(n));
                area += twice;
                if (twice > 0.0 && std::abs(static_cast<double>(n.z)) / twice > 0.8) {
                    up += twice;
                }
            }
            if (low.z <= high.z) {
                mesh.batchBounds[b] = {low.z, high.z, area > 0.0 ? static_cast<float>(up / area) : 0.0f,
                                       std::max(high.x - low.x, high.y - low.y)};
            }
        }
    }
    if (vertices.empty() || indices.empty()) {
        return mesh;
    }
    // Remaster ray tracing builds its acceleration structures from these buffers; otherwise nothing is added.
    const VkBufferUsageFlags rtUsage = rt_ != nullptr && rt_->modes().rayTracing()
        ? VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT | VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_BIT_KHR
            | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
        : 0u;
    if (!createBuffer(vertices.size() * sizeof(kotor::SceneVertex), VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | rtUsage,
                      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                      mesh.vertexBuffer, mesh.vertexMemory, error)
        || !createBuffer(indices.size() * sizeof(std::uint32_t), VK_BUFFER_USAGE_INDEX_BUFFER_BIT | rtUsage,
                         VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                         mesh.indexBuffer, mesh.indexMemory, error)) {
        destroyMesh(mesh);
        return {};
    }
    mesh.rtBuffers = rtUsage != 0u;
    void* mapped = nullptr;
    if (vkMapMemory(device_, mesh.vertexMemory, 0, vertices.size() * sizeof(kotor::SceneVertex), 0, &mapped)
        != VK_SUCCESS) {
        error = "vkMapMemory(scene vertices) failed";
        destroyMesh(mesh);
        return {};
    }
    std::memcpy(mapped, vertices.data(), vertices.size() * sizeof(kotor::SceneVertex));
    vkUnmapMemory(device_, mesh.vertexMemory);
    if (vkMapMemory(device_, mesh.indexMemory, 0, indices.size() * sizeof(std::uint32_t), 0, &mapped)
        != VK_SUCCESS) {
        error = "vkMapMemory(scene indices) failed";
        destroyMesh(mesh);
        return {};
    }
    std::memcpy(mapped, indices.data(), indices.size() * sizeof(std::uint32_t));
    vkUnmapMemory(device_, mesh.indexMemory);
    return mesh;
}

void VulkanScene::refreshSceneVertices(const kotor::Scene& scene, std::size_t first, std::size_t count)
{
    if (scene_ != &scene || meshes_.empty() || meshes_.front().vertexMemory == VK_NULL_HANDLE
        || meshes_.front().vertexBytes != scene.vertices.size() * sizeof(kotor::SceneVertex)
        || first + count > scene.vertices.size() || count == 0) {
        return;
    }
    void* mapped = nullptr;
    const VkDeviceSize offset = first * sizeof(kotor::SceneVertex);
    const VkDeviceSize bytes = count * sizeof(kotor::SceneVertex);
    if (vkMapMemory(device_, meshes_.front().vertexMemory, offset, bytes, 0, &mapped) == VK_SUCCESS) {
        std::memcpy(mapped, scene.vertices.data() + first, bytes);
        vkUnmapMemory(device_, meshes_.front().vertexMemory);
    }
    // These vertices move (animated room parts): their batches are never view-culled from now on.
    GpuMesh& rooms = meshes_.front();
    for (std::size_t b = 0; b < rooms.batchVertexRange.size() && b < rooms.cullBoxes.size(); ++b) {
        const std::array<std::uint32_t, 2>& range = rooms.batchVertexRange[b];
        if (range[0] <= range[1] && range[0] < first + count && range[1] >= first) {
            rooms.cullBoxes[b] = CullBox{};
        }
    }
}

void VulkanScene::refreshEntityMeshes(const kotor::Scene& scene)
{
    std::size_t index = 1;
    for (const kotor::EntityMesh& entityMesh : scene.entityMeshes) {
        if (index >= meshes_.size()) {
            break;
        }
        GpuMesh& mesh = meshes_[index++];
        if (mesh.entity != entityMesh.entity) {
            continue;
        }
        mesh.visible = entityMesh.visible;
        mesh.fx = entityMesh.fx;
        if (mesh.vertexMemory == VK_NULL_HANDLE
            || entityMesh.vertices.size() * sizeof(kotor::SceneVertex) != mesh.vertexBytes) {
            continue;
        }
        bool written = false;
        if (rt_ != nullptr && mesh.rtBuffers) {
            // Ray tracing: no write into a buffer now (a frame in flight may read it); the newest copy waits
            // for uploadDynamicVertices and the slot whose fence has signalled.
            if (!mesh.vertexRingOn) {
                mesh.vertexRingOn = true;
                mesh.vertexRing[0] = mesh.vertexBuffer;
                mesh.vertexRingMemory[0] = mesh.vertexMemory;
                mesh.ringWrite.fill(UINT64_MAX);
                mesh.ringWrite[0] = 0; // uploadMesh's vertices
            }
            mesh.latestVertices = entityMesh.vertices;
            ++mesh.latestWrite;
            written = true;
        } else {
            if (mesh.vertexRingOn) {
                mesh.vertexBuffer = mesh.vertexRing[0]; // ray tracing went off: back to the one buffer
            }
            void* mapped = nullptr;
            if (vkMapMemory(device_, mesh.vertexMemory, 0, mesh.vertexBytes, 0, &mapped) == VK_SUCCESS) {
                std::memcpy(mapped, entityMesh.vertices.data(), mesh.vertexBytes);
                vkUnmapMemory(device_, mesh.vertexMemory);
                written = true;
            }
        }
        // One pass over the new pose (lane perf: these were three): the positions' hash (ray tracing: every mesh is
        // rewritten whenever anything animates, refit only those that moved), the view-culling box, and the remaster
        // motion positions (the CPU re-posed this mesh: skin, animated nodes, danglymesh; the next remaster pass
        // hands the drawn ones to the shader).
        const bool hashPositions = written && rt_ != nullptr;
        const bool boxPositions = written && remasterReady();
        const bool keepPositions = remasterReady();
        if (hashPositions || boxPositions || keepPositions) {
            std::uint64_t hash = 1469598103934665603ull;
            CullBox box{};
            const std::size_t count = entityMesh.vertices.size();
            if (keepPositions) {
                mesh.animated = true;
                mesh.currentPositions.resize(count);
            }
            for (std::size_t v = 0; v < count; ++v) {
                const kotor::Vec3& position = entityMesh.vertices[v].position;
                if (hashPositions) {
                    std::uint32_t bits[3];
                    std::memcpy(bits, &position, sizeof(bits));
                    for (const std::uint32_t word : bits) {
                        hash = (hash ^ word) * 1099511628211ull;
                    }
                }
                if (boxPositions) {
                    box.add(position);
                }
                if (keepPositions) {
                    mesh.currentPositions[v] = position;
                }
            }
            if (hashPositions && hash != mesh.positionHash) {
                mesh.positionHash = hash;
                ++mesh.revision;
            }
            if (boxPositions) {
                mesh.meshBox = box;
                padCullBox(mesh.meshBox);
                mesh.meshBox.grow(0.25f);
            }
        }
    }
}

void VulkanScene::releaseFrameSlot(std::uint32_t frameSlot)
{
    if (frameSlot < vertexSlotBusy_.size()) {
        vertexSlotBusy_[frameSlot] = false;
    }
}

void VulkanScene::uploadDynamicVertices(std::uint32_t frameSlot, std::uint32_t frameSlots)
{
    if (frameSlot >= vertexSlotBusy_.size() || frameSlots > vertexSlotBusy_.size() || frameSlot >= frameSlots) {
        return;
    }
    // Host write vs GPU read: slot s's buffers are read only by commands recorded for frame slot s. Its fence
    // signals after all of them completed (releaseFrameSlot runs after the wait), so this write cannot overlap
    // them; the commands that read it next are submitted after it, and vkQueueSubmit makes host writes to
    // HOST_COHERENT memory visible to the device. A slot still marked busy (no release since it was last
    // handed out) is not written: its frame may be in flight.
    const bool busy = vertexSlotBusy_[frameSlot];
    bool any = false;
    for (std::size_t index = 1; index < meshes_.size(); ++index) {
        GpuMesh& mesh = meshes_[index];
        if (!mesh.vertexRingOn || rt_ == nullptr) {
            continue;
        }
        any = true;
        if (mesh.vertexRing[frameSlot] == VK_NULL_HANDLE) {
            const VkBufferUsageFlags usage = VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT
                | VK_BUFFER_USAGE_ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_BIT_KHR | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
            std::string error;
            if (!createBuffer(mesh.vertexBytes, usage,
                              VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                              mesh.vertexRing[frameSlot], mesh.vertexRingMemory[frameSlot], error)) {
                logError(concat("vertex ring: ", error, "; the mesh keeps its slot ", 0, " buffer"));
                mesh.vertexRing[frameSlot] = VK_NULL_HANDLE;
                mesh.vertexRingMemory[frameSlot] = VK_NULL_HANDLE;
                continue;
            }
            mesh.ringWrite[frameSlot] = UINT64_MAX;
            if (!vertexRingLogged_) {
                vertexRingLogged_ = true;
                logInfo(concat("vertex ring: animated meshes get one vertex buffer per frame in flight (", frameSlots,
                               "); the CPU writes only the slot whose fence was waited for"));
            }
        }
        if (mesh.ringWrite[frameSlot] != mesh.latestWrite) {
            if (busy) {
                continue; // refused (logged below): the slot keeps its older, consistent vertices
            }
            void* mapped = nullptr;
            if (mesh.latestVertices.size() * sizeof(kotor::SceneVertex) == mesh.vertexBytes
                && vkMapMemory(device_, mesh.vertexRingMemory[frameSlot], 0, mesh.vertexBytes, 0, &mapped)
                    == VK_SUCCESS) {
                std::memcpy(mapped, mesh.latestVertices.data(), mesh.vertexBytes);
                vkUnmapMemory(device_, mesh.vertexRingMemory[frameSlot]);
                mesh.ringWrite[frameSlot] = mesh.latestWrite;
            }
        }
        if (mesh.ringWrite[frameSlot] != UINT64_MAX) {
            mesh.vertexBuffer = mesh.vertexRing[frameSlot];
        }
    }
    if (busy && any && !vertexSlotLogged_) {
        vertexSlotLogged_ = true;
        logError(concat("vertex ring: frame slot ", frameSlot, " handed out again before its fence was waited for "
                        "(releaseFrameSlot): its vertices were not rewritten"));
    }
    vertexSlotBusy_[frameSlot] = any;
}

void VulkanScene::destroyMesh(GpuMesh& mesh)
{
    if (mesh.vertexRingOn) {
        for (std::size_t slot = 1; slot < mesh.vertexRing.size(); ++slot) {
            if (mesh.vertexRing[slot] != VK_NULL_HANDLE) {
                vkDestroyBuffer(device_, mesh.vertexRing[slot], nullptr);
            }
            if (mesh.vertexRingMemory[slot] != VK_NULL_HANDLE) {
                vkFreeMemory(device_, mesh.vertexRingMemory[slot], nullptr);
            }
        }
        mesh.vertexBuffer = mesh.vertexRing[0]; // destroyed below with vertexMemory
        mesh.vertexRing = {};
        mesh.vertexRingMemory = {};
        mesh.vertexRingOn = false;
    }
    if (mesh.previousMapped != nullptr) {
        vkUnmapMemory(device_, mesh.previousMemory);
        mesh.previousMapped = nullptr;
    }
    if (mesh.previousBuffer != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, mesh.previousBuffer, nullptr);
        mesh.previousBuffer = VK_NULL_HANDLE;
    }
    if (mesh.previousMemory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, mesh.previousMemory, nullptr);
        mesh.previousMemory = VK_NULL_HANDLE;
    }
    if (mesh.vertexBuffer != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, mesh.vertexBuffer, nullptr);
        mesh.vertexBuffer = VK_NULL_HANDLE;
    }
    if (mesh.vertexMemory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, mesh.vertexMemory, nullptr);
        mesh.vertexMemory = VK_NULL_HANDLE;
    }
    if (mesh.indexBuffer != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, mesh.indexBuffer, nullptr);
        mesh.indexBuffer = VK_NULL_HANDLE;
    }
    if (mesh.indexMemory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, mesh.indexMemory, nullptr);
        mesh.indexMemory = VK_NULL_HANDLE;
    }
}

bool VulkanScene::upload(const kotor::Scene& scene, std::string& error)
{
    if (pipeline_ == VK_NULL_HANDLE) {
        error = "Vulkan scene pipeline is not initialized";
        return false;
    }
    scene_ = &scene;
    ambient_ = scene.ambient;
    diffuse_ = scene.diffuse;
    fogColor_ = scene.fogColor;
    fogNear_ = scene.fogNear;
    fogFar_ = scene.fogFar;
    fogOn_ = scene.fogOn;

    for (GpuMesh& mesh : meshes_) {
        destroyMesh(mesh);
    }
    meshes_.clear();
    destroyTextures();

    VkDescriptorPoolSize poolSize{};
    poolSize.type = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    // Room for what spawned creatures and changed weapons bring; past it syncMeshes starts over.
    textureCapacity_ = scene.textures.size() + 1u + 256u;
    poolSize.descriptorCount = static_cast<std::uint32_t>(textureCapacity_);
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = static_cast<std::uint32_t>(textureCapacity_);
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &poolSize;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &descriptorPool_) != VK_SUCCESS) {
        error = "vkCreateDescriptorPool failed";
        return false;
    }
    textures_.resize(scene.textures.size() + 1u);
    // The white stand-in (last) is only bound in the lightmap and environment slots: Classic sampler too.
    const std::vector<bool> lightmaps = lightmapOnlyTextures(scene);
    // Last entry: bound in the lightmap and environment slots when a batch has neither.
    kotor::Texture white;
    white.name = "__white";
    white.image.width = 1;
    white.image.height = 1;
    white.image.rgba = {255u, 255u, 255u, 255u};
    for (std::size_t i = 0; i < textures_.size(); ++i) {
        const kotor::Texture& source = i < scene.textures.size() ? scene.textures[i] : white;
        if (!addTexture(source, i >= lightmaps.size() || lightmaps[i], textures_[i], error)) {
            return false;
        }
    }

    updateWaterLayout(scene);
    GpuMesh room = uploadMesh(scene.vertices, scene.indices, scene.batches, UINT32_MAX, error);
    // A module can have no static geometry at all: M12ab's rooms all move with scriptloop clips
    // (00646180), so everything it draws is in entity meshes. Draws skip a mesh without buffers.
    if (room.vertexBuffer == VK_NULL_HANDLE && !scene.vertices.empty() && !scene.indices.empty()) {
        return false;
    }
    meshes_.push_back(std::move(room));
    for (const kotor::EntityMesh& entityMesh : scene.entityMeshes) {
        // An empty mesh keeps its place too: refreshEntityMeshes walks both lists in step.
        GpuMesh mesh = uploadMesh(entityMesh.vertices, entityMesh.indices, entityMesh.batches,
                                  entityMesh.entity, error);
        mesh.visible = entityMesh.visible;
        mesh.fx = entityMesh.fx;
        mesh.uid = entityMesh.uid;
        mesh.indexCount = entityMesh.indices.size();
        meshes_.push_back(std::move(mesh));
    }
    if (rt_ != nullptr) {
        rt_->sceneChanged();
        syncRayTracingTextures();
    }
    writeSurfaceTable(scene);
    loadPbrMaps(scene);
    return true;
}

// ---- Lane pbr: generated material maps (docs/remaster/pbr.md) -------------------------------------------------

namespace {

bool loadPbrPng(const std::filesystem::path& file, kotor::Image& out)
{
    SDL_Surface* loaded = SDL_LoadPNG(file.string().c_str());
    if (loaded == nullptr) {
        return false;
    }
    SDL_Surface* rgba = SDL_ConvertSurface(loaded, SDL_PIXELFORMAT_RGBA32);
    SDL_DestroySurface(loaded);
    if (rgba == nullptr) {
        return false;
    }
    out.width = rgba->w;
    out.height = rgba->h;
    out.rgba.resize(static_cast<std::size_t>(rgba->w) * static_cast<std::size_t>(rgba->h) * 4u);
    for (int y = 0; y < rgba->h; ++y) {
        std::memcpy(out.rgba.data() + static_cast<std::size_t>(y) * rgba->w * 4u,
                    static_cast<const std::uint8_t*>(rgba->pixels) + static_cast<std::size_t>(y) * rgba->pitch,
                    static_cast<std::size_t>(rgba->w) * 4u);
    }
    SDL_DestroySurface(rgba);
    return true;
}

std::string lowerName(std::string text)
{
    for (char& ch : text) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return text;
}

} // namespace

bool VulkanScene::createPbrTexture(const std::string& name, kotor::Image image, std::uint8_t wrap,
                                   GpuTexture& texture, VkImageView* entityView, VkDescriptorSet* entityDescriptor)
{
    kotor::Texture source;
    source.name = name;
    source.image = std::move(image);
    std::string error;
    if (!createTexture(source, texture, error)) {
        logWarn(concat("pbr: ", name, ": ", error));
        return false;
    }
    texture.wrap = static_cast<std::uint8_t>(wrap & 3u);
    texture.sampler = pbrSamplers_[texture.wrap];
    const auto describe = [&](VkImageView view, VkDescriptorSet& set) {
        VkDescriptorSetAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        allocate.descriptorPool = pbrPool_;
        allocate.descriptorSetCount = 1;
        allocate.pSetLayouts = &descriptorSetLayout_;
        if (vkAllocateDescriptorSets(device_, &allocate, &set) != VK_SUCCESS) {
            set = VK_NULL_HANDLE;
            return false;
        }
        VkDescriptorImageInfo imageInfo{};
        imageInfo.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        imageInfo.imageView = view;
        imageInfo.sampler = texture.sampler;
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = set;
        write.dstBinding = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &imageInfo;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        return true;
    };
    if (!describe(texture.view, texture.descriptor)) {
        return false;
    }
    if (entityView != nullptr && entityDescriptor != nullptr) {
        // The same image with its alpha (the parallax depth) read as 0: entities (creatures, doors, placeables)
        // take the normal, roughness and AO but never parallax.
        std::uint32_t mipLevels = 1;
        for (int size = std::max(source.image.width, source.image.height); size > 1; size /= 2) {
            ++mipLevels;
        }
        VkImageViewCreateInfo viewInfo{};
        viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
        viewInfo.image = texture.image;
        viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
        viewInfo.format = VK_FORMAT_R8G8B8A8_UNORM;
        viewInfo.components = {VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_IDENTITY,
                               VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_ZERO};
        viewInfo.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, mipLevels, 0, 1};
        if (vkCreateImageView(device_, &viewInfo, nullptr, entityView) != VK_SUCCESS) {
            *entityView = VK_NULL_HANDLE;
            return false;
        }
        if (!describe(*entityView, *entityDescriptor)) {
            return false;
        }
    }
    return true;
}

void VulkanScene::loadPbrMaps(const kotor::Scene& scene)
{
    destroyPbrMaps();
    // The scene light file's "pbr" block: its folder and scales; "enabled": false turns the maps off.
    std::filesystem::path dir = pbrDir_;
    float normalScale = 1.0f;
    float parallaxScale = 1.0f;
    float aoScale = 1.0f;
    if (scene.sceneLight != nullptr && scene.sceneLight->pbr) {
        const kotor::SceneLight::Pbr& file = *scene.sceneLight->pbr;
        if (!file.enabled) {
            dir.clear();
        } else if (!file.dir.empty()) {
            dir = file.dir;
        }
        normalScale = file.normal;
        parallaxScale = file.parallax;
        aoScale = file.ao;
    }
    // Samplers: the texture's wrap, anisotropic, no upscaler LOD bias (a sharper normal or height mip shimmers).
    VkSamplerCreateInfo samplerInfo{};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    samplerInfo.magFilter = VK_FILTER_LINEAR;
    samplerInfo.minFilter = VK_FILTER_LINEAR;
    samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_LINEAR;
    samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    samplerInfo.anisotropyEnable = maxAnisotropy_ > 1.0f ? VK_TRUE : VK_FALSE;
    samplerInfo.maxAnisotropy = std::min(8.0f, maxAnisotropy_);
    samplerInfo.maxLod = VK_LOD_CLAMP_NONE;
    for (int flags = 0; flags < 4; ++flags) {
        samplerInfo.addressModeU = (flags & 1) != 0 ? VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE : VK_SAMPLER_ADDRESS_MODE_REPEAT;
        samplerInfo.addressModeV = (flags & 2) != 0 ? VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE : VK_SAMPLER_ADDRESS_MODE_REPEAT;
        if (vkCreateSampler(device_, &samplerInfo, nullptr, &pbrSamplers_[flags]) != VK_SUCCESS) {
            logWarn("pbr: sampler creation failed: no material maps");
            destroyPbrMaps();
            return;
        }
    }
    // The index (tools/pbr/pbr_gen.py): resref class normal_strength parallax_metres source.
    std::unordered_map<std::string, float> parallax;
    if (!dir.empty()) {
        std::ifstream index(dir / "index.txt");
        if (!index) {
            logWarn(concat("pbr: no index.txt in ", dir.string(), ": no material maps"));
            dir.clear();
        }
        std::string line;
        while (index && std::getline(index, line)) {
            if (line.empty() || line[0] == '#') {
                continue;
            }
            std::istringstream fields(line);
            std::string name;
            std::string kind;
            float strength = 0.0f;
            float depth = 0.0f;
            if (fields >> name >> kind >> strength >> depth) {
                parallax[lowerName(name)] = depth;
            }
        }
    }
    const std::size_t count = textures_.size();
    VkDescriptorPoolSize poolSize{};
    poolSize.type = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    poolSize.descriptorCount = static_cast<std::uint32_t>(parallax.empty() ? 3u : 3u * count + 3u);
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = poolSize.descriptorCount;
    poolInfo.poolSizeCount = 1;
    poolInfo.pPoolSizes = &poolSize;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &pbrPool_) != VK_SUCCESS) {
        logWarn("pbr: descriptor pool failed: no material maps");
        destroyPbrMaps();
        return;
    }
    // The flat pair: a normal straight out (128, 128, 255), roughness 0 (the table's stays), AO and cavity 1,
    // no parallax. Bound wherever a texture has no maps: the relit pass draws exactly as without maps.
    kotor::Image flatNormal;
    flatNormal.width = 1;
    flatNormal.height = 1;
    flatNormal.rgba = {128u, 128u, 255u, 255u};
    kotor::Image flatSurface = flatNormal;
    flatSurface.rgba = {0u, 255u, 255u, 0u};
    if (!createPbrTexture("__pbr_flat_n", flatNormal, 0u, pbrFlat_.normalHeight, nullptr, nullptr)
        || !createPbrTexture("__pbr_flat_s", flatSurface, 0u, pbrFlat_.surface, &pbrFlat_.entityView,
                             &pbrFlat_.entityDescriptor)) {
        logWarn("pbr: the flat maps failed");
        return;
    }
    if (parallax.empty()) {
        return;
    }
    pbr_.resize(std::min(count, scene.textures.size()));
    std::size_t loaded = 0;
    std::string missing;
    for (std::size_t i = 0; i < pbr_.size(); ++i) {
        const std::string name = lowerName(scene.textures[i].name);
        const auto entry = parallax.find(name);
        if (entry == parallax.end()) {
            continue;
        }
        kotor::Image n;
        kotor::Image h;
        kotor::Image r;
        kotor::Image ao;
        if (!loadPbrPng(dir / (name + "_n.png"), n) || !loadPbrPng(dir / (name + "_h.png"), h)
            || !loadPbrPng(dir / (name + "_r.png"), r) || !loadPbrPng(dir / (name + "_ao.png"), ao)
            || h.width != n.width || h.height != n.height || r.width != n.width || r.height != n.height
            || ao.width != n.width || ao.height != n.height) {
            missing += " " + name;
            continue;
        }
        // Normal + height: the scene file's normal scale tilts the map's normal by that much.
        const std::size_t texels = static_cast<std::size_t>(n.width) * static_cast<std::size_t>(n.height);
        for (std::size_t t = 0; t < texels; ++t) {
            std::uint8_t* px = &n.rgba[t * 4u];
            if (normalScale != 1.0f) {
                float x = (static_cast<float>(px[0]) - 128.0f) / 127.0f * normalScale;
                float y = (static_cast<float>(px[1]) - 128.0f) / 127.0f * normalScale;
                float z = (static_cast<float>(px[2]) - 128.0f) / 127.0f;
                const float length = std::sqrt(x * x + y * y + z * z);
                if (length > 1e-6f) {
                    x /= length;
                    y /= length;
                    z /= length;
                }
                px[0] = static_cast<std::uint8_t>(std::clamp(std::lround(128.0f + x * 127.0f), 0L, 255L));
                px[1] = static_cast<std::uint8_t>(std::clamp(std::lround(128.0f + y * 127.0f), 0L, 255L));
                px[2] = static_cast<std::uint8_t>(std::clamp(std::lround(128.0f + z * 127.0f), 0L, 255L));
            }
            px[3] = h.rgba[t * 4u];
        }
        // Roughness, AO (scaled), cavity, parallax depth (metres / 0.1).
        const float depth = std::clamp(entry->second * parallaxScale / 0.1f, 0.0f, 1.0f);
        const auto depthByte = static_cast<std::uint8_t>(std::lround(depth * 255.0f));
        for (std::size_t t = 0; t < texels; ++t) {
            std::uint8_t* px = &ao.rgba[t * 4u];
            const float occlusion = 1.0f - (1.0f - static_cast<float>(px[0]) / 255.0f) * aoScale;
            px[3] = depthByte;
            px[2] = px[1];
            px[1] = static_cast<std::uint8_t>(std::clamp(std::lround(occlusion * 255.0f), 0L, 255L));
            px[0] = r.rgba[t * 4u];
        }
        const std::uint8_t wrap = textures_[i].wrap;
        PbrMaps& maps = pbr_[i];
        if (!createPbrTexture(name + "_n", std::move(n), wrap, maps.normalHeight, nullptr, nullptr)
            || !createPbrTexture(name + "_s", std::move(ao), wrap, maps.surface, &maps.entityView, &maps.entityDescriptor)) {
            missing += " " + name;
            continue;
        }
        maps.present = true;
        ++loaded;
    }
    logInfo(concat("pbr: material maps for ", loaded, " of ", scene.textures.size(), " textures from ", dir.string(),
                   " (normal x", normalScale, ", parallax x", parallaxScale, ", ao x", aoScale, ")",
                   missing.empty() ? std::string() : concat("; unreadable:", missing)));
}

void VulkanScene::destroyPbrMaps()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    const auto destroy = [&](GpuTexture& texture) {
        if (texture.view != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, texture.view, nullptr);
        }
        if (texture.image != VK_NULL_HANDLE) {
            vkDestroyImage(device_, texture.image, nullptr);
        }
        if (texture.memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_, texture.memory, nullptr);
        }
        texture = GpuTexture{};
    };
    const auto destroyMaps = [&](PbrMaps& maps) {
        if (maps.entityView != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, maps.entityView, nullptr);
        }
        destroy(maps.normalHeight);
        destroy(maps.surface);
        maps = PbrMaps{};
    };
    for (PbrMaps& maps : pbr_) {
        destroyMaps(maps);
    }
    pbr_.clear();
    destroyMaps(pbrFlat_);
    if (pbrPool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, pbrPool_, nullptr);
        pbrPool_ = VK_NULL_HANDLE;
    }
    for (VkSampler& sampler : pbrSamplers_) {
        if (sampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, sampler, nullptr);
            sampler = VK_NULL_HANDLE;
        }
    }
}

bool VulkanScene::addTexture(const kotor::Texture& source, bool lightmap, GpuTexture& texture, std::string& error)
{
    // Remaster S16-01: the user's high-resolution copy of a shipped texture, same material contract.
    kotor::Texture replaced;
    bool hires = textureCache_ != nullptr && textureCache_->replacement(source, replaced);
    if (hires) {
        // VRAM cap: the scene's replacements together stay under kHiresVramCap and inside the device's VRAM
        // budget (a folder of 8K textures would otherwise take many GB). Past it the shipped texture is kept.
        const VkDeviceSize bytes = static_cast<VkDeviceSize>(replaced.image.width) * replaced.image.height * 4u * 4u / 3u;
        if (hiresBytes_ + bytes > kHiresVramCap
            || !vramAllows(physicalDevice_, bytes, "a high-resolution texture", 0.7)) {
            if (!hiresCapLogged_) {
                hiresCapLogged_ = true;
                logWarn(concat("hires textures: VRAM cap reached (", hiresBytes_ / (1024u * 1024u), " MiB of ",
                               kHiresVramCap / (1024u * 1024u), " MiB, or the VRAM budget): ", source.name,
                               " and the scene's later replacements keep the shipped textures"));
            }
            hires = false;
        } else {
            hiresBytes_ += bytes;
        }
    }
    if (!createTexture(hires ? replaced : source, texture, error)) {
        return false;
    }
    VkDescriptorSetAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    allocate.descriptorPool = descriptorPool_;
    allocate.descriptorSetCount = 1;
    allocate.pSetLayouts = &descriptorSetLayout_;
    if (vkAllocateDescriptorSets(device_, &allocate, &texture.descriptor) != VK_SUCCESS) {
        error = "vkAllocateDescriptorSets failed";
        return false;
    }
    VkDescriptorImageInfo imageInfo{};
    imageInfo.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    imageInfo.imageView = texture.view;
    texture.wrap = static_cast<std::uint8_t>(source.clamp & 3u);
    texture.lightmap = lightmap;
    imageInfo.sampler = textureSampler(texture); // the remaster's world sampler, or Classic's
    texture.sampler = imageInfo.sampler;
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = texture.descriptor;
    write.dstBinding = 0;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    write.pImageInfo = &imageInfo;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    return true;
}

VkSampler VulkanScene::textureSampler(const GpuTexture& texture) const
{
    const std::uint8_t wrap = static_cast<std::uint8_t>(texture.wrap & 3u);
    if (!texture.lightmap && worldSamplers_[wrap] != VK_NULL_HANDLE) {
        return worldSamplers_[wrap];
    }
    return wrap == 3 ? sampler_ : wrapSamplers_[wrap];
}

void VulkanScene::destroyWorldSamplers()
{
    for (VkSampler& worldSampler : worldSamplers_) {
        if (worldSampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, worldSampler, nullptr);
            worldSampler = VK_NULL_HANDLE;
        }
    }
}

void VulkanScene::setWorldSampling(int anisotropy, float lodBias)
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    const float level = std::clamp(static_cast<float>(anisotropy), 1.0f, maxAnisotropy_);
    const bool want = level > 1.0f || lodBias != 0.0f;
    if (level == anisotropy_ && lodBias == lodBias_ && want == (worldSamplers_[0] != VK_NULL_HANDLE)) {
        return;
    }
    destroyWorldSamplers();
    anisotropy_ = 1.0f;
    lodBias_ = 0.0f;
    if (want) {
        // The Classic wrap samplers' state, with the remaster's anisotropy and bias on top.
        VkSamplerCreateInfo samplerInfo{};
        samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
        samplerInfo.magFilter = VK_FILTER_LINEAR;
        samplerInfo.minFilter = VK_FILTER_LINEAR;
        samplerInfo.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
        samplerInfo.anisotropyEnable = level > 1.0f ? VK_TRUE : VK_FALSE;
        samplerInfo.maxAnisotropy = level;
        samplerInfo.mipLodBias = lodBias;
        samplerInfo.borderColor = VK_BORDER_COLOR_INT_OPAQUE_BLACK;
        samplerInfo.mipmapMode = VK_SAMPLER_MIPMAP_MODE_LINEAR;
        samplerInfo.maxLod = VK_LOD_CLAMP_NONE;
        bool made = true;
        for (int flags = 0; flags < 4 && made; ++flags) {
            samplerInfo.addressModeU = (flags & 1) != 0 ? VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE
                                                         : VK_SAMPLER_ADDRESS_MODE_REPEAT;
            samplerInfo.addressModeV = (flags & 2) != 0 ? VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE
                                                         : VK_SAMPLER_ADDRESS_MODE_REPEAT;
            made = vkCreateSampler(device_, &samplerInfo, nullptr, &worldSamplers_[flags]) == VK_SUCCESS;
        }
        if (made) {
            anisotropy_ = level;
            lodBias_ = lodBias;
        } else {
            destroyWorldSamplers();
            logWarn("Remaster world samplers failed: Classic texture sampling kept");
        }
    }
    // The descriptors already written hold the old samplers.
    for (GpuTexture& texture : textures_) {
        if (texture.descriptor == VK_NULL_HANDLE) {
            continue;
        }
        const VkSampler sampler = textureSampler(texture);
        if (sampler == texture.sampler) {
            continue;
        }
        texture.sampler = sampler;
        VkDescriptorImageInfo imageInfo{};
        imageInfo.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        imageInfo.imageView = texture.view;
        imageInfo.sampler = sampler;
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = texture.descriptor;
        write.dstBinding = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &imageInfo;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    }
    if (rt_ != nullptr && !textures_.empty()) {
        syncRayTracingTextures();
    }
}

bool VulkanScene::syncMeshes(const kotor::Scene& scene, std::string& error)
{
    if (scene_ != &scene || meshes_.empty() || textures_.empty() || textures_.size() - 1u > scene.textures.size()
        || scene.textures.size() + 1u > textureCapacity_
        || meshes_.front().vertexBytes != scene.vertices.size() * sizeof(kotor::SceneVertex)) {
        return upload(scene, error);
    }
    const std::size_t knownTextures = textures_.size() - 1u;
    const std::vector<bool> lightmaps =
        knownTextures < scene.textures.size() ? lightmapOnlyTextures(scene) : std::vector<bool>{};
    for (std::size_t i = knownTextures; i < scene.textures.size(); ++i) {
        GpuTexture texture;
        if (!addTexture(scene.textures[i], i < lightmaps.size() && lightmaps[i], texture, error)) {
            return false;
        }
        // The white stand-in stays last.
        textures_.insert(textures_.end() - 1, texture);
    }
    if (knownTextures != scene.textures.size()) {
        updateWaterLayout(scene);
    }
    std::unordered_map<std::uint64_t, std::size_t> held;
    held.reserve(meshes_.size());
    for (std::size_t i = 1; i < meshes_.size(); ++i) {
        held.emplace(meshes_[i].uid, i);
    }
    std::vector<GpuMesh> next;
    next.reserve(scene.entityMeshes.size() + 1u);
    next.push_back(std::move(meshes_.front()));
    meshes_.front() = GpuMesh{};
    std::size_t reused = 0;
    for (const kotor::EntityMesh& entityMesh : scene.entityMeshes) {
        const auto found = held.find(entityMesh.uid);
        if (found != held.end() && meshes_[found->second].uid == entityMesh.uid
            && meshes_[found->second].vertexBytes == entityMesh.vertices.size() * sizeof(kotor::SceneVertex)
            && meshes_[found->second].indexCount == entityMesh.indices.size()) {
            next.push_back(std::move(meshes_[found->second]));
            meshes_[found->second] = GpuMesh{};
            next.back().batches = entityMesh.batches;
            filterWaterBatches(next.back().batches);
            next.back().entity = entityMesh.entity;
            ++reused;
        } else {
            next.push_back(uploadMesh(entityMesh.vertices, entityMesh.indices, entityMesh.batches,
                                      entityMesh.entity, error));
            next.back().uid = entityMesh.uid;
            next.back().indexCount = entityMesh.indices.size();
        }
        next.back().visible = entityMesh.visible;
        next.back().fx = entityMesh.fx;
    }
    for (GpuMesh& mesh : meshes_) {
        destroyMesh(mesh);
    }
    meshes_ = std::move(next);
    logInfo(concat("scene sync: meshes reused ", reused, " uploaded ", scene.entityMeshes.size() - reused,
                   " textures uploaded ", scene.textures.size() - knownTextures));
    if (rt_ != nullptr) {
        syncRayTracingTextures();
    }
    if (knownTextures != scene.textures.size()) {
        writeSurfaceTable(scene);
    }
    return true;
}

bool VulkanScene::createDepth(std::string& error)
{
    destroyDepth();
    if (extent_.width == 0 || extent_.height == 0) {
        return true;
    }
    VkImageCreateInfo imageInfo{};
    imageInfo.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    imageInfo.imageType = VK_IMAGE_TYPE_2D;
    imageInfo.extent = {extent_.width, extent_.height, 1};
    imageInfo.mipLevels = 1;
    imageInfo.arrayLayers = 1;
    imageInfo.format = depthFormat_;
    imageInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
    imageInfo.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    // Transfer source for the stencil probe (recordShadowProbe). The remaster frame also samples it.
    imageInfo.usage = VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
        | (depthSampled_ ? VK_IMAGE_USAGE_SAMPLED_BIT : 0u);
    imageInfo.samples = VK_SAMPLE_COUNT_1_BIT;
    imageInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    depthImageInfo_ = imageInfo;
    depthImageInfo_.pNext = nullptr;
    if (vkCreateImage(device_, &imageInfo, nullptr, &depthImage_) != VK_SUCCESS) {
        error = "vkCreateImage(depth) failed";
        return false;
    }
    VkMemoryRequirements requirements{};
    vkGetImageMemoryRequirements(device_, depthImage_, &requirements);
    VkMemoryAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    allocate.allocationSize = requirements.size;
    allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    vkAllocateMemory(device_, &allocate, nullptr, &depthMemory_);
    vkBindImageMemory(device_, depthImage_, depthMemory_, 0);
    VkImageViewCreateInfo viewInfo{};
    viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    viewInfo.image = depthImage_;
    viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
    viewInfo.format = depthFormat_;
    viewInfo.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
    if (vkCreateImageView(device_, &viewInfo, nullptr, &depthView_) != VK_SUCCESS) {
        error = "vkCreateImageView(depth) failed";
        return false;
    }
    // The remaster frame (depth sampled) takes its anti-aliasing from the upscaler: no MSAA targets there.
    if (msaaSamples_ != VK_SAMPLE_COUNT_1_BIT && !depthSampled_ && !createMsaaTargets(error)) {
        logWarn(concat("Remaster MSAA targets failed, staying single-sample: ", error));
        error.clear();
        destroyMsaaTargets();
    }
    if (depthSampled_) {
        viewInfo.subresourceRange.aspectMask = VK_IMAGE_ASPECT_DEPTH_BIT;
        if (vkCreateImageView(device_, &viewInfo, nullptr, &depthSampleView_) != VK_SUCCESS) {
            error = "vkCreateImageView(depth sample) failed";
            return false;
        }
    }
    return true;
}

// Remaster MSAA: colour and depth/stencil at msaaSamples_, resolved at the end of the world pass
// into the swapchain image and depthImage_ (sample zero), which every later pass keeps using.
bool VulkanScene::createMsaaTargets(std::string& error)
{
    destroyMsaaTargets();
    const auto make = [&](MsaaTarget& target, VkFormat format, VkImageUsageFlags usage, VkImageAspectFlags aspect) {
        VkImageCreateInfo imageInfo{};
        imageInfo.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
        imageInfo.imageType = VK_IMAGE_TYPE_2D;
        imageInfo.extent = {extent_.width, extent_.height, 1};
        imageInfo.mipLevels = 1;
        imageInfo.arrayLayers = 1;
        imageInfo.format = format;
        imageInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
        imageInfo.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        imageInfo.usage = usage | VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT;
        imageInfo.samples = msaaSamples_;
        imageInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        if (vkCreateImage(device_, &imageInfo, nullptr, &target.image) != VK_SUCCESS) {
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetImageMemoryRequirements(device_, target.image, &requirements);
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        if (vkAllocateMemory(device_, &allocate, nullptr, &target.memory) != VK_SUCCESS) {
            return false;
        }
        vkBindImageMemory(device_, target.image, target.memory, 0);
        VkImageViewCreateInfo viewInfo{};
        viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
        viewInfo.image = target.image;
        viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
        viewInfo.format = format;
        viewInfo.subresourceRange = {aspect, 0, 1, 0, 1};
        return vkCreateImageView(device_, &viewInfo, nullptr, &target.view) == VK_SUCCESS;
    };
    if (!make(msaaColor_, colorFormat_, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_IMAGE_ASPECT_COLOR_BIT)
        || !make(msaaDepth_, depthFormat_, VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT,
                 VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT)) {
        error = "multisampled image creation failed";
        return false;
    }
    return true;
}

void VulkanScene::destroyMsaaTargets()
{
    for (MsaaTarget* target : {&msaaColor_, &msaaDepth_}) {
        if (target->view != VK_NULL_HANDLE) {
            vkDestroyImageView(device_, target->view, nullptr);
        }
        if (target->image != VK_NULL_HANDLE) {
            vkDestroyImage(device_, target->image, nullptr);
        }
        if (target->memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_, target->memory, nullptr);
        }
        *target = MsaaTarget{};
    }
}

void VulkanScene::destroyDepth()
{
    destroyMsaaTargets();
    if (depthSampleView_ != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, depthSampleView_, nullptr);
        depthSampleView_ = VK_NULL_HANDLE;
    }
    if (depthView_ != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, depthView_, nullptr);
        depthView_ = VK_NULL_HANDLE;
    }
    if (depthImage_ != VK_NULL_HANDLE) {
        vkDestroyImage(device_, depthImage_, nullptr);
        depthImage_ = VK_NULL_HANDLE;
    }
    if (depthMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, depthMemory_, nullptr);
        depthMemory_ = VK_NULL_HANDLE;
    }
}

void VulkanScene::resize(VkExtent2D extent, std::string& error)
{
    // The post passes remake their frame copy right after this (idle device), and the new view's handle can
    // equal the destroyed one: the distortion set is rewritten on its next use instead of trusting the handle
    // (a stale descriptor would sample a freed image).
    distortView_ = VK_NULL_HANDLE;
    saberDepthView_ = VK_NULL_HANDLE;
    if (rt_ != nullptr) {
        rt_->resize(extent);
    }
    if (extent.width == extent_.width && extent.height == extent_.height && depthView_ != VK_NULL_HANDLE
        && (depthSampleView_ != VK_NULL_HANDLE) == depthSampled_) {
        return;
    }
    extent_ = extent;
    createDepth(error);
}

void VulkanScene::prepareDepth(VkCommandBuffer commandBuffer)
{
    if (depthImage_ == VK_NULL_HANDLE) {
        return;
    }
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    barrier.newLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = depthImage_;
    barrier.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
    // One depth image serves both frames in flight: the previous frame's depth tests, its MSAA resolve and its
    // shader reads (post effects, FSR, frame generation) finish before this frame discards the contents.
    const VkPipelineStageFlags previousUse = VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT
        | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT
        | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
    barrier.srcAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
    VkPipelineStageFlags dstStage = VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT;
    if (msaaReady()) {
        // The resolve writes depthImage_ from the colour-output stage (its first writer under MSAA).
        barrier.srcAccessMask |= VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        barrier.dstAccessMask |= VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        dstStage |= VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    }
    vkCmdPipelineBarrier(commandBuffer, previousUse, dstStage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
    if (msaaReady()) {
        barrier.srcAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
        barrier.dstAccessMask = VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
        barrier.image = msaaDepth_.image;
        vkCmdPipelineBarrier(commandBuffer,
                             VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                             VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT, 0, 0, nullptr, 0, nullptr, 1, &barrier);
        VkImageMemoryBarrier colour = barrier;
        colour.image = msaaColor_.image;
        colour.newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        colour.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        colour.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        colour.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                             VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0, nullptr, 0, nullptr, 1, &colour);
    }
}

namespace {
// The column-major model matrix as three rows: its last row is always 0 0 0 1.
void setModelRows(float* rows, const float* m)
{
    for (int row = 0; row < 3; ++row) {
        for (int column = 0; column < 4; ++column) {
            rows[row * 4 + column] = m[column * 4 + row];
        }
    }
}
} // namespace

void VulkanScene::drawBatch(VkCommandBuffer commandBuffer, const kotor::TextureBatch& batch, PushConstants& push,
                            const kotor::SampledLight& light, bool indexed)
{
    if (batch.texture + 1u >= textures_.size() || batch.indexCount == 0) {
        return;
    }
    if (motion_ != nullptr && hiddenRooms_ != nullptr && batch.room >= 0 && !batch.referenceModel
        && static_cast<std::size_t>(batch.room) < hiddenRooms_->size() && (*hiddenRooms_)[static_cast<std::size_t>(batch.room)] != 0u) {
        // A sky room the remaster's procedural sky replaces (setHiddenRooms). Not the creature its reference node flies
        // (danm14aa m14aa_01f's brith): Classic shows it crossing the sky, so the remaster keeps it.
        return;
    }
    // The G-buffer holds the surfaces the composite lands on: everything that writes depth except the
    // additive glows (retail blends most default-state surfaces, walls and characters included).
    const bool layer = phase_ == Phase::GBuffer || phase_ == Phase::Mirror;
    if (layer && (batch.blend == kotor::BlendMode::Additive || !batch.writeDepth)) {
        return;
    }
    // The mirror layer holds the environment-mapped surfaces only (drawBatch's envmap below).
    if (phase_ == Phase::Mirror && !(batch.envmap < textures_.size() - 1u && batch.envMask)) {
        return;
    }
    const kotor::SampledLight used = kotor::materialLight(batch, batch.bakedLight ? batch.baked : light);
    push.ambient[0] = used.ambient.x; push.ambient[1] = used.ambient.y; push.ambient[2] = used.ambient.z;
    for (std::size_t i = 0; i < used.lights.size(); ++i) {
        const kotor::SampledLight::Light& one = used.lights[i];
        push.lightPositions[i * 4u] = one.position.x;
        push.lightPositions[i * 4u + 1u] = one.position.y;
        push.lightPositions[i * 4u + 2u] = one.position.z;
        push.lightPositions[i * 4u + 3u] = one.quadratic;
        const auto byte = [](float value) {
            return static_cast<std::uint32_t>(std::clamp(value * 0.25f, 0.0f, 1.0f) * 255.0f + 0.5f);
        };
        push.lightColours[i] = byte(one.colour.x) | (byte(one.colour.y) << 8u) | (byte(one.colour.z) << 16u);
    }
    const kotor::BatchUv uv = kotor::batchUvAt(batch, scene_ != nullptr ? scene_->clock : 0.0f);
    push.uv[0] = uv.scaleU; push.uv[1] = uv.scaleV; push.uv[2] = uv.offsetU; push.uv[3] = uv.offsetV;
    const std::size_t realTextures = textures_.size() - 1u;
    const bool lightmap = batch.lightmap < realTextures;
    const bool envmap = batch.envmap < realTextures && batch.envMask;
    const bool bump = batch.bumpmap < realTextures;
    push.lightColours[3] = 0u;
    if (bump) {
        const kotor::BumpCell cell = kotor::bumpCellAt(batch, scene_ != nullptr ? scene_->clock : 0.0f);
        // The counts come from the texture's TXI: 1..31 for the 5-bit fields (0 would divide by zero in the
        // shader, larger values spill into the next field), the cell inside them.
        const auto field = [](int value, int low, int high) {
            return static_cast<std::uint32_t>(std::clamp(value, low, high));
        };
        const int cellsX = std::clamp(static_cast<int>(batch.bumpCycleX), 1, 31);
        const int cellsY = std::clamp(static_cast<int>(batch.bumpCycleY), 1, 31);
        push.lightColours[3] = field(cellsX, 1, 31) | (field(cellsY, 1, 31) << 5u)
            | (field(static_cast<int>(cell.x), 0, cellsX - 1) << 10u)
            | (field(static_cast<int>(cell.y), 0, cellsY - 1) << 15u)
            | (static_cast<std::uint32_t>(std::clamp(batch.bumpSpecular, 0.0f, 1.0f) * 255.0f + 0.5f) << 20u);
    }
    push.params[0] = kotor::batchAlphaRef(batch, {push.eye[0], push.eye[1], push.eye[2]});
    push.params[1] = lightmap ? 1.0f : 0.0f;
    push.params[2] = !envmap ? 0.0f : batch.envOnlyAlpha >= 0.0f ? 2.0f + batch.envOnlyAlpha : batch.envReflectionUnlit ? 1.25f : 1.0f;
    push.params[3] = kotor::batchShadeMode(batch);
    const kotor::Vec3 fog = kotor::batchFogColour(batch, fogColor_);
    push.fogColor[0] = fog.x; push.fogColor[1] = fog.y; push.fogColor[2] = fog.z;
    const float fogOnForFrame = push.fogColor[3];
    if (batch.noFog) {
        push.fogColor[3] = 0.0f;
    }
    // Remaster relight (lane relight): scene_relight.frag lights the batch live. With the ray tracing scene
    // pipelines (--rt-shadows / --rt-reflections) the relit batches stay relit (their key light has its own shadows,
    // their GI comes in scene_relight.frag) and the rest (unlit, the sky, creatures with "creatures": false) take the
    // ray tracing pipelines. The materials debug view draws every batch on the remaster pipelines (it needs motion.w
    // as the texture index).
    const bool rtAvailable = motion_ != nullptr && !layer && rtPrepared_ && rtPipelines_.opaque != VK_NULL_HANDLE;
    const bool relightOn = motion_ != nullptr && !layer && relightSet_ != VK_NULL_HANDLE
        && relightPipelines_.opaque != VK_NULL_HANDLE && !msaaActive_ && !surfaceDebug_;
    const float relitMaterial = relightOn ? relightMaterial(batch) : 0.0f;
    const bool relitPass = relightOn && (!rtAvailable || relitMaterial < 0.0f);
    if (motion_ != nullptr) {
        // Remaster: the reactive class of this batch (scene.frag writeRemasterTargets).
        push.viewProjection[13] = batch.blend == kotor::BlendMode::Additive ? 2.0f
            : batch.blend == kotor::BlendMode::Alpha ? 1.0f : 0.0f;
        // motion.w: the batch's surface material record (its scene texture index, surface_material.glsl), or in a
        // relit pass a negative relight material (relightMaterial; lanes materials + relight share the slot).
        push.viewProjection[15] = relitPass ? relitMaterial : static_cast<float>(batch.texture);
        if (relitPass && relitMaterial < 0.0f && batch.room < 0) {
            // A relit creature, door or placeable: scene.frag adds retail's object light (the ambient and the three
            // lights above) as a fill under the relight (relightObjectFill). Bit 31, above the bump fields.
            push.lightColours[3] |= 0x80000000u;
            if (relitGlass(batch)) {
                push.lightColours[3] |= 0x40000000u; // scene.frag kRelitGlassBit
            }
        }
        if (phase_ == Phase::GBuffer && batch.maxDistance > 0.0f) {
            // gbuffer.frag: a grass card, which the rays do not see (not in the BLAS), takes no traced AO: its
            // hemisphere half in the ground darkened every blade.
            push.viewProjection[15] = -1.0f;
        }
    }
    if (particleVfxDraw_ && particleSettings_ != nullptr && scene_ != nullptr) {
        // Lane vfx (shaders/vfx_particle.frag): the sprite's look, in the light slots a particle never uses.
        const std::string_view name = batch.texture < scene_->textures.size()
            ? std::string_view(scene_->textures[batch.texture].name) : std::string_view();
        kotor::ParticleLook look = kotor::particleLook(name, batch.blend);
        if (batch.vfxKind != 0u) {
            // An ambient effect (kotor::appendAmbientParticles): its shape comes from the shader, not a texture.
            look = {};
            look.kind = static_cast<kotor::ParticleKind>(batch.vfxKind);
            look.lit = false; // sand and dust in full sun: the shader brightens them by the sun share
            look.emissive = batch.blend == kotor::BlendMode::Additive;
        }
        const kotor::ParticleVfxSettings& vfx = *particleSettings_;
        push.lightPositions[0] = static_cast<float>(look.kind);
        push.lightPositions[1] = look.lit ? vfx.lit : 0.0f;
        push.lightPositions[2] = look.emissive || batch.blend == kotor::BlendMode::Additive ? vfx.emissive : 1.0f;
        push.lightPositions[3] = look.billow ? vfx.motion : 0.0f;
        push.lightPositions[4] = vfx.soft;
        push.lightPositions[5] = vfx.backlight;
        push.lightPositions[6] = 0.0f;
        push.lightPositions[7] = 0.0f;
    }
    // Lane saber: a lightsaber blade's planes in the main remaster view are replaced by its volume (drawSaberBlades,
    // after the blended batches): keep the rows this draw would place it with, draw nothing.
    if (motion_ != nullptr && !layer && mainView_ && drawingMesh_ != nullptr && energy_.additive != VK_NULL_HANDLE
        && saberBlade(batch)) {
        std::array<float, 12>& rows = saberModelRows_[drawingMesh_->uid];
        std::memcpy(rows.data(), push.modelRows, sizeof(push.modelRows));
        push.fogColor[3] = fogOnForFrame;
        return;
    }
    // Lane holo: a hologram or force field of a scene with a "scifi" block draws on its own pipeline.
    if (motion_ != nullptr && !layer && !energyKinds_.empty() && drawEnergyBatch(commandBuffer, batch, push, indexed, false)) {
        push.fogColor[3] = fogOnForFrame;
        return;
    }
    vkCmdPushConstants(commandBuffer, activeLayout(), VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT,
                       0, sizeof(push), &push);
    push.fogColor[3] = fogOnForFrame;
    VkPipeline activePipeline = pipeline_;
    // Remaster ray tracing: the G-buffer prepass, or the scene pipelines with the ray tracing fragment
    // shader (same layout for sets 0-4 and the push block, set 5 bound below).
    const bool rtScene = rtAvailable && !relitPass;
    if (motion_ != nullptr && layer) {
        activePipeline = phase_ == Phase::Mirror ? rt_->mirrorPipeline() : rt_->gbufferPipeline();
    } else if (rtScene) {
        activePipeline = batch.blend == kotor::BlendMode::Additive ? rtPipelines_.additive
            : batch.blend == kotor::BlendMode::Alpha ? rtPipelines_.alpha : rtPipelines_.opaque;
    } else if (relitPass) {
        activePipeline = batch.blend == kotor::BlendMode::Additive ? relightPipelines_.additive
            : batch.blend == kotor::BlendMode::Alpha ? relightPipelines_.alpha : relightPipelines_.opaque;
    } else if (motion_ != nullptr) {
        activePipeline = batch.blend == kotor::BlendMode::Additive ? remaster_.additive
            : batch.blend == kotor::BlendMode::Alpha ? remaster_.alpha : remaster_.opaque;
    } else if (batch.blend == kotor::BlendMode::Additive && additivePipeline_ != VK_NULL_HANDLE) {
        activePipeline = additivePipeline_;
    } else if (batch.blend == kotor::BlendMode::Alpha && alphaPipeline_ != VK_NULL_HANDLE) {
        activePipeline = alphaPipeline_;
    }
    if (msaaActive_) {
        activePipeline = batch.blend == kotor::BlendMode::Additive ? msaa_.additive
            : batch.blend == kotor::BlendMode::Alpha                ? msaa_.alpha
                                                                    : msaa_.opaque;
    }
    const bool particlePass = particleVfxDraw_ && particlePipelines_.opaque != VK_NULL_HANDLE && !msaaActive_;
    if (particlePass) {
        activePipeline = batch.blend == kotor::BlendMode::Additive ? particlePipelines_.additive
            : batch.blend == kotor::BlendMode::Alpha ? particlePipelines_.alpha : particlePipelines_.opaque;
    }
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, activePipeline);
    vkCmdSetCullMode(commandBuffer, batch.twoSided ? VK_CULL_MODE_NONE : VK_CULL_MODE_BACK_BIT);
    vkCmdSetDepthWriteEnable(commandBuffer, batch.writeDepth ? VK_TRUE : VK_FALSE);
    vkCmdSetDepthTestEnable(commandBuffer, batch.depthTest ? VK_TRUE : VK_FALSE);
    const VkDescriptorSet white = textures_.back().descriptor;
    const VkDescriptorSet sets[4] = {textures_[batch.texture].descriptor,
                                     lightmap ? textures_[batch.lightmap].descriptor : white,
                                     envmap ? textures_[batch.envmap].descriptor : white,
                                     bump ? textures_[batch.bumpmap].descriptor : white};
    vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, activeLayout(), 0, 4, sets, 0, nullptr);
    // Lane pbr: the texture's material maps on sets 6 and 7 (the flat pair without maps); entities (batch.room < 0)
    // read no parallax depth. The relit pass shades with them; the ray tracing scene pipelines and the G-buffer /
    // mirror layer read their roughness (a rougher surface reflects less: scene_rt.frag, rt_reflections.comp).
    const PbrMaps& maps = batch.texture < pbr_.size() && pbr_[batch.texture].present ? pbr_[batch.texture] : pbrFlat_;
    const VkDescriptorSet pbrSets[2] = {maps.normalHeight.descriptor,
                                        batch.room < 0 ? maps.entityDescriptor : maps.surface.descriptor};
    const bool pbrBound = pbrSets[0] != VK_NULL_HANDLE && pbrSets[1] != VK_NULL_HANDLE;
    if (rtScene && !particlePass) {
        const VkDescriptorSet rtSet = rt_->sceneSet();
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, rtLayout_, 5, 1, &rtSet, 0, nullptr);
        if (pbrBound) {
            vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, rtLayout_, 6, 2, pbrSets, 0, nullptr);
        }
    }
    if (motion_ != nullptr && layer && pbrBound && gbufferLayout_ != VK_NULL_HANDLE) {
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, gbufferLayout_, 6, 2, pbrSets, 0,
                                nullptr);
    }
    if (relitPass && !rtScene && !particlePass) {
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, relightLayout_, 5, 1, &relightSet_, 0,
                                nullptr);
        if (pbrBound) {
            vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, relightLayout_, 6, 2, pbrSets, 0,
                                    nullptr);
        }
    }
    if (particlePass) {
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, particleLayout_, 5, 1, &particleSet_, 0,
                                nullptr);
    }
    // Lane nature: the first instance carries the nature key (scene_nature.vert); 0 everywhere else.
    const std::uint32_t firstInstance = motion_ != nullptr ? natureKey_ : 0u;
    if (indexed) {
        const std::uint32_t count = natureIndices_ != 0u ? natureIndices_ : batch.indexCount;
        vkCmdDrawIndexed(commandBuffer, count, 1, batch.firstIndex, 0, firstInstance);
    } else {
        vkCmdDraw(commandBuffer, batch.indexCount, 1, batch.firstIndex, firstInstance);
    }
    // Lane holo: a screen of a scene with a "scifi" block takes its overlay over what was just drawn.
    if (motion_ != nullptr && !layer && !energyKinds_.empty()) {
        drawEnergyBatch(commandBuffer, batch, push, indexed, true);
    }
}

std::size_t VulkanScene::recordMeshes(VkCommandBuffer commandBuffer, const SceneCamera& camera, float aspect,
                                      const PreviewView* view)
{
    mainView_ = view == nullptr;
    Mat4 projection = perspective(camera.fovYDegrees, aspect, camera.nearClip, camera.farClip);
    // The 3D pass uses the GL Y-up convention. Vulkan's viewport is Y-down,
    // so flip the projection's Y row before the view multiply; ImGui already
    // has its own Vulkan-aware projection and stays upright.
    projection.m[5] = -projection.m[5];
    Mat4 viewProjection = multiply(projection, lookAt(camera.eye, camera.forward, camera.up));
    PushConstants push;
    if (motion_ != nullptr && view == nullptr) {
        // Remaster: the matrices come from the frame block (set 4); the shadows take the jittered one.
        std::memcpy(viewProjection.m, motion_->viewProjection, sizeof(viewProjection.m));
        const VkDescriptorSet frameSet = frameSet_;
        const std::uint32_t dynamicOffset = static_cast<std::uint32_t>(frameStride_ * motionSlot_);
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, remasterLayout_, 4, 1, &frameSet, 1,
                                &dynamicOffset);
    } else {
        std::memcpy(push.viewProjection, viewProjection.m, sizeof(push.viewProjection));
    }
    push.ambient[3] = fogFar_;
    push.fogColor[3] = fogOn_ && view == nullptr ? 1.0f : 0.0f;
    push.eye[0] = camera.eye.x; push.eye[1] = camera.eye.y; push.eye[2] = camera.eye.z; push.eye[3] = fogNear_;
    // Solid surfaces first, then everything that blends, far to near (see GlScene::drawMeshes).
    // The ray tracing phases (Phase) run the two halves apart; Phase::All is the single pass.
    using Pending = PendingBlend;
    std::vector<Pending> localBlended;
    std::vector<Pending>& blended = view == nullptr ? blended_ : localBlended;
    // Room objects (reference models, "<model>a" parts) solid enough to draw in place: after the shadows.
    std::vector<const kotor::TextureBatch*> roomObjects;
    std::size_t drawnMeshes = 0;
    const std::vector<std::uint8_t>* rooms = scene_ != nullptr && view == nullptr && !scene_->visibleRooms.empty()
        ? &scene_->visibleRooms : nullptr;
    const bool blendedOnly = phase_ == Phase::Blended || phase_ == Phase::BlendedAdditive;
    if (!blendedOnly) {
        blended.clear();
    }
    // Lane perf: view culling of the remaster's main view (and its G-buffer and mirror layers, which share its jittered
    // matrix, so every layer drops the same batches). Classic never culls: it stays byte for byte as it was.
    const CullFrustum frustum = viewCulling_ && motion_ != nullptr && view == nullptr
        ? CullFrustum(motion_->viewProjection) : CullFrustum{};
    std::size_t culledBatches = 0;
    std::size_t culledMeshes = 0;
    std::size_t keptBatches = 0;
    const std::span<GpuMesh> meshList = blendedOnly ? std::span<GpuMesh>{} : std::span<GpuMesh>(meshes_);
    for (GpuMesh& mesh : meshList) {
        if (!mesh.visible || mesh.vertexBuffer == VK_NULL_HANDLE || mesh.indexBuffer == VK_NULL_HANDLE) {
            continue;
        }
        // ProgFX 1800: a flashing model leaves the normal buckets (ManageSceneBSP 0046ea32).
        if (view == nullptr && distorted(mesh)) {
            continue;
        }
        std::array<float, 16> model = {1.0f, 0.0f, 0.0f, 0.0f,
                                       0.0f, 1.0f, 0.0f, 0.0f,
                                       0.0f, 0.0f, 1.0f, 0.0f,
                                       0.0f, 0.0f, 0.0f, 1.0f};
        kotor::SampledLight light;
        kotor::Vec3 meshCenter{};
        if (mesh.entity == UINT32_MAX) {
            if (view != nullptr && !view->drawStatic) {
                continue;
            }
            if (scene_ != nullptr) {
                light = kotor::sampleSceneLight(*scene_, camera.eye);
            }
        } else {
            if (view != nullptr
                && std::find(view->entities.begin(), view->entities.end(), mesh.entity) == view->entities.end()) {
                continue;
            }
            if (scene_ != nullptr && mesh.entity < scene_->entities.size()) {
                const kotor::Entity& entity = scene_->entities[mesh.entity];
                if (entity.dead && !entity.corpse()) {
                    continue;
                }
                const float c = std::cos(entity.drawBearing());
                const float s = std::sin(entity.drawBearing());
                model[0] = c;  model[1] = s;
                model[4] = -s; model[5] = c;
                model[12] = entity.position.x;
                model[13] = entity.position.y;
                model[14] = entity.position.z;
                meshCenter = entity.position + entity.lightOffset;
                light = kotor::objectSceneLight(*scene_, mesh.entity, meshCenter);
            }
        }
        const bool roomMesh = &mesh == &meshes_.front();
        if (frustum.active() && !roomMesh && !frustum.visible(mesh.meshBox, model.data())) {
            settleMotion(mesh, model.data());
            ++culledMeshes;
            continue;
        }
        setModelRows(push.modelRows, model.data());
        bindMeshVertices(commandBuffer, mesh, push, model.data());
        vkCmdBindIndexBuffer(commandBuffer, mesh.indexBuffer, 0, VK_INDEX_TYPE_UINT32);
        drawingMesh_ = &mesh;
        for (const kotor::TextureBatch& batch : mesh.batches) {
            if (batch.room >= 0 && rooms != nullptr && static_cast<std::size_t>(batch.room) < rooms->size()
                && (*rooms)[static_cast<std::size_t>(batch.room)] == 0u) {
                continue;
            }
            if (batch.maxDistance > 0.0f && kotor::length(batch.center - camera.eye) > batch.maxDistance) {
                continue;
            }
            if (frustum.active() && roomMesh) {
                const std::size_t b = static_cast<std::size_t>(&batch - mesh.batches.data());
                if (b < mesh.cullBoxes.size() && batch.distort == 0.0f && !frustum.visible(mesh.cullBoxes[b], nullptr)) {
                    ++culledBatches;
                    continue;
                }
                ++keptBatches;
            }
            natureKey_ = view == nullptr ? natureKey(mesh, batch) : 0u;
            if (batch.natureGrass && natureKey_ != 0u) {
                natureIndices_ = natureGrassIndices(batch, camera.eye, viewProjection.m);
                if (natureIndices_ == 0u) {
                    natureKey_ = 0u;
                    continue;
                }
                drawBatch(commandBuffer, batch, push, light, true);
                natureIndices_ = 0u;
                natureKey_ = 0u;
                continue;
            }
            if (natureKey_ != 0u && batch.blend == kotor::BlendMode::Alpha) {
                // Lane nature: swaying foliage draws solid with an alpha cutout, so it writes the depth and the motion
                // vectors of its sway (a blended surface writes neither, and FSR would smear it).
                kotor::TextureBatch solid = batch;
                solid.blend = kotor::BlendMode::Opaque;
                solid.alphaRef = std::max(batch.alphaRef, kNatureCutout);
                drawBatch(commandBuffer, solid, push, light, true);
                natureKey_ = 0u;
                continue;
            }
            if (batch.blend != kotor::BlendMode::Opaque
                && !(view == nullptr && mesh.entity == UINT32_MAX && kotor::drawsWithStaticGeometry(batch))) {
                const kotor::Vec3 center = mesh.entity == UINT32_MAX ? batch.center : meshCenter;
                blended.push_back({&mesh, &batch, model, light, kotor::length(center - camera.eye)});
                continue;
            }
            if (view == nullptr && mesh.entity == UINT32_MAX && batch.roomObject) {
                roomObjects.push_back(&batch);
                continue;
            }
            drawBatch(commandBuffer, batch, push, light, true);
            natureKey_ = 0u;
        }
        natureKey_ = 0u;
        ++drawnMeshes;
        // Scene::Render: RenderStaticGeometry, then RenderShadows, then the dynamic geometry.
        if (view == nullptr && &mesh == &meshes_.front()) {
            // Relight casts real shadows from the key light: retail's stencil shadows would darken them twice.
            if (motion_ == nullptr || relightSet_ == VK_NULL_HANDLE) {
                drawShadows(commandBuffer, camera, viewProjection.m);
            }
            if (!roomObjects.empty()) {
                bindMeshVertices(commandBuffer, mesh, push, model.data());
                vkCmdBindIndexBuffer(commandBuffer, mesh.indexBuffer, 0, VK_INDEX_TYPE_UINT32);
                for (const kotor::TextureBatch* batch : roomObjects) {
                    natureKey_ = natureKey(mesh, *batch);
                    drawBatch(commandBuffer, *batch, push, light, true);
                }
                natureKey_ = 0u;
            }
        }
    }
    if (frustum.active() && (phase_ == Phase::Opaque || phase_ == Phase::All)) {
        gpuProfiler().count("room-batches-drawn", static_cast<double>(keptBatches));
        gpuProfiler().count("room-batches-culled", static_cast<double>(culledBatches));
        gpuProfiler().count("meshes-culled", static_cast<double>(culledMeshes));
    }
    if (phase_ == Phase::Opaque) {
        return drawnMeshes;
    }
    std::stable_sort(blended.begin(), blended.end(), [](const Pending& a, const Pending& b) {
        return kotor::blendedDrawsBefore(*a.batch, a.distance, *b.batch, b.distance);
    });
    for (const Pending& pending : blended) {
        const bool additive = pending.batch->blend == kotor::BlendMode::Additive;
        if ((additive && (phase_ == Phase::Blended || phase_ == Phase::GBuffer || phase_ == Phase::Mirror))
            || (!additive && phase_ == Phase::BlendedAdditive)) {
            continue;
        }
        setModelRows(push.modelRows, pending.model.data());
        bindMeshVertices(commandBuffer, *pending.mesh, push, pending.model.data());
        vkCmdBindIndexBuffer(commandBuffer, pending.mesh->indexBuffer, 0, VK_INDEX_TYPE_UINT32);
        drawingMesh_ = pending.mesh;
        drawBatch(commandBuffer, *pending.batch, push, pending.light, true);
    }
    drawingMesh_ = nullptr;
    if (phase_ == Phase::GBuffer || phase_ == Phase::Mirror || phase_ == Phase::Blended) {
        return drawnMeshes; // the particles go with the additive surfaces, after the composite
    }
    // Lane saber: the lit blades' volumes, with the additive surfaces (remaster main view).
    if (motion_ != nullptr && view == nullptr) {
        drawSaberBlades(commandBuffer, push);
    }
    // Particles: rebuilt per frame into one slice of a host-visible ring.
    if ((view == nullptr || view->drawParticles) && scene_ != nullptr && !scene_->particleMesh.vertices.empty()) {
        constexpr VkDeviceSize kSliceBytes = 8u * 1024u * 1024u;
        constexpr VkDeviceSize kSlices = 4u;
        if (particleBuffer_ == VK_NULL_HANDLE) {
            std::string error;
            if (createBuffer(kSliceBytes * kSlices, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
                             VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                             particleBuffer_, particleMemory_, error)) {
                vkMapMemory(device_, particleMemory_, 0, VK_WHOLE_SIZE, 0, &particleMapped_);
            }
        }
        if (particleMapped_ != nullptr) {
            const VkDeviceSize bytes = std::min<VkDeviceSize>(
                scene_->particleMesh.vertices.size() * sizeof(kotor::SceneVertex), kSliceBytes);
            const VkDeviceSize sliceOffset = kSliceBytes * (particleFrame_++ % kSlices);
            std::memcpy(static_cast<char*>(particleMapped_) + sliceOffset, scene_->particleMesh.vertices.data(),
                        static_cast<std::size_t>(bytes));
            const std::uint32_t available = static_cast<std::uint32_t>(bytes / sizeof(kotor::SceneVertex));
            if (motion_ != nullptr && view == nullptr) {
                // Remaster: binding 1 = each particle's world velocity (Particles.cpp ParticleMesh::velocities);
                // the shader moves it back by the scene time since the last frame.
                constexpr VkDeviceSize kVelocitySliceBytes = kSliceBytes / sizeof(kotor::SceneVertex) * 3u * sizeof(float);
                if (particleVelocityBuffer_ == VK_NULL_HANDLE) {
                    std::string error;
                    if (createBuffer(kVelocitySliceBytes * kSlices, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
                                     VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                                     particleVelocityBuffer_, particleVelocityMemory_, error)) {
                        vkMapMemory(device_, particleVelocityMemory_, 0, VK_WHOLE_SIZE, 0, &particleVelocityMapped_);
                    }
                }
                const VkDeviceSize velocityOffset = kVelocitySliceBytes * ((particleFrame_ - 1u) % kSlices);
                if (particleVelocityMapped_ != nullptr) {
                    auto* out = reinterpret_cast<kotor::Vec3*>(static_cast<char*>(particleVelocityMapped_) + velocityOffset);
                    const std::vector<kotor::Vec3>& velocities = scene_->particleMesh.velocities;
                    for (std::uint32_t i = 0; i < available; ++i) {
                        out[i] = i < velocities.size() && !motion_->cut ? velocities[i] : kotor::Vec3{};
                    }
                }
                const VkBuffer buffers[2] = {particleBuffer_, particleVelocityMapped_ != nullptr ? particleVelocityBuffer_ : particleBuffer_};
                const VkDeviceSize offsets[2] = {sliceOffset, particleVelocityMapped_ != nullptr ? velocityOffset : sliceOffset};
                const VkDeviceSize strides[2] = {sizeof(kotor::SceneVertex), 3u * sizeof(float)};
                vkCmdBindVertexBuffers2(commandBuffer, 0, 2, buffers, offsets, nullptr, strides);
                const float identityRows[12] = {1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f};
                std::memcpy(push.viewProjection, identityRows, sizeof(identityRows));
                push.viewProjection[12] = 1.0f; // binding 1 holds velocities
                push.viewProjection[14] = motionSeconds_;
            } else {
                vkCmdBindVertexBuffers(commandBuffer, 0, 1, &particleBuffer_, &sliceOffset);
            }
            const float identity[16] = {1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f,
                                        0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f};
            setModelRows(push.modelRows, identity);
            const kotor::SampledLight none;
            // Lane vfx: with a particle set this frame, the sprites draw on the particle pipelines with the depth
            // read-only (soft particles); chunk pieces (solid, depth writing) first, as before.
            const bool vfx = particleSet_ != VK_NULL_HANDLE && particlePipelines_.opaque != VK_NULL_HANDLE
                && motion_ != nullptr && view == nullptr && !msaaActive_ && particleHook_;
            bool hooked = false;
            // Without the file's "particles" block only retail's fireflies and water spray take the particle
            // pipelines (kotor::particleVfxForDraw); the other sprites draw as before, ahead of them.
            const bool firefliesOnly = vfx && particleSettings_ != nullptr && particleSettings_->firefliesOnly;
            const auto before = [&](const kotor::TextureBatch& batch) {
                return vfx && (batch.writeDepth || (firefliesOnly && batch.vfxKind < kotor::kVfxRetailFirefly));
            };
            for (const kotor::TextureBatch& batch : scene_->particleMesh.batches) {
                if (batch.firstIndex + batch.indexCount > available || waterHides(batch.texture)) {
                    continue;
                }
                if (before(batch)) {
                    drawBatch(commandBuffer, batch, push, none, false);
                }
            }
            for (const kotor::TextureBatch& batch : scene_->particleMesh.batches) {
                if (batch.firstIndex + batch.indexCount > available || before(batch) || waterHides(batch.texture)) {
                    continue;
                }
                if (vfx && !hooked) {
                    particleHook_(commandBuffer, true);
                    hooked = true;
                }
                particleVfxDraw_ = vfx;
                drawBatch(commandBuffer, batch, push, none, false);
                particleVfxDraw_ = false;
            }
            if (hooked) {
                particleHook_(commandBuffer, false);
            }
        }
    }
    return drawnMeshes;
}

void VulkanScene::draw(VkCommandBuffer commandBuffer, const SceneCamera& camera, VkExtent2D extent)
{
    if (pipeline_ == VK_NULL_HANDLE || meshes_.empty()) {
        return;
    }
    const float aspect = extent.height > 0 ? static_cast<float>(extent.width) / extent.height : 1.0f;
    // The backend opens the multisampled pass whenever msaaReady() (VulkanBackend::recordCommandBuffer).
    msaaActive_ = msaaReady();
    std::size_t drawnMeshes = 0;
    const bool midScene = rt_ != nullptr && rtPrepared_ && motion_ != nullptr && midSceneHook_ && rt_->midSceneReady();
    const bool rtSplit = rt_ != nullptr && rtPrepared_ && motion_ != nullptr && (rt_->traced() || midScene);
    const bool water = motion_ != nullptr && waterOn_ && waterSceneHook_;
    if (rtSplit || water) {
        // AO, GI and the emissive light composite onto every surface that writes depth (the solid and
        // the blended ones), before the additive glows and the particles. Path tracing and caustics
        // (lane rm-pt) run there too.
        phase_ = Phase::Opaque;
        drawnMeshes = recordMeshes(commandBuffer, camera, aspect, nullptr);
        if (midScene) {
            midSceneHook_(commandBuffer);
            rt_->compositeMidScene(commandBuffer, extent);
        }
        phase_ = Phase::Blended;
        recordMeshes(commandBuffer, camera, aspect, nullptr);
        if (rtSplit) {
            rt_->composite(commandBuffer, extent);
        }
        if (water) {
            // Lane water: over every surface that writes depth, under the glows and the particles.
            waterSceneHook_(commandBuffer, rtSplit && rt_->traced());
        }
        phase_ = Phase::BlendedAdditive;
        recordMeshes(commandBuffer, camera, aspect, nullptr);
        phase_ = Phase::All;
    } else {
        drawnMeshes = recordMeshes(commandBuffer, camera, aspect, nullptr);
    }
    msaaActive_ = false;
    rtPrepared_ = false;
    static bool logged = false;
    if (!logged) {
        logged = true;
        std::size_t alphaBatches = 0;
        std::size_t additiveBatches = 0;
        for (const GpuMesh& mesh : meshes_) {
            for (const kotor::TextureBatch& batch : mesh.batches) {
                if (batch.blend == kotor::BlendMode::Alpha) {
                    ++alphaBatches;
                } else if (batch.blend == kotor::BlendMode::Additive) {
                    ++additiveBatches;
                }
            }
        }
        logInfo(concat("Vulkan scene draw: meshes ", drawnMeshes, "/", meshes_.size(),
                       " textures ", textures_.size(), " alpha batches ", alphaBatches,
                       " additive batches ", additiveBatches, " alpha pipeline ",
                       alphaPipeline_ != VK_NULL_HANDLE ? "ready" : "missing",
                       " additive pipeline ",
                       additivePipeline_ != VK_NULL_HANDLE ? "ready" : "missing",
                       " eye ", camera.eye.x, ", ", camera.eye.y, ", ", camera.eye.z));
    }
}

bool VulkanScene::uploadMovieFrame(int width, int height, const std::uint8_t* rgba,
                                   std::string& error)
{
    if (width <= 0 || height <= 0 || rgba == nullptr) {
        error = "invalid movie frame";
        return false;
    }
    kotor::Texture texture;
    texture.name = "movie";
    texture.image.width = width;
    texture.image.height = height;
    texture.image.rgba.assign(rgba, rgba + static_cast<std::size_t>(width) * height * 4u);
    // The last frame submitted may still be sampling the current image. createTexture ends with
    // vkQueueWaitIdle on the queue frames are submitted to, so the old image goes only after it.
    GpuTexture next;
    if (!createTexture(texture, next, error)) {
        UiImage partial;
        partial.image = next.image;
        partial.memory = next.memory;
        partial.view = next.view;
        destroyUiImage(partial);
        return false;
    }
    destroyMovieFrame();
    movieFrame_ = next;
    return true;
}

void VulkanScene::destroyMovieFrame()
{
    if (movieFrame_.view != VK_NULL_HANDLE) {
        vkDestroyImageView(device_, movieFrame_.view, nullptr);
        movieFrame_.view = VK_NULL_HANDLE;
    }
    if (movieFrame_.image != VK_NULL_HANDLE) {
        vkDestroyImage(device_, movieFrame_.image, nullptr);
        movieFrame_.image = VK_NULL_HANDLE;
    }
    if (movieFrame_.memory != VK_NULL_HANDLE) {
        vkFreeMemory(device_, movieFrame_.memory, nullptr);
        movieFrame_.memory = VK_NULL_HANDLE;
    }
}

void VulkanScene::clearScene()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (GpuMesh& mesh : meshes_) {
        destroyMesh(mesh);
    }
    meshes_.clear();
    destroyTextures();
    scene_ = nullptr;
}

void VulkanScene::drawView(VkCommandBuffer commandBuffer, const PreviewView& view,
                           VkExtent2D windowExtent)
{
    if (pipeline_ == VK_NULL_HANDLE || view.width <= 0 || view.height <= 0
        || windowExtent.width == 0 || windowExtent.height == 0) {
        return;
    }
    // Scissor / clear rectangle: the view rectangle clamped to the window. Vulkan
    // framebuffer coordinates are already top-left, so no vertical conversion.
    const int windowWidth = static_cast<int>(windowExtent.width);
    const int windowHeight = static_cast<int>(windowExtent.height);
    const int left = std::max(view.x, 0);
    const int top = std::max(view.y, 0);
    const int right = std::min(view.x + view.width, windowWidth);
    const int bottom = std::min(view.y + view.height, windowHeight);
    if (right <= left || bottom <= top) {
        return;
    }
    VkRect2D clampedRect{};
    clampedRect.offset = {left, top};
    clampedRect.extent = {static_cast<std::uint32_t>(right - left),
                          static_cast<std::uint32_t>(bottom - top)};

    VkClearAttachment clears[2]{};
    clears[0].aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    clears[0].colorAttachment = 0;
    clears[0].clearValue.color = {{view.background.x, view.background.y, view.background.z, 1.0f}};
    clears[1].aspectMask = VK_IMAGE_ASPECT_DEPTH_BIT;
    clears[1].clearValue.depthStencil = {1.0f, 0};
    VkClearRect clearRect{};
    clearRect.rect = clampedRect;
    clearRect.baseArrayLayer = 0;
    clearRect.layerCount = 1;
    vkCmdClearAttachments(commandBuffer, 2, clears, 1, &clearRect);

    // The viewport keeps the full (unclamped) rectangle so a view that sticks out of
    // the window is cropped instead of squashed; the scissor limits writes.
    VkViewport viewport{};
    viewport.x = static_cast<float>(view.x);
    viewport.y = static_cast<float>(view.y);
    viewport.width = static_cast<float>(view.width);
    viewport.height = static_cast<float>(view.height);
    viewport.minDepth = 0.0f;
    viewport.maxDepth = 1.0f;
    vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
    vkCmdSetScissor(commandBuffer, 0, 1, &clampedRect);

    if (!meshes_.empty()) {
        recordMeshes(commandBuffer, view.camera, static_cast<float>(view.width) / static_cast<float>(view.height), &view);
    }

    // Restore the full-window state for whatever draws next (ImGui sets its own too).
    VkViewport full{};
    full.width = static_cast<float>(windowExtent.width);
    full.height = static_cast<float>(windowExtent.height);
    full.minDepth = 0.0f;
    full.maxDepth = 1.0f;
    vkCmdSetViewport(commandBuffer, 0, 1, &full);
    VkRect2D fullScissor{};
    fullScissor.extent = windowExtent;
    vkCmdSetScissor(commandBuffer, 0, 1, &fullScissor);
}

bool VulkanScene::createUiImage(int width, int height, const std::uint8_t* rgba, UiImage& out,
                                std::string& error)
{
    if (width <= 0 || height <= 0 || rgba == nullptr) {
        error = "invalid UI image";
        return false;
    }
    kotor::Texture texture;
    texture.name = "ui image";
    texture.image.width = width;
    texture.image.height = height;
    texture.image.rgba.assign(rgba, rgba + static_cast<std::size_t>(width) * height * 4u);
    GpuTexture gpu;
    const bool created = createTexture(texture, gpu, error);
    out.image = gpu.image;
    out.memory = gpu.memory;
    out.view = gpu.view;
    if (!created) {
        destroyUiImage(out);
        return false;
    }
    return true;
}

void VulkanScene::destroyUiImage(UiImage& image)
{
    if (device_ == VK_NULL_HANDLE) {
        image = {};
        return;
    }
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

void VulkanScene::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (GpuMesh& mesh : meshes_) {
        destroyMesh(mesh);
    }
    meshes_.clear();
    scene_ = nullptr;
    destroyTextures();
    destroyMovieFrame();
    destroyDepth();
    destroyRayTracing();
    destroyRelight();
    destroyParticleVfx();
    destroyRemaster();
    destroySaberBlades();
    if (particleMapped_ != nullptr) {
        vkUnmapMemory(device_, particleMemory_);
        particleMapped_ = nullptr;
    }
    if (particleBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, particleBuffer_, nullptr);
        particleBuffer_ = VK_NULL_HANDLE;
    }
    if (particleMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, particleMemory_, nullptr);
        particleMemory_ = VK_NULL_HANDLE;
    }
    if (shadowMapped_ != nullptr) {
        vkUnmapMemory(device_, shadowMemory_);
        shadowMapped_ = nullptr;
    }
    if (shadowBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, shadowBuffer_, nullptr);
        shadowBuffer_ = VK_NULL_HANDLE;
    }
    if (shadowMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, shadowMemory_, nullptr);
        shadowMemory_ = VK_NULL_HANDLE;
    }
    if (shadowProbeBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, shadowProbeBuffer_, nullptr);
        shadowProbeBuffer_ = VK_NULL_HANDLE;
    }
    if (shadowProbeMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, shadowProbeMemory_, nullptr);
        shadowProbeMemory_ = VK_NULL_HANDLE;
    }
    shadowProbeBytes_ = 0;
    if (shadowVolumePipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, shadowVolumePipeline_, nullptr);
        shadowVolumePipeline_ = VK_NULL_HANDLE;
    }
    if (shadowFanPipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, shadowFanPipeline_, nullptr);
        shadowFanPipeline_ = VK_NULL_HANDLE;
    }
    if (shadowLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, shadowLayout_, nullptr);
        shadowLayout_ = VK_NULL_HANDLE;
    }
    destroyMsaaPipelines();
    destroyMsaaTargets();
    destroyWorldSamplers();
    for (VkSampler& wrapSampler : wrapSamplers_) {
        if (wrapSampler != VK_NULL_HANDLE) {
            vkDestroySampler(device_, wrapSampler, nullptr);
            wrapSampler = VK_NULL_HANDLE;
        }
    }
    if (sampler_ != VK_NULL_HANDLE) {
        vkDestroySampler(device_, sampler_, nullptr);
        sampler_ = VK_NULL_HANDLE;
    }
    if (pipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, pipeline_, nullptr);
        pipeline_ = VK_NULL_HANDLE;
    }
    if (alphaPipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, alphaPipeline_, nullptr);
        alphaPipeline_ = VK_NULL_HANDLE;
    }
    if (additivePipeline_ != VK_NULL_HANDLE) {
        vkDestroyPipeline(device_, additivePipeline_, nullptr);
        additivePipeline_ = VK_NULL_HANDLE;
    }
    if (pipelineLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, pipelineLayout_, nullptr);
        pipelineLayout_ = VK_NULL_HANDLE;
    }
    if (distortPool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, distortPool_, nullptr);
        distortPool_ = VK_NULL_HANDLE;
        distortSet_ = VK_NULL_HANDLE;
        distortView_ = VK_NULL_HANDLE;
    }
    if (saberDepthPool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, saberDepthPool_, nullptr);
        saberDepthPool_ = VK_NULL_HANDLE;
        saberDepthSet_ = VK_NULL_HANDLE;
        saberDepthView_ = VK_NULL_HANDLE;
    }
    if (descriptorSetLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, descriptorSetLayout_, nullptr);
        descriptorSetLayout_ = VK_NULL_HANDLE;
    }
    device_ = VK_NULL_HANDLE;
}

void VulkanScene::viewProjectionFor(const SceneCamera& camera, float aspect, float out[16])
{
    Mat4 projection = perspective(camera.fovYDegrees, aspect, camera.nearClip, camera.farClip);
    projection.m[5] = -projection.m[5];
    const Mat4 viewProjection = multiply(projection, lookAt(camera.eye, camera.forward, camera.up));
    std::memcpy(out, viewProjection.m, sizeof(viewProjection.m));
}

bool VulkanScene::enableRemaster(VkFormat colour, VkFormat motion, VkFormat reactive, std::string& error)
{
    if (remasterReady()) {
        return true;
    }
    if (pipeline_ == VK_NULL_HANDLE) {
        error = "the scene pipelines are not ready";
        return false;
    }
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    if (properties.limits.maxBoundDescriptorSets < 5) {
        error = concat("maxBoundDescriptorSets ", properties.limits.maxBoundDescriptorSets, " < 5");
        return false;
    }
    VkPhysicalDeviceFeatures features{};
    vkGetPhysicalDeviceFeatures(physicalDevice_, &features);
    if (features.independentBlend != VK_TRUE) {
        error = "independentBlend is not supported";
        return false;
    }
    const VkDeviceSize alignment = std::max<VkDeviceSize>(properties.limits.minUniformBufferOffsetAlignment, 16u);
    frameStride_ = (sizeof(float) * frameFloats() + alignment - 1u) / alignment * alignment;

    // Binding 0 the frame block, 1 the surface material table (shaders/surface_material.glsl).
    VkDescriptorSetLayoutBinding frameBindings[2]{};
    frameBindings[0].binding = 0;
    frameBindings[0].descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC;
    frameBindings[0].descriptorCount = 1;
    frameBindings[0].stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    frameBindings[1].binding = 1;
    frameBindings[1].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    frameBindings[1].descriptorCount = 1;
    frameBindings[1].stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    VkDescriptorSetLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutInfo.bindingCount = 2;
    layoutInfo.pBindings = frameBindings;
    if (vkCreateDescriptorSetLayout(device_, &layoutInfo, nullptr, &frameSetLayout_) != VK_SUCCESS) {
        error = "vkCreateDescriptorSetLayout(remaster frame) failed";
        destroyRemaster();
        return false;
    }
    VkPushConstantRange push{};
    push.stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    push.size = sizeof(PushConstants);
    const VkDescriptorSetLayout setLayouts[5] = {descriptorSetLayout_, descriptorSetLayout_, descriptorSetLayout_,
                                                 descriptorSetLayout_, frameSetLayout_};
    VkPipelineLayoutCreateInfo pipelineLayoutInfo{};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 5;
    pipelineLayoutInfo.pSetLayouts = setLayouts;
    pipelineLayoutInfo.pushConstantRangeCount = 1;
    pipelineLayoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &pipelineLayoutInfo, nullptr, &remasterLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(remaster) failed";
        destroyRemaster();
        return false;
    }
    // The ray tracing G-buffer and mirror layer (VulkanRemaster): the remaster sets, an unused set 5 and the batch's
    // material maps on sets 6 and 7 (lane pbr: the roughness the reflections read).
    {
        VkPhysicalDeviceProperties deviceProperties{};
        vkGetPhysicalDeviceProperties(physicalDevice_, &deviceProperties);
        const VkDescriptorSetLayout gbufferSets[8] = {descriptorSetLayout_, descriptorSetLayout_, descriptorSetLayout_,
                                                      descriptorSetLayout_, frameSetLayout_,     descriptorSetLayout_,
                                                      descriptorSetLayout_, descriptorSetLayout_};
        VkPipelineLayoutCreateInfo gbufferInfo = pipelineLayoutInfo;
        gbufferInfo.setLayoutCount = 8;
        gbufferInfo.pSetLayouts = gbufferSets;
        if (deviceProperties.limits.maxBoundDescriptorSets < 8
            || vkCreatePipelineLayout(device_, &gbufferInfo, nullptr, &gbufferLayout_) != VK_SUCCESS) {
            error = "vkCreatePipelineLayout(remaster G-buffer) failed (needs 8 descriptor sets)";
            destroyRemaster();
            return false;
        }
    }
    if (!createBuffer(frameStride_ * kRemasterSlots, VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
                      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, frameBuffer_,
                      frameMemory_, error)
        || vkMapMemory(device_, frameMemory_, 0, VK_WHOLE_SIZE, 0, &frameMapped_) != VK_SUCCESS) {
        error = error.empty() ? "vkMapMemory(remaster frame) failed" : error;
        destroyRemaster();
        return false;
    }
    const VkDescriptorPoolSize poolSizes[2] = {{VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC, 1},
                                               {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1}};
    VkDescriptorPoolCreateInfo poolInfo{};
    poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    poolInfo.maxSets = 1;
    poolInfo.poolSizeCount = 2;
    poolInfo.pPoolSizes = poolSizes;
    VkDescriptorSetAllocateInfo allocate{};
    allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    allocate.descriptorSetCount = 1;
    allocate.pSetLayouts = &frameSetLayout_;
    if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &framePool_) != VK_SUCCESS
        || (allocate.descriptorPool = framePool_, vkAllocateDescriptorSets(device_, &allocate, &frameSet_)) != VK_SUCCESS) {
        error = "remaster frame descriptor allocation failed";
        destroyRemaster();
        return false;
    }
    VkDescriptorBufferInfo bufferInfo{frameBuffer_, 0, sizeof(float) * frameFloats()};
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = frameSet_;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC;
    write.pBufferInfo = &bufferInfo;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    if (!createSurfaceTable(error)) {
        destroyRemaster();
        return false;
    }

    const VkFormat formats[3] = {colour, motion, reactive};
    RemasterPipelines built;
    if (!createScenePipelines(sceneVertexFile(), natureCapable_ ? "scene_rm_nature.frag.spv" : "scene_rm.frag.spv", formats, 3, true, remasterLayout_,
                              VK_SAMPLE_COUNT_1_BIT, built.opaque, built.alpha, built.additive, error)
        || built.alpha == VK_NULL_HANDLE || built.additive == VK_NULL_HANDLE) {
        remaster_ = built;
        destroyRemaster();
        if (error.empty()) {
            error = "remaster blend pipelines failed";
        }
        return false;
    }
    remaster_ = built;
    {
        std::string energyError;
        if (!createEnergyPipelines(formats, 3, energyError)) {
            logWarn(concat("Remaster sci-fi energy surfaces unavailable: ", energyError));
        }
    }
    if (shadowLayout_ != VK_NULL_HANDLE) {
        std::string shadowError;
        if (!createShadowVariants(formats, 3, VK_SAMPLE_COUNT_1_BIT, remaster_.shadowVolume, remaster_.shadowFan, shadowError)) {
            logWarn(concat("Remaster stencil shadows unavailable: ", shadowError));
        }
    }
    logInfo("Vulkan remaster scene pipelines ready");
    return true;
}

static_assert(sizeof(kotor::GpuSurfaceMaterial) == shader_interface::kSceneRmFragSet4Binding1ElementStride
                  && shader_interface::kSceneRmFragSet4Binding1BlockBytes == 16u,
              "kotor::GpuSurfaceMaterial and the 16-byte header must match shaders/surface_material.glsl");

bool VulkanScene::createSurfaceTable(std::string& error)
{
    // Ray tracing reads the table by device address; the device enables bufferDeviceAddress whenever it has it.
    VkPhysicalDeviceVulkan12Features features12{};
    features12.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES;
    VkPhysicalDeviceFeatures2 features{};
    features.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2;
    features.pNext = &features12;
    vkGetPhysicalDeviceFeatures2(physicalDevice_, &features);
    const bool addressable = features12.bufferDeviceAddress == VK_TRUE;
    const VkDeviceSize bytes = 16u + VkDeviceSize{kSurfaceCapacity} * sizeof(kotor::GpuSurfaceMaterial);
    if (!createBuffer(bytes,
                      VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | (addressable ? VK_BUFFER_USAGE_SHADER_DEVICE_ADDRESS_BIT : 0u),
                      VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, surfaceBuffer_,
                      surfaceMemory_, error)
        || vkMapMemory(device_, surfaceMemory_, 0, VK_WHOLE_SIZE, 0, &surfaceMapped_) != VK_SUCCESS) {
        error = error.empty() ? "vkMapMemory(surface materials) failed" : error;
        return false;
    }
    if (addressable) {
        VkBufferDeviceAddressInfo info{};
        info.sType = VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO;
        info.buffer = surfaceBuffer_;
        surfaceAddress_ = vkGetBufferDeviceAddress(device_, &info);
    }
    // Record 0 (the default texture) until a scene is written: unknown.
    std::memset(surfaceMapped_, 0, static_cast<std::size_t>(bytes));
    const kotor::GpuSurfaceMaterial unknown = kotor::toGpu(kotor::surfaceDefaults(kotor::SurfaceClass::Unknown));
    const std::uint32_t header[4] = {1u, surfaceDebug_ ? 1u : 0u, 0u, 0u};
    std::memcpy(surfaceMapped_, header, sizeof(header));
    std::memcpy(static_cast<char*>(surfaceMapped_) + 16, &unknown, sizeof(unknown));
    VkDescriptorBufferInfo table{surfaceBuffer_, 0, VK_WHOLE_SIZE};
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = frameSet_;
    write.dstBinding = 1;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
    write.pBufferInfo = &table;
    vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
    if (surfaceDebug_) {
        logInfo("remaster materials: debug view on (the scene shows surface classes)");
    }
    if (scene_ != nullptr) {
        writeSurfaceTable(*scene_);
    }
    return true;
}

void VulkanScene::updateWaterLayout(const kotor::Scene& scene)
{
    // Lane worlds: translucent washes over the ground cast no shadow and stop no ray (with or without a water block).
    washTextures_ = remasterReady() ? kotor::translucentWashTextures(scene) : std::vector<std::uint8_t>{};
    if (rt_ != nullptr) {
        rt_->setWashTextures(&washTextures_);
    }
    std::string washNames;
    for (std::size_t i = 0; i < washTextures_.size() && i < scene.textures.size(); ++i) {
        if (washTextures_[i] != 0u) {
            washNames += (washNames.empty() ? "" : " ") + scene.textures[i].name;
        }
    }
    if (!washNames.empty()) {
        logInfo(concat("Remaster washes (no shadow, no ray): ", washNames));
    }
    // Lane water: only in the remaster frame, only for a scene light file with an enabled "water" block (the file
    // itself applies only to the remaster frame).
    const bool wanted = remasterReady() && scene.sceneLight != nullptr && scene.sceneLight->water
        && scene.sceneLight->water->enabled;
    if (!wanted) {
        if (waterOn_) {
            ++waterRevision_;
        }
        waterOn_ = false;
        waterLayout_ = {};
        if (rt_ != nullptr) {
            rt_->setWaterHidden(nullptr);
        }
        return;
    }
    if (!surfaceOverridesRead_ && !surfaceOverridesPath_.empty()) {
        surfaceOverridesRead_ = true;
        std::string why;
        if (!kotor::loadSurfaceOverrides(surfaceOverridesPath_, surfaceOverrides_, why)) {
            surfaceOverrides_.clear();
        }
    }
    const std::vector<kotor::SurfaceMaterial> table =
        kotor::classifySceneSurfaces(scene, surfaceOverrides_.empty() ? nullptr : &surfaceOverrides_);
    waterLayout_ = kotor::buildWaterLayout(scene, *scene.sceneLight->water, table);
    waterOn_ = true;
    ++waterRevision_;
    if (rt_ != nullptr) {
        rt_->setWaterHidden(&waterLayout_.hiddenTextures);
    }
    std::string names;
    for (const std::string& name : waterLayout_.hiddenNames) {
        names += (names.empty() ? "" : " ") + name;
    }
    std::size_t roomBatches = 0;
    for (const kotor::TextureBatch& batch : scene.batches) {
        roomBatches += waterHides(batch.texture) ? 1u : 0u;
    }
    std::size_t entityBatches = 0;
    for (const kotor::EntityMesh& mesh : scene.entityMeshes) {
        for (const kotor::TextureBatch& batch : mesh.batches) {
            entityBatches += waterHides(batch.texture) ? 1u : 0u;
        }
    }
    logInfo(concat("Remaster water: hides ", waterLayout_.hiddenNames.size(), " textures (", names, "): ", roomBatches,
                   " room batches, ", entityBatches, " entity batches; ", waterLayout_.bodies.size(), " bodies"));
    if (const char* scan = SDL_getenv("KOTOR_WATER_SCAN"); scan != nullptr && *scan == '1') {
        // Which surfaces could be retail's water and surf: every texture with its batches, blend, UV motion and height.
        const auto describe = [&](const kotor::TextureBatch& batch, const std::vector<kotor::SceneVertex>& vertices,
                                  const std::vector<std::uint32_t>& indices, const char* owner, bool byVertex) {
            float lo = 1e30f;
            float hi = -1e30f;
            for (std::uint32_t i = 0; i < batch.indexCount; ++i) {
                const std::size_t at = static_cast<std::size_t>(batch.firstIndex) + i;
                const std::size_t vi = byVertex ? at : (at < indices.size() ? indices[at] : vertices.size());
                if (vi < vertices.size()) {
                    lo = std::min(lo, vertices[vi].position.z);
                    hi = std::max(hi, vertices[vi].position.z);
                }
            }
            const std::string name = batch.texture < scene.textures.size() ? scene.textures[batch.texture].name : "?";
            logInfo(concat("water scan: ", owner, " ", name, " blend ", static_cast<int>(batch.blend), " tris ",
                           batch.indexCount / 3u, " scroll ", batch.scrollU, ",", batch.scrollV, " cycle ", batch.cycleX,
                           "x", batch.cycleY, " env-only ", batch.envOnlyAlpha, " room ", batch.room, " z ", lo, "..", hi));
        };
        for (const kotor::TextureBatch& batch : scene.batches) {
            describe(batch, scene.vertices, scene.indices, "room", false);
        }
        for (const kotor::EntityMesh& mesh : scene.entityMeshes) {
            for (const kotor::TextureBatch& batch : mesh.batches) {
                describe(batch, mesh.vertices, mesh.indices, mesh.entity == UINT32_MAX ? "room-part" : "entity", false);
            }
        }
        for (const kotor::TextureBatch& batch : scene.particleMesh.batches) {
            describe(batch, scene.particleMesh.vertices, {}, "particles", true);
        }
    }
}

void VulkanScene::filterWaterBatches(std::vector<kotor::TextureBatch>& batches) const
{
    if (!waterOn_) {
        return;
    }
    std::erase_if(batches, [&](const kotor::TextureBatch& batch) { return waterHides(batch.texture); });
}

float VulkanScene::waterMaterialF0() const
{
    const std::uint32_t texture = waterLayout_.materialTexture;
    return texture < surfaceRecords_.size() ? surfaceRecords_[texture].f0 : 0.02f;
}

void VulkanScene::writeSurfaceTable(const kotor::Scene& scene)
{
    if (surfaceMapped_ == nullptr) {
        return;
    }
    if (!surfaceOverridesRead_ && !surfaceOverridesPath_.empty()) {
        surfaceOverridesRead_ = true;
        std::string why;
        if (kotor::loadSurfaceOverrides(surfaceOverridesPath_, surfaceOverrides_, why)) {
            logInfo(concat("remaster materials: ", surfaceOverrides_.size(), " overrides from ",
                           surfaceOverridesPath_.string()));
        } else {
            surfaceOverrides_.clear();
            logWarn(concat("remaster materials: overrides not read (", why, ")"));
        }
    }
    const std::vector<kotor::SurfaceMaterial> table =
        kotor::classifySceneSurfaces(scene, surfaceOverrides_.empty() ? nullptr : &surfaceOverrides_);
    const std::uint32_t count = static_cast<std::uint32_t>(std::min<std::size_t>(table.size(), kSurfaceCapacity));
    if (table.size() > kSurfaceCapacity) {
        logWarn(concat("remaster materials: ", table.size(), " textures, the table holds ", kSurfaceCapacity,
                       " (the rest read record 0)"));
    }
    auto* records = reinterpret_cast<kotor::GpuSurfaceMaterial*>(static_cast<char*>(surfaceMapped_) + 16);
    std::array<std::uint32_t, static_cast<std::size_t>(kotor::SurfaceClass::Count)> perClass{};
    surfaceRecords_.assign(count, kotor::GpuSurfaceMaterial{});
    for (std::uint32_t i = 0; i < count; ++i) {
        records[i] = kotor::toGpu(table[i]);
        surfaceRecords_[i] = records[i];
        if (!table[i].evidence.starts_with("not drawn")) {
            ++perClass[static_cast<std::size_t>(table[i].surface)];
        }
        if (surfaceDebug_) {
            logInfo(concat("remaster materials: ", i, " ", scene.textures[i].name, " ", kotor::surfaceClassName(table[i].surface),
                           " [", kotor::surfaceSourceName(table[i].source), ": ", table[i].evidence, "] rough ",
                           table[i].roughness, " metal ", table[i].metalness, " f0 ", table[i].f0,
                           table[i].reflectsEnv ? " env" : ""));
        }
    }
    const std::uint32_t header[4] = {std::max(count, 1u), surfaceDebug_ ? 1u : 0u, 0u, 0u};
    std::memcpy(surfaceMapped_, header, sizeof(header));
    std::string summary;
    for (std::size_t c = 0; c < perClass.size(); ++c) {
        if (perClass[c] != 0u) {
            summary += concat(" ", kotor::surfaceClassName(static_cast<kotor::SurfaceClass>(c)), "=", perClass[c]);
        }
    }
    logInfo(concat("remaster materials: ", count, " textures, drawn as surfaces:", summary));
    classifyEnergy(scene);
    writeNatureTextures(scene);
}

// Lane nature (docs/remaster/nature.md): which textures sway, and how. The file's "textures" rules first; then
// every texture the material table calls foliage from its name or the override file (not from the walkmesh: that
// is the ground under it), by its name's tokens (kotor::natureRuleOfName).
void VulkanScene::writeNatureTextures(const kotor::Scene& scene)
{
    natureTextures_.clear();
    if (!natureCapable_ || scene.sceneLight == nullptr || !scene.sceneLight->nature) {
        return;
    }
    const kotor::NatureSettings& nature = *scene.sceneLight->nature;
    natureTextures_.assign(scene.textures.size(), 0u);
    const auto flexLevel = [](float flex) -> std::uint8_t {
        // nature_wind.glsl natureFlex: x1, x0.5, x1.6, x2.4.
        return flex < 0.75f ? 1u : flex < 1.3f ? 0u : flex < 2.0f ? 2u : 3u;
    };
    std::string picked;
    std::size_t count = 0;
    for (std::size_t i = 0; i < scene.textures.size(); ++i) {
        std::string name = scene.textures[i].name;
        std::transform(name.begin(), name.end(), name.begin(),
                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        std::optional<kotor::NatureTextureRule> rule;
        bool named = false;
        if (const auto it = nature.textures.find(name); it != nature.textures.end()) {
            rule = it->second;
            named = true;
        } else if (i < surfaceRecords_.size()
                   && surfaceRecords_[i].surface == static_cast<std::uint32_t>(kotor::SurfaceClass::Foliage)
                   && (surfaceRecords_[i].source == static_cast<std::uint32_t>(kotor::SurfaceSource::Name)
                       || surfaceRecords_[i].source == static_cast<std::uint32_t>(kotor::SurfaceSource::Override))) {
            rule = kotor::natureRuleOfName(name);
        }
        if (!rule || rule->sway == kotor::NatureSway::None || rule->sway == kotor::NatureSway::Grass) {
            continue;
        }
        natureTextures_[i] = static_cast<std::uint8_t>(static_cast<std::uint8_t>(rule->sway) | (flexLevel(rule->flex) << 2u)
                                                       | (named ? 16u : 0u));
        ++count;
        if (picked.size() < 1500u) {
            picked += concat(" ", name, "=", kotor::natureSwayName(rule->sway), named ? "(file)" : "");
        }
    }
    logInfo(concat("remaster nature: ", count, " foliage textures sway:", picked));
}

std::uint32_t VulkanScene::natureGrassIndices(const kotor::TextureBatch& batch, kotor::Vec3 eye,
                                              const float* viewProjection) const
{
    // The batch's sphere (kotor::buildNatureGrass: its blades' bounds and their widest LOD). Outside the view
    // frustum (column-major clip rows; the left, right, bottom and top planes): nothing.
    const float kRadius = std::max(batch.natureRadius, 4.5f);
    const kotor::Vec3 centre = batch.center;
    const float* m = viewProjection;
    for (int plane = 0; plane < 4; ++plane) {
        const int row = plane / 2;
        const float sign = plane % 2 == 0 ? 1.0f : -1.0f;
        const float a = m[3] + sign * m[row];
        const float b = m[7] + sign * m[4 + row];
        const float c = m[11] + sign * m[8 + row];
        const float d = m[15] + sign * m[12 + row];
        const float scale = std::sqrt(a * a + b * b + c * c);
        if (scale > 0.0f && a * centre.x + b * centre.y + c * centre.z + d < -kRadius * scale) {
            return 0u;
        }
    }
    // The distance LOD (nature_wind.glsl natureGrassShape): the blades are sorted by their random, so the share
    // the nearest blade keeps is a prefix of the batch.
    const kotor::NatureSettings* nature = scene_ != nullptr && scene_->sceneLight != nullptr && scene_->sceneLight->nature
        ? &*scene_->sceneLight->nature : nullptr;
    const kotor::NatureSettings defaults;
    const kotor::NatureSettings& n = nature != nullptr ? *nature : defaults;
    const float end = std::clamp(n.grassDistance, 10.0f, 400.0f);
    const float nearest = std::max(std::hypot(batch.center.x - eye.x, batch.center.y - eye.y) - kRadius, 0.0f);
    const float share = kotor::natureGrassShare(nearest, std::clamp(n.grassNear, 5.0f, end));
    constexpr std::uint32_t kBladeIndices = 12u;
    const std::uint32_t blades = batch.indexCount / kBladeIndices;
    const std::uint32_t drawn = std::min(blades, static_cast<std::uint32_t>(std::ceil(share * static_cast<float>(blades))) + 1u);
    return drawn * kBladeIndices;
}

std::uint32_t VulkanScene::natureKey(const GpuMesh& mesh, const kotor::TextureBatch& batch) const
{
    if (!natureCapable_ || motion_ == nullptr || natureTextures_.empty()) {
        return 0u;
    }
    if (batch.natureGrass) {
        return static_cast<std::uint32_t>(kotor::NatureSway::Grass);
    }
    if (batch.texture >= natureTextures_.size() || batch.blend == kotor::BlendMode::Additive) {
        return 0u;
    }
    const std::uint8_t rule = natureTextures_[batch.texture];
    const std::uint32_t kind = rule & 3u;
    // An automatic pick sways only as a cut-out or blended card: a solid surface with a leafy name is ground or a
    // trunk. The file's own rules hold for any surface.
    if (kind == 0u || ((rule & 16u) == 0u && batch.alphaRef < 0.0f && batch.blend != kotor::BlendMode::Alpha)) {
        return 0u;
    }
    const std::size_t index = static_cast<std::size_t>(&batch - mesh.batches.data());
    if (index >= mesh.batchBounds.size()) {
        return 0u;
    }
    const float low = mesh.batchBounds[index][0];
    const float height = mesh.batchBounds[index][1] - low;
    if (!(height >= 0.05f)) {
        return 0u;
    }
    // Never the ground, even under a grass texture: an automatic pick whose area mostly faces up and that spreads
    // more than 4 m and over four times wider than it rises is terrain (danm14aa's grass floor), not a plant.
    const float upShare = mesh.batchBounds[index][2];
    const float width = mesh.batchBounds[index][3];
    if ((rule & 16u) == 0u && upShare > 0.5f && width > 4.0f && width > 4.0f * height) {
        return 0u;
    }
    const std::uint32_t base = static_cast<std::uint32_t>(std::clamp((low + 1000.0f) / 0.05f, 0.0f, 65535.0f) + 0.5f);
    const std::uint32_t rise = static_cast<std::uint32_t>(std::clamp(height / 0.02f, 1.0f, 4095.0f) + 0.5f);
    return kind | (base << 2u) | (rise << 18u) | (static_cast<std::uint32_t>((rule >> 2u) & 3u) << 30u);
}

void VulkanScene::destroyRemaster()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    destroyEnergyPipelines();
    for (VkPipeline* pipeline : {&remaster_.opaque, &remaster_.alpha, &remaster_.additive, &remaster_.shadowVolume,
                                 &remaster_.shadowFan}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    if (gbufferLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, gbufferLayout_, nullptr);
        gbufferLayout_ = VK_NULL_HANDLE;
    }
    if (remasterLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, remasterLayout_, nullptr);
        remasterLayout_ = VK_NULL_HANDLE;
    }
    if (framePool_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorPool(device_, framePool_, nullptr);
        framePool_ = VK_NULL_HANDLE;
        frameSet_ = VK_NULL_HANDLE;
    }
    if (frameSetLayout_ != VK_NULL_HANDLE) {
        vkDestroyDescriptorSetLayout(device_, frameSetLayout_, nullptr);
        frameSetLayout_ = VK_NULL_HANDLE;
    }
    if (surfaceMapped_ != nullptr) {
        vkUnmapMemory(device_, surfaceMemory_);
        surfaceMapped_ = nullptr;
    }
    if (surfaceBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, surfaceBuffer_, nullptr);
        surfaceBuffer_ = VK_NULL_HANDLE;
    }
    if (surfaceMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, surfaceMemory_, nullptr);
        surfaceMemory_ = VK_NULL_HANDLE;
    }
    surfaceAddress_ = 0;
    if (frameMapped_ != nullptr) {
        vkUnmapMemory(device_, frameMemory_);
        frameMapped_ = nullptr;
    }
    if (frameBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, frameBuffer_, nullptr);
        frameBuffer_ = VK_NULL_HANDLE;
    }
    if (frameMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, frameMemory_, nullptr);
        frameMemory_ = VK_NULL_HANDLE;
    }
    if (particleVelocityMapped_ != nullptr) {
        vkUnmapMemory(device_, particleVelocityMemory_);
        particleVelocityMapped_ = nullptr;
    }
    if (particleVelocityBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, particleVelocityBuffer_, nullptr);
        particleVelocityBuffer_ = VK_NULL_HANDLE;
    }
    if (particleVelocityMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, particleVelocityMemory_, nullptr);
        particleVelocityMemory_ = VK_NULL_HANDLE;
    }
    motion_ = nullptr;
}

void VulkanScene::setRemasterPass(const SceneMotion* motion, std::uint32_t slot)
{
    if (motion == nullptr || !remasterReady() || frameMapped_ == nullptr) {
        motion_ = nullptr;
        return;
    }
    motion_ = motion;
    motionSlot_ = slot % kRemasterSlots;
    ++motionFrame_;
    const float clock = scene_ != nullptr ? scene_->clock : 0.0f;
    motionSeconds_ = lastMotionClock_ >= 0.0f && !motion->cut ? std::max(clock - lastMotionClock_, 0.0f) : 0.0f;
    lastMotionClock_ = clock;
    // The frame block (scene.vert "Frame"): three matrices and the jitter, then lane nature's fields.
    float block[80]{};
    std::memcpy(block, motion->viewProjection, sizeof(float) * 16u);
    std::memcpy(block + 16, motion->unjittered, sizeof(float) * 16u);
    std::memcpy(block + 32, motion->previous, sizeof(float) * 16u);
    block[48] = motion->jitterClip[0];
    block[49] = motion->jitterClip[1];
    block[50] = 1.0f;
    block[51] = motion->mipBias;
    if (natureCapable_) {
        // scene.vert NATURE (nature_wind.glsl): the wind, the clocks, the amplitudes, the grass fade and light.
        const kotor::NatureSettings* nature = scene_ != nullptr && scene_->sceneLight != nullptr && scene_->sceneLight->nature
            ? &*scene_->sceneLight->nature : nullptr;
        const kotor::NatureSettings defaults;
        const kotor::NatureSettings& n = nature != nullptr ? *nature : defaults;
        const kotor::NatureWind wind = nature != nullptr ? kotor::natureWind(n, *scene_) : kotor::NatureWind{};
        const float grassEnd = std::clamp(n.grassDistance, 10.0f, 400.0f);
        const float grassNear = std::clamp(n.grassNear, 5.0f, grassEnd);
        // The key light (the sun, the moon at night) as every pass reads it (kotor/Relight.h).
        const kotor::Vec3 sun = scene_ != nullptr ? kotor::sunDirection(*scene_) : kotor::Vec3{0.0f, 0.0f, 1.0f};
        const kotor::Vec3 sunColour = scene_ != nullptr ? scene_->diffuse : kotor::Vec3{};
        const float fields[28] = {wind.direction.x, wind.direction.y, wind.strength, clock,
                                  clock - motionSeconds_, n.gustiness, n.gustSpeed, nature != nullptr ? 1.0f : 0.0f,
                                  0.012f * n.trunk, 0.035f * n.branch, 0.012f * n.leaf, 0.45f * n.grassBend,
                                  grassNear, grassEnd, n.grassGroundBlend, n.grassRootAo,
                                  n.translucency, n.sheen, n.grassFlowers, n.grassFlowerHue / 360.0f,
                                  sun.x, sun.y, sun.z, sun.z > -0.05f ? 1.0f : 0.0f,
                                  sunColour.x, sunColour.y, sunColour.z, 0.0f};
        std::memcpy(block + 52, fields, sizeof(fields));
    }
    std::memcpy(static_cast<char*>(frameMapped_) + frameStride_ * motionSlot_, block, sizeof(float) * frameFloats());
}

void VulkanScene::bindMeshVertices(VkCommandBuffer commandBuffer, GpuMesh& mesh, PushConstants& push, const float* model)
{
    if (motion_ == nullptr) {
        const VkDeviceSize offset = 0;
        vkCmdBindVertexBuffers(commandBuffer, 0, 1, &mesh.vertexBuffer, &offset);
        return;
    }
    settleMotion(mesh, model);
    std::memcpy(push.viewProjection, mesh.previousModelRows.data(), sizeof(float) * 12u);
    push.viewProjection[12] = 0.0f; // binding 1 holds previous model-space positions
    push.viewProjection[14] = motionSeconds_;
    const bool history = mesh.animated && mesh.previousMapped != nullptr;
    const VkBuffer buffers[2] = {mesh.vertexBuffer, history ? mesh.previousBuffer : mesh.vertexBuffer};
    const VkDeviceSize offsets[2] = {0, history ? mesh.previousOffset : offsetof(kotor::SceneVertex, position)};
    const VkDeviceSize strides[2] = {sizeof(kotor::SceneVertex), history ? sizeof(kotor::Vec3) : sizeof(kotor::SceneVertex)};
    vkCmdBindVertexBuffers2(commandBuffer, 0, 2, buffers, offsets, nullptr, strides);
}

void VulkanScene::settleMotion(GpuMesh& mesh, const float* model)
{
    if (motion_ == nullptr) {
        return;
    }
    const std::size_t vertexCount = static_cast<std::size_t>(mesh.vertexBytes / sizeof(kotor::SceneVertex));
    if (mesh.motionFrame != motionFrame_) {
        // First draw of this mesh in this remaster pass: settle what "the last frame" was for it.
        mesh.motionFrame = motionFrame_;
        std::array<float, 16> current{};
        std::memcpy(current.data(), model, sizeof(float) * 16u);
        const std::array<float, 16>& previous = mesh.hasDrawnModel && !motion_->cut ? mesh.drawnModel : current;
        setModelRows(mesh.previousModelRows.data(), previous.data());
        mesh.drawnModel = current;
        mesh.hasDrawnModel = true;
        mesh.previousOffset = 0;
        if (mesh.animated && mesh.currentPositions.size() == vertexCount && vertexCount > 0) {
            const VkDeviceSize sliceBytes = vertexCount * sizeof(kotor::Vec3);
            if (mesh.previousBuffer == VK_NULL_HANDLE) {
                std::string error;
                if (createBuffer(sliceBytes * kRemasterSlots, VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
                                 VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
                                 mesh.previousBuffer, mesh.previousMemory, error)) {
                    vkMapMemory(device_, mesh.previousMemory, 0, VK_WHOLE_SIZE, 0, &mesh.previousMapped);
                }
            }
            if (mesh.previousMapped != nullptr) {
                const std::vector<kotor::Vec3>& drawn = mesh.drawnPositions.size() == vertexCount && !motion_->cut
                    ? mesh.drawnPositions : mesh.currentPositions;
                mesh.previousOffset = sliceBytes * motionSlot_;
                std::memcpy(static_cast<char*>(mesh.previousMapped) + mesh.previousOffset, drawn.data(),
                            static_cast<std::size_t>(sliceBytes));
                mesh.drawnPositions = mesh.currentPositions;
            }
        }
    }
}

std::vector<char> VulkanScene::shaderSpv(const char* file)
{
    return readFile(shaderDirectory() / file);
}

bool VulkanScene::enableRayTracing(VkFormat colour, VkFormat motion, VkFormat reactive, std::string& error)
{
    if (rtPipelines_.opaque != VK_NULL_HANDLE) {
        return true;
    }
    if (rt_ == nullptr || !rt_->ready() || !remasterReady() || !rt_->modes().sceneVariant()) {
        error = "the remaster pipelines or the ray tracing renderer are not ready";
        return false;
    }
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    if (properties.limits.maxBoundDescriptorSets < 8) {
        error = concat("maxBoundDescriptorSets ", properties.limits.maxBoundDescriptorSets, " < 8");
        return false;
    }
    VkPushConstantRange push{};
    push.stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    push.size = sizeof(PushConstants);
    // Sets 6 and 7: the batch's material maps (lane pbr: their roughness governs the traced reflection's weight).
    const VkDescriptorSetLayout setLayouts[8] = {descriptorSetLayout_, descriptorSetLayout_, descriptorSetLayout_,
                                                 descriptorSetLayout_, frameSetLayout_, rt_->sceneSetLayout(),
                                                 descriptorSetLayout_, descriptorSetLayout_};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 8;
    layoutInfo.pSetLayouts = setLayouts;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &rtLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(ray tracing scene) failed";
        return false;
    }
    const VkFormat formats[3] = {colour, motion, reactive};
    RemasterPipelines built;
    if (!createScenePipelines(sceneVertexFile(), "scene_rt.frag (built in)", formats, 3, true, rtLayout_, VK_SAMPLE_COUNT_1_BIT, built.opaque, built.alpha,
                              built.additive, error, rt_->sceneFragmentSpv(natureCapable_))
        || built.alpha == VK_NULL_HANDLE || built.additive == VK_NULL_HANDLE) {
        rtPipelines_ = built;
        destroyRayTracing();
        if (error.empty()) {
            error = "ray tracing scene blend pipelines failed";
        }
        return false;
    }
    rtPipelines_ = built;
    logInfo("Vulkan remaster ray tracing scene pipelines ready");
    return true;
}

// Remaster relight mode (lane relight): the scene pipelines with scene_relight.frag. Same sets 0-4 and push block
// as the remaster pipelines, so the textures, the frame block and the push constants bound with remasterLayout_
// stay valid; set 5 is VulkanRelight's.
bool VulkanScene::enableRelight(VkFormat colour, VkFormat motion, VkFormat reactive, VkDescriptorSetLayout relightSet,
                                std::string& error)
{
    if (relightPipelines_.opaque != VK_NULL_HANDLE) {
        return true;
    }
    if (!remasterReady() || relightSet == VK_NULL_HANDLE) {
        error = "the remaster pipelines or the relight set are not ready";
        return false;
    }
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    if (properties.limits.maxBoundDescriptorSets < 8) {
        error = concat("maxBoundDescriptorSets ", properties.limits.maxBoundDescriptorSets, " < 8");
        return false;
    }
    VkPushConstantRange push{};
    push.stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    push.size = sizeof(PushConstants);
    // Sets 6 and 7: the batch's material maps (lane pbr, loadPbrMaps; the flat pair without maps).
    const VkDescriptorSetLayout setLayouts[8] = {descriptorSetLayout_, descriptorSetLayout_, descriptorSetLayout_,
                                                 descriptorSetLayout_, frameSetLayout_, relightSet,
                                                 descriptorSetLayout_, descriptorSetLayout_};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 8;
    layoutInfo.pSetLayouts = setLayouts;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &relightLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(relight scene) failed";
        return false;
    }
    const VkFormat formats[3] = {colour, motion, reactive};
    RemasterPipelines built;
    if (!createScenePipelines(sceneVertexFile(), natureCapable_ ? "scene_relight_nature.frag.spv" : "scene_relight.frag.spv", formats, 3, true, relightLayout_,
                              VK_SAMPLE_COUNT_1_BIT, built.opaque, built.alpha, built.additive, error)
        || built.alpha == VK_NULL_HANDLE || built.additive == VK_NULL_HANDLE) {
        relightPipelines_ = built;
        destroyRelight();
        if (error.empty()) {
            error = "relight scene blend pipelines failed";
        }
        return false;
    }
    relightPipelines_ = built;
    logInfo("Vulkan remaster relight scene pipelines ready");
    return true;
}

void VulkanScene::destroyRelight()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (VkPipeline* pipeline : {&relightPipelines_.opaque, &relightPipelines_.alpha, &relightPipelines_.additive}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    if (relightLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, relightLayout_, nullptr);
        relightLayout_ = VK_NULL_HANDLE;
    }
    relightSet_ = VK_NULL_HANDLE;
}

// Remaster particles (lane vfx, render/VulkanParticleVfx.h): the scene pipelines with vfx_particle.frag. Same sets 0-4
// and push block as the remaster pipelines; set 5 is VulkanParticleVfx's.
bool VulkanScene::enableParticleVfx(VkFormat colour, VkFormat motion, VkFormat reactive,
                                    VkDescriptorSetLayout particleSet, std::string& error)
{
    if (particlePipelines_.opaque != VK_NULL_HANDLE) {
        return true;
    }
    if (!remasterReady() || particleSet == VK_NULL_HANDLE) {
        error = "the remaster pipelines or the particle set are not ready";
        return false;
    }
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
    if (properties.limits.maxBoundDescriptorSets < 6) {
        error = concat("maxBoundDescriptorSets ", properties.limits.maxBoundDescriptorSets, " < 6");
        return false;
    }
    VkPushConstantRange push{};
    push.stageFlags = VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;
    push.size = sizeof(PushConstants);
    const VkDescriptorSetLayout setLayouts[6] = {descriptorSetLayout_, descriptorSetLayout_, descriptorSetLayout_,
                                                 descriptorSetLayout_, frameSetLayout_, particleSet};
    VkPipelineLayoutCreateInfo layoutInfo{};
    layoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutInfo.setLayoutCount = 6;
    layoutInfo.pSetLayouts = setLayouts;
    layoutInfo.pushConstantRangeCount = 1;
    layoutInfo.pPushConstantRanges = &push;
    if (vkCreatePipelineLayout(device_, &layoutInfo, nullptr, &particleLayout_) != VK_SUCCESS) {
        error = "vkCreatePipelineLayout(particle scene) failed";
        return false;
    }
    const VkFormat formats[3] = {colour, motion, reactive};
    RemasterPipelines built;
    if (!createScenePipelines("scene_rm.vert.spv", "vfx_particle.frag", formats, 3, true, particleLayout_,
                              VK_SAMPLE_COUNT_1_BIT, built.opaque, built.alpha, built.additive, error,
                              std::span<const std::uint32_t>(kVfxParticleFragSpv))
        || built.alpha == VK_NULL_HANDLE || built.additive == VK_NULL_HANDLE) {
        particlePipelines_ = built;
        destroyParticleVfx();
        if (error.empty()) {
            error = "particle blend pipelines failed";
        }
        return false;
    }
    particlePipelines_ = built;
    logInfo("Vulkan remaster particle pipelines ready (soft, lit, billowing, emissive)");
    return true;
}

void VulkanScene::destroyParticleVfx()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (VkPipeline* pipeline : {&particlePipelines_.opaque, &particlePipelines_.alpha, &particlePipelines_.additive}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    if (particleLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, particleLayout_, nullptr);
        particleLayout_ = VK_NULL_HANDLE;
    }
    particleSet_ = VK_NULL_HANDLE;
    particleSettings_ = nullptr;
    particleHook_ = {};
}

// The relight material of a batch, packed for scene.frag (motion.w): the batch's texture index (>= 0) keeps the
// batch as the remaster draws it, else -(1 + roughness x 255 + 256 x metalness x 255). Roughness / metalness come
// from the material table (lane materials) where it knows the surface; for the Default records the relight
// defaults: rough dielectrics, a little smoother where retail gave the surface an environment map or bump specular.
// Lane worlds: a painted decal texture by its name (blaster holes, scorch, burns, stains, painted shade or shadow), the
// names the material maps' generator skips as decals (tools/pbr/pbr_gen.py).
bool VulkanScene::relightDecal(std::uint32_t texture) const
{
    if (scene_ == nullptr || texture >= scene_->textures.size()) {
        return false;
    }
    if (decalTextures_.size() != scene_->textures.size() || decalFor_ != scene_->relight.get()) {
        decalFor_ = scene_->relight.get();
        decalTextures_.assign(scene_->textures.size(), 0u);
        static const char* const kDecal[] = {"blas", "blst", "scorch", "burn", "decal", "stain", "blood", "shade", "shadow"};
        for (std::size_t i = 0; i < scene_->textures.size(); ++i) {
            const std::string name = lowerName(scene_->textures[i].name);
            for (const char* word : kDecal) {
                if (name.find(word) != std::string::npos) {
                    decalTextures_[i] = 1u;
                    break;
                }
            }
        }
    }
    return decalTextures_[texture] != 0u;
}

// Lane worlds: whether a texture is one of the relight block's "sand" list (cached per relight state).
bool VulkanScene::relightSand(std::uint32_t texture) const
{
    if (scene_ == nullptr || scene_->relight == nullptr || !scene_->relight->settings.sand) {
        return false;
    }
    if (sandFor_ != scene_->relight.get() || sandTextures_.size() != scene_->textures.size()) {
        sandFor_ = scene_->relight.get();
        const std::vector<std::string>& wanted = scene_->relight->settings.sand->textures;
        sandTextures_.assign(scene_->textures.size(), 0u);
        for (std::size_t i = 0; i < scene_->textures.size(); ++i) {
            const std::string name = lowerName(scene_->textures[i].name);
            sandTextures_[i] = std::find(wanted.begin(), wanted.end(), name) != wanted.end() ? 1u : 0u;
        }
    }
    return texture < sandTextures_.size() && sandTextures_[texture] != 0u;
}

float VulkanScene::relightMaterial(const kotor::TextureBatch& batch) const
{
    const float keep = static_cast<float>(batch.texture);
    if (scene_ == nullptr || scene_->relight == nullptr || kotor::batchShadeMode(batch) != 0.0f) {
        return keep;
    }
    const kotor::RelightSettings& settings = scene_->relight->settings;
    if (batch.room < 0 && !settings.creatures) {
        // Lane worlds: a time of day's night block relights them after sunset (Relight.h Night::objects).
        const std::optional<kotor::TimeOfDaySettings>& time = scene_->relight->timeOfDay;
        // Additive batches stay as they are: a lightsaber blade is its own light (relit, its self illumination fades
        // with the night's object floor and the blade went from blue to a dim pink).
        const bool night = time && time->night && time->night->objects && scene_->relight->sky.night > 0.0f;
        // Lane saber: at night a windscreen is relit as tinted glass (relight.glsl relightGlass), not as its painted
        // texture lit by the fill; by day retail's env maths already reads tinted and glossy.
        if (!night || batch.blend == kotor::BlendMode::Additive) {
            return keep;
        }
    }
    if (batch.room >= 0 && static_cast<std::size_t>(batch.room) < scene_->rooms.size()) {
        const std::string& name = scene_->rooms[static_cast<std::size_t>(batch.room)].room;
        if (name.size() > 4u && std::equal(name.end() - 4, name.end(), "_sky", [](char a, char b) {
                return std::tolower(static_cast<unsigned char>(a)) == b;
            })) {
            return keep; // the sky dome keeps its own light
        }
        // Lane worlds: a scene light file's listed sky rooms too (tat_m18aa's dome m18aa_05a: relit, one panel of
        // the painted sky turned grey-violet against the next).
        const kotor::SceneLight* file = scene_->sceneLight.get();
        if (file != nullptr && file->sky.roomsSet
            && std::any_of(file->sky.rooms.begin(), file->sky.rooms.end(), [&](const std::string& want) {
                   return want.size() == name.size()
                       && std::equal(want.begin(), want.end(), name.begin(), [](char a, char b) {
                              return std::tolower(static_cast<unsigned char>(a)) == std::tolower(static_cast<unsigned char>(b));
                          });
               })) {
            return keep;
        }
    }
    if (batch.texture < surfaceRecords_.size()
        && surfaceRecords_[batch.texture].surface == static_cast<std::uint32_t>(kotor::SurfaceClass::Sky)) {
        return keep; // Lane worlds: any sky-class surface (a dome model) keeps its own light
    }
    // Not in a scene with a night (time_of_day.night): Classic's daytime bake would glow on a moonlit wall.
    const bool hasNight = scene_->relight->timeOfDay && scene_->relight->timeOfDay->night;
    if (!hasNight && batch.room >= 0 && batch.blend == kotor::BlendMode::Alpha && batch.alphaRef <= 0.0f
        && relightDecal(batch.texture)) {
        // Lane worlds: a painted decal blended over a room (blaster holes, scorch, painted shade): retail darkens it
        // with its lightmap until it sinks into the wall. Relit as an albedo its pale rims lit up as cream splats on
        // tat_m18aa's sandcrawler (lta_blas01); it keeps Classic's light.
        return keep;
    }
    float roughness = settings.roughness;
    float metalness = settings.metalness;
    if (batch.texture < surfaceRecords_.size()
        && surfaceRecords_[batch.texture].source != static_cast<std::uint32_t>(kotor::SurfaceSource::Default)) {
        roughness = surfaceRecords_[batch.texture].roughness;
        metalness = surfaceRecords_[batch.texture].metalness;
    } else if (batch.room < 0) {
        // A creature, door or placeable texture the material table does not know: the file's defaults are for the
        // area's rooms (end_m01ab's glossy deck metal); on a character they made hair and clothes read as plastic.
        roughness = std::max(roughness, 0.8f);
        metalness = 0.0f;
    } else {
        // A room texture the material table does not know: rough and dielectric (docs/remaster/relight.md
        // "Material"). The file's `roughness` may only make it rougher and its `metalness` is not used: glossy
        // defaults (end_m01ab's roughness 0.2, metalness 0.7) put a shine on every rock, sand and bark the
        // classifier had no evidence for.
        roughness = std::max(roughness, 0.8f);
        metalness = 0.0f;
        const std::size_t realTextures = textures_.size() - 1u;
        if (batch.envmap < realTextures && batch.envMask) {
            roughness = 0.55f;
        } else if (batch.bumpmap < realTextures && batch.bumpSpecular > 0.0f) {
            roughness = 0.6f;
        }
    }
    const float r = std::round(std::clamp(roughness, 0.0f, 1.0f) * 255.0f);
    const float m = std::round(std::clamp(metalness, 0.0f, 1.0f) * 255.0f);
    // The emitter slot (updateLampGlow; 0 none) above: at most 128 x 65536 + 65535, exact in a float.
    const auto slot = lampSlot_.find(&batch);
    float emitter = slot != lampSlot_.end() ? static_cast<float>(slot->second) : 0.0f;
    // Lane worlds: a relight "sand" texture takes slot kRelightSandSlot (no lamp's: relight.glsl's grain shading).
    if (emitter == 0.0f && settings.sand && relightSand(batch.texture)) {
        emitter = static_cast<float>(kRelightSandSlot);
    }
    return -(1.0f + r + 256.0f * m + 65536.0f * emitter);
}

// Lane saber: a vehicle's or placeable's windscreen: the material table's glass under retail's env mask (the
// windscreen rule of kotor/SurfaceMaterial.cpp: plc_spdrwin01), drawn as a surface (not additive), on an object (a
// room's windows keep the room's relight).
bool VulkanScene::relitGlass(const kotor::TextureBatch& batch) const
{
    if (batch.room >= 0 || batch.blend == kotor::BlendMode::Additive || batch.texture >= surfaceRecords_.size()) {
        return false;
    }
    const kotor::GpuSurfaceMaterial& record = surfaceRecords_[batch.texture];
    return record.surface == static_cast<std::uint32_t>(kotor::SurfaceClass::Glass)
        && (record.flags & kotor::kSurfaceEnvMasked) != 0u && batch.envMask;
}

void VulkanScene::updateLampGlow()
{
    lampSlot_.clear();
    relightEmitters_.clear();
    emitterOverrides_.clear();
    if (scene_ == nullptr) {
        if (rt_ != nullptr) {
            rt_->setEmitterOverrides(nullptr);
        }
        return;
    }
    const kotor::SceneLight* file = scene_->sceneLight.get();
    const bool lamps = file != nullptr
        && std::any_of(file->lights.begin(), file->lights.end(),
                       [](const kotor::SceneLight::Light& light) { return kotor::lampSwitches(light); });
    const kotor::SkyState* sky = scene_->relight != nullptr ? &scene_->relight->sky : nullptr;
    bool full = false;
    const auto visit = [&](const kotor::TextureBatch& batch, kotor::Vec3 centre) {
        if (batch.texture >= scene_->textures.size() || batch.blend == kotor::BlendMode::Additive) {
            return;
        }
        float tableStrength = 0.0f;
        float tableThreshold = 0.0f;
        bool tableChroma = false;
        if (batch.texture < surfaceRecords_.size()) {
            const kotor::GpuSurfaceMaterial& record = surfaceRecords_[batch.texture];
            if (record.surface == static_cast<std::uint32_t>(kotor::SurfaceClass::Sky)) {
                return; // the sky dome never glows
            }
            if (record.emission != 0u) {
                const std::array<float, 2> emission = kotor::unpackEmission(record.emission);
                tableStrength = emission[0];
                tableThreshold = emission[1];
                tableChroma = (record.flags & kotor::kSurfaceEmitChroma) != 0u;
            }
        }
        if (!lamps && tableStrength <= 0.0f) {
            return;
        }
        std::string name = scene_->textures[batch.texture].name;
        for (char& ch : name) {
            ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
        }
        const std::optional<kotor::LampGlow> glow =
            kotor::lampGlowFor(lamps ? file : nullptr, name, centre, tableStrength, tableThreshold, tableChroma);
        if (!glow) {
            return;
        }
        const float now = sky != nullptr ? kotor::lampGlowStrength(*glow, file, *sky, scene_->clock)
                                          : kotor::lampGlowFlicker(*glow, file, scene_->clock);
        if (!glow->lamps.empty() || glow->strength != tableStrength) {
            emitterOverrides_[&batch] = {now, glow->threshold, glow->chroma};
        }
        if (relightEmitters_.size() < kRelightEmitters) {
            relightEmitters_.push_back({now, glow->threshold, glow->chroma ? 1.0f : 0.0f, 0.0f});
            lampSlot_[&batch] = static_cast<std::uint32_t>(relightEmitters_.size());
        } else {
            full = true;
        }
    };
    for (const GpuMesh& mesh : meshes_) {
        const kotor::Vec3 at = mesh.entity < scene_->entities.size() ? scene_->entities[mesh.entity].position : kotor::Vec3{};
        for (const kotor::TextureBatch& batch : mesh.batches) {
            visit(batch, mesh.entity == UINT32_MAX ? batch.center : at);
        }
    }
    if (full && !lampGlowFullLogged_) {
        lampGlowFullLogged_ = true;
        logWarn(concat("remaster emitters: more glowing batches than the relight block holds (", kRelightEmitters,
                       "); the rest stay dark in relit frames"));
    }
    if (rt_ != nullptr) {
        rt_->setEmitterOverrides(emitterOverrides_.empty() ? nullptr : &emitterOverrides_);
    }
}

void VulkanScene::destroyRayTracing()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    for (VkPipeline* pipeline : {&rtPipelines_.opaque, &rtPipelines_.alpha, &rtPipelines_.additive}) {
        if (*pipeline != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, *pipeline, nullptr);
            *pipeline = VK_NULL_HANDLE;
        }
    }
    if (rtLayout_ != VK_NULL_HANDLE) {
        vkDestroyPipelineLayout(device_, rtLayout_, nullptr);
        rtLayout_ = VK_NULL_HANDLE;
    }
    rtPrepared_ = false;
}

void VulkanScene::syncRayTracingTextures()
{
    std::vector<VkImageView> views;
    std::vector<VkSampler> samplers;
    views.reserve(textures_.size());
    samplers.reserve(textures_.size());
    for (const GpuTexture& texture : textures_) {
        views.push_back(texture.view);
        samplers.push_back(texture.sampler != VK_NULL_HANDLE ? texture.sampler : sampler_);
    }
    rt_->setTextures(views, samplers);
}

// The meshes the acceleration structures hold: what recordMeshes would draw this frame (visible,
// alive or a corpse, not an effect model or a distortion pass), VIS ignored, since rays see past
// what the camera's room shows.
std::vector<RemasterInstance> VulkanScene::collectInstances(bool rayBuffers) const
{
    std::vector<RemasterInstance> out;
    out.reserve(meshes_.size());
    for (const GpuMesh& mesh : meshes_) {
        // A mesh uploaded before ray tracing was on has no device addresses: building from it would read
        // through an invalid address. (Rasterising it, as the sun shadow map does, needs none.)
        if (!mesh.visible || mesh.fx || mesh.vertexBuffer == VK_NULL_HANDLE || mesh.indexBuffer == VK_NULL_HANDLE
            || (rayBuffers && !mesh.rtBuffers) || distorted(mesh)) {
            continue;
        }
        RemasterInstance instance;
        instance.vertexBuffer = mesh.vertexBuffer;
        instance.vertexIdentity = mesh.vertexRingOn ? mesh.vertexRing[0] : VK_NULL_HANDLE;
        instance.indexBuffer = mesh.indexBuffer;
        instance.vertexCount = static_cast<std::uint32_t>(mesh.vertexBytes / sizeof(kotor::SceneVertex));
        instance.revision = mesh.revision;
        instance.batches = &mesh.batches;
        // The CPU copy: meshes_[0] is Scene::vertices / indices, meshes_[i] is Scene::entityMeshes[i - 1]
        // (upload and syncMeshes keep both lists in step).
        const std::size_t meshIndex = static_cast<std::size_t>(&mesh - meshes_.data());
        if (scene_ != nullptr) {
            if (meshIndex == 0) {
                instance.vertices = &scene_->vertices;
                instance.indices = &scene_->indices;
            } else if (meshIndex - 1u < scene_->entityMeshes.size()) {
                instance.vertices = &scene_->entityMeshes[meshIndex - 1u].vertices;
                instance.indices = &scene_->entityMeshes[meshIndex - 1u].indices;
            }
        }
        // What the index buffer holds (the room mesh does not keep indexCount; its CPU copy does).
        instance.indexCount = static_cast<std::uint32_t>(
            mesh.indexCount != 0 ? mesh.indexCount : (meshIndex == 0 && scene_ != nullptr ? scene_->indices.size() : 0u));
        instance.model = {1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f,
                          0.0f, 0.0f, 1.0f, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f};
        instance.batchBoxes = meshIndex == 0 ? &mesh.cullBoxes : nullptr;
        instance.meshBox = mesh.meshBox;
        if (mesh.entity == UINT32_MAX) {
            // The area's rooms: one static BLAS. Other meshes without an entity (rooms that move with
            // scriptloop clips, animated room parts) have their own, refitted when they animate.
            instance.key = meshIndex == 0 ? VulkanRemaster::kStaticKey : mesh.uid;
            instance.dynamic = meshIndex != 0 && mesh.animated;
        } else {
            if (scene_ == nullptr || mesh.entity >= scene_->entities.size()) {
                continue;
            }
            const kotor::Entity& entity = scene_->entities[mesh.entity];
            if (entity.dead && !entity.corpse()) {
                continue;
            }
            const float c = std::cos(entity.drawBearing());
            const float s = std::sin(entity.drawBearing());
            instance.model[0] = c;
            instance.model[1] = s;
            instance.model[4] = -s;
            instance.model[5] = c;
            instance.model[12] = entity.position.x;
            instance.model[13] = entity.position.y;
            instance.model[14] = entity.position.z;
            instance.key = mesh.uid;
            instance.dynamic = true;
            instance.creature = entity.kind == kotor::EntityKind::Creature;
        }
        out.push_back(instance);
    }
    return out;
}

void VulkanScene::prepareRayTracing(VkCommandBuffer commandBuffer, const SceneCamera& camera, VkExtent2D extent)
{
    rtPrepared_ = false;
    if (rt_ == nullptr || !rt_->ready() || motion_ == nullptr || scene_ == nullptr || meshes_.empty()
        || pipeline_ == VK_NULL_HANDLE || (rt_->modes().sceneVariant() && rtPipelines_.opaque == VK_NULL_HANDLE)) {
        return;
    }
    const std::vector<RemasterInstance> instances = collectRayTracingInstances();
    rt_->setSurfaceTable(surfaceAddress_);
    rt_->setSurfaceRecords(&surfaceRecords_);
    rt_->prepare(commandBuffer, *scene_, camera, extent, motion_->viewProjection, motion_->previous, motion_->cut,
                 instances, shadowFocus_);
    rtPrepared_ = rt_->prepared();
    if (rtPrepared_ && rt_->screenReady()) {
        rt_->beginGBuffer(commandBuffer);
        phase_ = Phase::GBuffer;
        const float aspect = extent.height > 0 ? static_cast<float>(extent.width) / extent.height : 1.0f;
        recordMeshes(commandBuffer, camera, aspect, nullptr);
        phase_ = Phase::All;
        if (waterOn_ && waterLayerHook_ && rt_->modes().tracedScene()) {
            waterLayerHook_(commandBuffer, false);
        }
        rt_->endGBuffer(commandBuffer);
        gpuProfiler().mark(commandBuffer, "gbuffer");
        if (rt_->mirrorReady()) {
            rt_->beginMirror(commandBuffer);
            phase_ = Phase::Mirror;
            recordMeshes(commandBuffer, camera, aspect, nullptr);
            phase_ = Phase::All;
            if (waterOn_ && waterLayerHook_) {
                waterLayerHook_(commandBuffer, true);
            }
            rt_->endGBuffer(commandBuffer);
            gpuProfiler().mark(commandBuffer, "mirror");
        }
        rt_->traceScreen(commandBuffer);
    }
    // With --rt-shadows / --rt-reflections the scene variant reads what traceScreen traced: without it this
    // frame (no G-buffer: a resize pending, the first frames), the remaster pipelines draw the scene.
    rtPrepared_ = rtPrepared_ && rt_->sceneInputsReady();
}

bool VulkanScene::distorted(const GpuMesh& mesh) const
{
    return !mesh.fx && mesh.entity != UINT32_MAX
        && std::find(distortEntities_.begin(), distortEntities_.end(), mesh.entity) != distortEntities_.end();
}

bool VulkanScene::distortionVisible() const
{
    if (distortEntities_.empty()) {
        return false;
    }
    return std::any_of(meshes_.begin(), meshes_.end(),
                       [&](const GpuMesh& mesh) { return mesh.visible && distorted(mesh); });
}

void VulkanScene::drawDistortion(VkCommandBuffer commandBuffer, const SceneCamera& camera, VkExtent2D extent,
                                 VkImageView frameCopy)
{
    // The GL twin is GlScene::applyDistortion (retail 004331d0 / 00432d70 after 004503a0).
    if (pipeline_ == VK_NULL_HANDLE || frameCopy == VK_NULL_HANDLE || scene_ == nullptr || textures_.empty()
        || extent.width == 0 || extent.height == 0) {
        return;
    }
    if (distortPool_ == VK_NULL_HANDLE) {
        VkDescriptorPoolSize size{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 1};
        VkDescriptorPoolCreateInfo poolInfo{};
        poolInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
        poolInfo.maxSets = 1;
        poolInfo.poolSizeCount = 1;
        poolInfo.pPoolSizes = &size;
        if (vkCreateDescriptorPool(device_, &poolInfo, nullptr, &distortPool_) != VK_SUCCESS) {
            return;
        }
        VkDescriptorSetAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        allocate.descriptorPool = distortPool_;
        allocate.descriptorSetCount = 1;
        allocate.pSetLayouts = &descriptorSetLayout_;
        if (vkAllocateDescriptorSets(device_, &allocate, &distortSet_) != VK_SUCCESS) {
            return;
        }
    }
    if (distortView_ != frameCopy) {
        // The copy is remade on a resize, after the device has gone idle.
        VkDescriptorImageInfo image{sampler_, frameCopy, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL};
        VkWriteDescriptorSet write{};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = distortSet_;
        write.dstBinding = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &image;
        vkUpdateDescriptorSets(device_, 1, &write, 0, nullptr);
        distortView_ = frameCopy;
    }
    const float aspect = static_cast<float>(extent.width) / static_cast<float>(extent.height);
    Mat4 projection = perspective(camera.fovYDegrees, aspect, camera.nearClip, camera.farClip);
    projection.m[5] = -projection.m[5];
    const Mat4 viewProjection = multiply(projection, lookAt(camera.eye, camera.forward, camera.up));
    PushConstants push;
    if (motion_ != nullptr) {
        const VkDescriptorSet frameSet = frameSet_;
        const std::uint32_t dynamicOffset = static_cast<std::uint32_t>(frameStride_ * motionSlot_);
        vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, remasterLayout_, 4, 1, &frameSet, 1,
                                &dynamicOffset);
    } else {
        std::memcpy(push.viewProjection, viewProjection.m, sizeof(push.viewProjection));
    }
    push.eye[0] = camera.eye.x; push.eye[1] = camera.eye.y; push.eye[2] = camera.eye.z;
    push.lightPositions[0] = 1.0f / static_cast<float>(extent.width);
    push.lightPositions[1] = 1.0f / static_cast<float>(extent.height);
    push.lightPositions[2] = distortPhase_;
    vkCmdBindPipeline(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, motion_ != nullptr ? remaster_.opaque : pipeline_);
    vkCmdSetDepthWriteEnable(commandBuffer, VK_TRUE);
    vkCmdSetDepthTestEnable(commandBuffer, VK_TRUE);
    const VkDescriptorSet white = textures_.back().descriptor;
    for (GpuMesh& mesh : meshes_) {
        if (!mesh.visible || !distorted(mesh) || mesh.vertexBuffer == VK_NULL_HANDLE
            || mesh.indexBuffer == VK_NULL_HANDLE || mesh.entity >= scene_->entities.size()) {
            continue;
        }
        const kotor::Entity& entity = scene_->entities[mesh.entity];
        if (entity.dead && !entity.corpse()) {
            continue;
        }
        const float c = std::cos(entity.drawBearing());
        const float s = std::sin(entity.drawBearing());
        const float model[16] = {c, s, 0.0f, 0.0f, -s, c, 0.0f, 0.0f, 0.0f, 0.0f, 1.0f, 0.0f,
                                 entity.position.x, entity.position.y, entity.position.z, 1.0f};
        setModelRows(push.modelRows, model);
        bindMeshVertices(commandBuffer, mesh, push, model);
        vkCmdBindIndexBuffer(commandBuffer, mesh.indexBuffer, 0, VK_INDEX_TYPE_UINT32);
        for (const kotor::TextureBatch& batch : mesh.batches) {
            if (batch.shell != 0u || batch.texture + 1u >= textures_.size() || batch.indexCount == 0) {
                continue;
            }
            const kotor::BatchUv uv = kotor::batchUvAt(batch, scene_->clock);
            push.uv[0] = uv.scaleU; push.uv[1] = uv.scaleV; push.uv[2] = uv.offsetU; push.uv[3] = uv.offsetV;
            push.params[0] = kotor::batchAlphaRef(batch, camera.eye);
            push.params[1] = 0.0f;
            push.params[2] = 0.0f;
            push.params[3] = 4.0f;
            push.lightColours[3] = 0u;
            vkCmdPushConstants(commandBuffer, activeLayout(), VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT,
                               0, sizeof(push), &push);
            vkCmdSetCullMode(commandBuffer, batch.twoSided ? VK_CULL_MODE_NONE : VK_CULL_MODE_BACK_BIT);
            const VkDescriptorSet sets[4] = {textures_[batch.texture].descriptor, white, distortSet_, white};
            vkCmdBindDescriptorSets(commandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, activeLayout(), 0, 4, sets, 0,
                                    nullptr);
            vkCmdDrawIndexed(commandBuffer, batch.indexCount, 1, batch.firstIndex, 0, 0);
        }
    }
}

} // namespace ke
