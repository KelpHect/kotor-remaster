#include "render/BackendFactory.h"
#include "render/Backend.h"
#include "render/Bmp.h"
#include "render/VulkanScene.h"
#include "render/VulkanFrame.h"
#include "render/VulkanFrameGen.h"
#include "render/GpuFatal.h"
#include "render/GpuSafety.h"
#include "render/VulkanGuards.h"
#include "render/GpuProfiler.h"
#include "render/VulkanFsr.h"
#include "render/VulkanRemaster.h"
#include "render/DisplayHdr.h"
#include "render/VulkanMemoryBudget.h"
#include "render/VulkanPost.h"
#include "render/VulkanDof.h"
#include "render/VulkanPostFx.h"
#include "render/VulkanAtmosphere.h"
#include "render/VulkanHeatHaze.h"
#include "render/VulkanParticleVfx.h"
#include "render/VulkanWater.h"
#include "render/VulkanRelight.h"
#include "render/VulkanUiShaders.h"
#include "core/Log.h"
#include "kotor/SceneLight.h"

#include "imgui.h"
#include "imgui_impl_sdl3.h"
#include "imgui_impl_vulkan.h"

#include <SDL3/SDL.h>

#include <volk.h>
#include <SDL3/SDL_vulkan.h>

#include <algorithm>
#include <array>
#include <deque>
#include <functional>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <limits>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

namespace ke {

#if KE_ENABLE_VULKAN

namespace {

constexpr std::uint32_t kMaxFramesInFlight = 2;

// The UI's additive pipeline. ImGui owns its main pipeline and pipeline layout, so the additive
// twin is built the first time a draw callback runs (the layout is only handed out then) from the
// same vertex layout, descriptor layout and render target format. Blend (SRC_ALPHA, ONE) is retail's
// `blending additive` (0047af70, factor table at 0073f270).
struct UiAdditive {
    VkDevice device = VK_NULL_HANDLE;
    VkFormat format = VK_FORMAT_UNDEFINED;
    VkPipeline pipeline = VK_NULL_HANDLE;
    bool failed = false;
} g_uiAdditive;

VkPipeline createUiAdditivePipeline(VkDevice device, VkFormat format, VkPipelineLayout layout)
{
    VkShaderModuleCreateInfo moduleInfo{};
    moduleInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    moduleInfo.codeSize = sizeof(kUiVertSpv);
    moduleInfo.pCode = kUiVertSpv;
    VkShaderModule vertex = VK_NULL_HANDLE;
    VkShaderModule fragment = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device, &moduleInfo, nullptr, &vertex) != VK_SUCCESS) {
        return VK_NULL_HANDLE;
    }
    moduleInfo.codeSize = sizeof(kUiFragSpv);
    moduleInfo.pCode = kUiFragSpv;
    if (vkCreateShaderModule(device, &moduleInfo, nullptr, &fragment) != VK_SUCCESS) {
        vkDestroyShaderModule(device, vertex, nullptr);
        return VK_NULL_HANDLE;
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

    VkVertexInputBindingDescription binding{};
    binding.stride = sizeof(ImDrawVert);
    binding.inputRate = VK_VERTEX_INPUT_RATE_VERTEX;
    VkVertexInputAttributeDescription attributes[3]{};
    attributes[0] = {0, 0, VK_FORMAT_R32G32_SFLOAT, static_cast<std::uint32_t>(offsetof(ImDrawVert, pos))};
    attributes[1] = {1, 0, VK_FORMAT_R32G32_SFLOAT, static_cast<std::uint32_t>(offsetof(ImDrawVert, uv))};
    attributes[2] = {2, 0, VK_FORMAT_R8G8B8A8_UNORM, static_cast<std::uint32_t>(offsetof(ImDrawVert, col))};
    VkPipelineVertexInputStateCreateInfo vertexInput{};
    vertexInput.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInput.vertexBindingDescriptionCount = 1;
    vertexInput.pVertexBindingDescriptions = &binding;
    vertexInput.vertexAttributeDescriptionCount = 3;
    vertexInput.pVertexAttributeDescriptions = attributes;

    VkPipelineInputAssemblyStateCreateInfo assembly{};
    assembly.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    assembly.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkPipelineViewportStateCreateInfo viewportState{};
    viewportState.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewportState.viewportCount = 1;
    viewportState.scissorCount = 1;
    VkPipelineRasterizationStateCreateInfo raster{};
    raster.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    raster.polygonMode = VK_POLYGON_MODE_FILL;
    raster.cullMode = VK_CULL_MODE_NONE;
    raster.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
    raster.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo multisample{};
    multisample.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisample.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
    VkPipelineDepthStencilStateCreateInfo depth{};
    depth.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;

    VkPipelineColorBlendAttachmentState attachment{};
    attachment.blendEnable = VK_TRUE;
    attachment.srcColorBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
    attachment.dstColorBlendFactor = VK_BLEND_FACTOR_ONE;
    attachment.colorBlendOp = VK_BLEND_OP_ADD;
    attachment.srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
    attachment.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    attachment.alphaBlendOp = VK_BLEND_OP_ADD;
    attachment.colorWriteMask = VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT
        | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
    VkPipelineColorBlendStateCreateInfo blend{};
    blend.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    blend.attachmentCount = 1;
    blend.pAttachments = &attachment;

    const VkDynamicState dynamicStates[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo dynamic{};
    dynamic.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamic.dynamicStateCount = 2;
    dynamic.pDynamicStates = dynamicStates;

    VkPipelineRenderingCreateInfo rendering{};
    rendering.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rendering.colorAttachmentCount = 1;
    rendering.pColorAttachmentFormats = &format;

    VkGraphicsPipelineCreateInfo create{};
    create.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    create.pNext = &rendering;
    create.stageCount = 2;
    create.pStages = stages;
    create.pVertexInputState = &vertexInput;
    create.pInputAssemblyState = &assembly;
    create.pViewportState = &viewportState;
    create.pRasterizationState = &raster;
    create.pMultisampleState = &multisample;
    create.pDepthStencilState = &depth;
    create.pColorBlendState = &blend;
    create.pDynamicState = &dynamic;
    create.layout = layout;
    VkPipeline pipeline = VK_NULL_HANDLE;
    if (vkCreateGraphicsPipelines(device, VK_NULL_HANDLE, 1, &create, nullptr, &pipeline) != VK_SUCCESS) {
        pipeline = VK_NULL_HANDLE;
    }
    vkDestroyShaderModule(device, vertex, nullptr);
    vkDestroyShaderModule(device, fragment, nullptr);
    return pipeline;
}

void vulkanUiAdditive(const ImDrawList*, const ImDrawCmd*)
{
    auto* state = static_cast<ImGui_ImplVulkan_RenderState*>(ImGui::GetPlatformIO().Renderer_RenderState);
    if (state == nullptr || g_uiAdditive.device == VK_NULL_HANDLE || g_uiAdditive.failed) {
        return;
    }
    if (g_uiAdditive.pipeline == VK_NULL_HANDLE) {
        g_uiAdditive.pipeline =
            createUiAdditivePipeline(g_uiAdditive.device, g_uiAdditive.format, state->PipelineLayout);
        if (g_uiAdditive.pipeline == VK_NULL_HANDLE) {
            g_uiAdditive.failed = true;
            logError("Vulkan additive UI pipeline creation failed; additive art draws with straight alpha");
            return;
        }
    }
    vkCmdBindPipeline(state->CommandBuffer, VK_PIPELINE_BIND_POINT_GRAPHICS, g_uiAdditive.pipeline);
}

std::string apiVersionString(std::uint32_t version)
{
    return concat(VK_API_VERSION_MAJOR(version), ".", VK_API_VERSION_MINOR(version), ".",
                  VK_API_VERSION_PATCH(version));
}

const char* resultName(VkResult result)
{
    switch (result) {
    case VK_SUCCESS:
        return "VK_SUCCESS";
    case VK_NOT_READY:
        return "VK_NOT_READY";
    case VK_TIMEOUT:
        return "VK_TIMEOUT";
    case VK_ERROR_OUT_OF_HOST_MEMORY:
        return "VK_ERROR_OUT_OF_HOST_MEMORY";
    case VK_ERROR_OUT_OF_DEVICE_MEMORY:
        return "VK_ERROR_OUT_OF_DEVICE_MEMORY";
    case VK_ERROR_INITIALIZATION_FAILED:
        return "VK_ERROR_INITIALIZATION_FAILED";
    case VK_ERROR_DEVICE_LOST:
        return "VK_ERROR_DEVICE_LOST";
    case VK_ERROR_LAYER_NOT_PRESENT:
        return "VK_ERROR_LAYER_NOT_PRESENT";
    case VK_ERROR_EXTENSION_NOT_PRESENT:
        return "VK_ERROR_EXTENSION_NOT_PRESENT";
    case VK_ERROR_SURFACE_LOST_KHR:
        return "VK_ERROR_SURFACE_LOST_KHR";
    case VK_ERROR_OUT_OF_DATE_KHR:
        return "VK_ERROR_OUT_OF_DATE_KHR";
    case VK_SUBOPTIMAL_KHR:
        return "VK_SUBOPTIMAL_KHR";
    default:
        return "VK_ERROR_<other>";
    }
}

std::string formatName(VkFormat format)
{
    switch (format) {
    case VK_FORMAT_B8G8R8A8_SRGB:
        return "VK_FORMAT_B8G8R8A8_SRGB";
    case VK_FORMAT_B8G8R8A8_UNORM:
        return "VK_FORMAT_B8G8R8A8_UNORM";
    case VK_FORMAT_R8G8B8A8_SRGB:
        return "VK_FORMAT_R8G8B8A8_SRGB";
    case VK_FORMAT_R8G8B8A8_UNORM:
        return "VK_FORMAT_R8G8B8A8_UNORM";
    case VK_FORMAT_A2B10G10R10_UNORM_PACK32:
        return "VK_FORMAT_A2B10G10R10_UNORM_PACK32";
    default:
        return concat("VkFormat(", static_cast<int>(format), ")");
    }
}

const char* presentModeName(VkPresentModeKHR mode)
{
    switch (mode) {
    case VK_PRESENT_MODE_IMMEDIATE_KHR:
        return "IMMEDIATE";
    case VK_PRESENT_MODE_MAILBOX_KHR:
        return "MAILBOX";
    case VK_PRESENT_MODE_FIFO_KHR:
        return "FIFO";
    case VK_PRESENT_MODE_FIFO_RELAXED_KHR:
        return "FIFO_RELAXED";
    default:
        return "OTHER";
    }
}

// HDR swapchain pixels to an 8-bit sRGB preview (screenshots, captures): PQ or scRGB to nits, Rec.2020 back to
// Rec.709 unless the wide-gamut option put 709 values in directly, then paper white = 1.0, sRGB encoded.
float pqToNits(float code)
{
    const float m1 = 0.1593017578125f;
    const float m2 = 78.84375f;
    const float c1 = 0.8359375f;
    const float c2 = 18.8515625f;
    const float c3 = 18.6875f;
    const float e = std::pow(std::clamp(code, 0.0f, 1.0f), 1.0f / m2);
    return 10000.0f * std::pow(std::max(e - c1, 0.0f) / (c2 - c3 * e), 1.0f / m1);
}

float halfToFloat(std::uint16_t h)
{
    const std::uint32_t sign = (h >> 15) & 1u;
    const std::uint32_t exponent = (h >> 10) & 31u;
    const std::uint32_t mantissa = h & 1023u;
    float value = 0.0f;
    if (exponent == 0) {
        value = std::ldexp(static_cast<float>(mantissa), -24);
    } else if (exponent == 31) {
        value = mantissa != 0 ? 0.0f : 65504.0f;
    } else {
        value = std::ldexp(static_cast<float>(mantissa + 1024u), static_cast<int>(exponent) - 25);
    }
    return sign != 0 ? -value : value;
}

std::uint8_t srgbByte(float linear)
{
    const float c = std::clamp(linear, 0.0f, 1.0f);
    const float encoded = c <= 0.0031308f ? 12.92f * c : 1.055f * std::pow(c, 1.0f / 2.4f) - 0.055f;
    return static_cast<std::uint8_t>(std::lround(encoded * 255.0f));
}

void hdrToPreview(const std::vector<std::uint8_t>& raw, int mode, bool wideGamut, float paperWhite,
                  std::vector<std::uint8_t>& rgba)
{
    const std::size_t pixels = raw.size() / (mode == 2 ? 8u : 4u);
    rgba.assign(pixels * 4u, 255u);
    for (std::size_t i = 0; i < pixels; ++i) {
        float r = 0.0f;
        float g = 0.0f;
        float b = 0.0f;
        if (mode == 2) {
            std::uint16_t h[4];
            std::memcpy(h, raw.data() + i * 8u, 8u);
            r = halfToFloat(h[0]) * 80.0f;
            g = halfToFloat(h[1]) * 80.0f;
            b = halfToFloat(h[2]) * 80.0f;
        } else {
            std::uint32_t p = 0;
            std::memcpy(&p, raw.data() + i * 4u, 4u);
            const float r2020 = pqToNits(static_cast<float>(p & 1023u) / 1023.0f);
            const float g2020 = pqToNits(static_cast<float>((p >> 10) & 1023u) / 1023.0f);
            const float b2020 = pqToNits(static_cast<float>((p >> 20) & 1023u) / 1023.0f);
            if (wideGamut) {
                r = r2020;
                g = g2020;
                b = b2020;
            } else {
                r = 1.6604910f * r2020 - 0.5876411f * g2020 - 0.0728499f * b2020;
                g = -0.1245505f * r2020 + 1.1328999f * g2020 - 0.0083494f * b2020;
                b = -0.0181508f * r2020 - 0.1005789f * g2020 + 1.1187297f * b2020;
            }
        }
        rgba[i * 4u + 0u] = srgbByte(r / paperWhite);
        rgba[i * 4u + 1u] = srgbByte(g / paperWhite);
        rgba[i * 4u + 2u] = srgbByte(b / paperWhite);
    }
}

VKAPI_ATTR VkBool32 VKAPI_CALL debugCallback(VkDebugUtilsMessageSeverityFlagBitsEXT severity,
                                             VkDebugUtilsMessageTypeFlagsEXT,
                                             const VkDebugUtilsMessengerCallbackDataEXT* data,
                                             void*)
{
    if (data != nullptr && data->pMessage != nullptr) {
        if (severity >= VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT) {
            logWarn(concat("Vulkan validation: ", data->pMessage));
        } else {
            logInfo(concat("Vulkan validation: ", data->pMessage));
        }
    }
    return VK_FALSE;
}

bool hasExtension(const std::vector<VkExtensionProperties>& extensions, const char* name)
{
    return std::any_of(extensions.begin(), extensions.end(), [name](const VkExtensionProperties& ext) {
        return std::strcmp(ext.extensionName, name) == 0;
    });
}

VkCompositeAlphaFlagBitsKHR pickCompositeAlpha(VkCompositeAlphaFlagsKHR supported)
{
    constexpr std::array<VkCompositeAlphaFlagBitsKHR, 4> candidates{
        VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR,
        VK_COMPOSITE_ALPHA_PRE_MULTIPLIED_BIT_KHR,
        VK_COMPOSITE_ALPHA_POST_MULTIPLIED_BIT_KHR,
        VK_COMPOSITE_ALPHA_INHERIT_BIT_KHR};
    for (const VkCompositeAlphaFlagBitsKHR candidate : candidates) {
        if ((supported & candidate) != 0) {
            return candidate;
        }
    }
    return VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR;
}

class VulkanBackend final : public IRenderBackend {
public:
    ~VulkanBackend() override { shutdown(); }

    const char* name() const noexcept override { return "vulkan"; }

    bool initialize(SDL_Window* window, const Options& options, std::string& error) override
    {
        window_ = window;
        options_ = options;
        captureArmed_ = options.hidden || !options.screenshot.empty();

        if (volkInitialize() != VK_SUCCESS) {
            error =
                "Vulkan loader unavailable (volkInitialize failed). Install or repair the Vulkan "
                "runtime so vulkan-1.dll can be loaded.";
            return false;
        }

        if (!createInstance(error)) {
            return false;
        }
        if (!createSurface(error)) {
            return false;
        }
        if (!pickPhysicalDevice(error)) {
            return false;
        }
        // GPU safety (render/GpuSafety.h): known-bad driver combinations are refused, then the crash marker
        // names every feature about to run before the device is created for them.
        applyGpuBlocklist();
        gpuSentinel().arm(gpuFeaturesOf(options_.remaster), "startup");
        if (!createDevice(error)) {
            return false;
        }
        if (!createCommandResources(error)) {
            return false;
        }
        if (!createFrameSync(error)) {
            return false;
        }
        if (hdrInstance_) {
            display_ = queryDisplayHdr(window_);
            logInfo(concat("Display HDR: ", display_.known ? display_.name : std::string("unknown"), " hdr ",
                           display_.hdrActive, " min ", display_.minNits, " peak ", display_.maxNits, " full frame ",
                           display_.maxFullFrameNits, " nits"));
        }
        if (!createSwapchain(error)) {
            return false;
        }

        std::string sceneError;
        VulkanScene::Quality quality;
        quality.msaa = options.remaster.msaa;
        quality.anisotropy = options.remaster.anisotropyLevel(); // 16x with the remaster on unless set
        quality.msaaFallback = options.remaster.postFalls("msaa");
        quality.anisotropyFallback = !anisotropyEnabled_; // absent on the device, or --remaster-post-fallback
        sceneRenderer_.setQuality(quality);
        if (sceneRenderer_.initialize(device_, physicalDevice_, commandPool_, graphicsQueue_, format_, sceneError)) {
            sceneReady_ = true;
            std::string resizeError;
            sceneRenderer_.resize(extent_, resizeError);
            if (!resizeError.empty()) {
                logError(concat("Vulkan scene depth initialization failed: ", resizeError));
            }
            std::string postError;
            if (postRenderer_.initialize(device_, physicalDevice_, commandPool_, graphicsQueue_,
                                         format_, postError)) {
                std::string postResizeError;
                postRenderer_.resize(extent_, postResizeError);
                if (!postResizeError.empty()) {
                    logError(concat("Vulkan video effect target failed: ", postResizeError));
                }
            } else {
                logWarn(concat("Vulkan video effect pass unavailable: ", postError));
            }
        } else {
            logWarn(concat("Vulkan scene renderer unavailable; HUD-only: ", sceneError));
        }
        if (sceneReady_ && options_.remaster.enabled && remasterDevice_) {
            remaster_ = options_.remaster;
            sceneRenderer_.setViewCulling(remaster_.culling);
            rayTracing_.setRtCulling(remaster_.culling);
            enableRemasterFrame();
            initializeRayTracing();
            if (remasterAvailable_) {
                // Per-pass GPU time limits (render/VulkanGuards.h); the Classic frame never records them.
                watchdog_.initialize(device_, physicalDevice_, graphicsFamily_, kMaxFramesInFlight, cpuDevice_);
                if (options_.perfLog > 0) {
                    gpuProfiler().initialize(device_, physicalDevice_, kMaxFramesInFlight,
                                             static_cast<std::uint32_t>(options_.perfLog));
                }
            }
        } else if (options_.remaster.rayTracing.anyAsked()) {
            logWarn("remaster: ray tracing / shadow maps asked without the remaster frame (--remaster); Classic look");
        }

        if (options.gpuTimes) {
            VkPhysicalDeviceProperties properties{};
            vkGetPhysicalDeviceProperties(physicalDevice_, &properties);
            timestampPeriod_ = properties.limits.timestampPeriod;
            VkQueryPoolCreateInfo queryInfo{};
            queryInfo.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
            queryInfo.queryType = VK_QUERY_TYPE_TIMESTAMP;
            queryInfo.queryCount = 2u * kMaxFramesInFlight;
            if (properties.limits.timestampComputeAndGraphics != VK_TRUE
                || vkCreateQueryPool(device_, &queryInfo, nullptr, &gpuTimes_) != VK_SUCCESS) {
                gpuTimes_ = VK_NULL_HANDLE;
                logWarn("--gpu-times: timestamps unavailable");
            }
        }
        info_.name = "vulkan";
        info_.apiVersion = concat("instance ", apiVersionString(instanceApiVersion_), " / device ",
                                  apiVersionString(deviceApiVersion_));
        info_.device = concat(deviceName_, " [", deviceTypeName_, "]");
        initialized_ = true;
        return true;
    }

    bool initializeImGui(SDL_Window* window, std::string& error) override
    {
        if (!ImGui_ImplSDL3_InitForVulkan(window)) {
            error = "ImGui_ImplSDL3_InitForVulkan failed";
            return false;
        }
        platformInitialized_ = true;

        ImGui_ImplVulkan_InitInfo initInfo{};
        initInfo.ApiVersion = instanceApiVersion_;
        initInfo.Instance = instance_;
        initInfo.PhysicalDevice = physicalDevice_;
        initInfo.Device = device_;
        initInfo.QueueFamily = graphicsFamily_;
        initInfo.Queue = graphicsQueue_;
        initInfo.DescriptorPool = VK_NULL_HANDLE;
        // One descriptor set per registered texture: the shipped screens' art (every frame,
        // icon, portrait and font page the painter caches) outgrows a small pool, after which
        // AddTexture fails and the art is missing. Sets are small; leave plenty of room.
        initInfo.DescriptorPoolSize = 2048;
        initInfo.MinImageCount = 2;
        initInfo.ImageCount = static_cast<std::uint32_t>(swapchainImages_.size());
        initInfo.PipelineCache = VK_NULL_HANDLE;
        initInfo.UseDynamicRendering = true;
        initInfo.PipelineInfoMain.MSAASamples = VK_SAMPLE_COUNT_1_BIT;
        initInfo.PipelineInfoMain.PipelineRenderingCreateInfo.sType =
            VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
        initInfo.PipelineInfoMain.PipelineRenderingCreateInfo.colorAttachmentCount = 1;
        initInfo.PipelineInfoMain.PipelineRenderingCreateInfo.pColorAttachmentFormats = &uiFormat_;
        initInfo.Allocator = nullptr;
        initInfo.CheckVkResultFn = [](VkResult result) {
            if (result != VK_SUCCESS) {
                logError(concat("ImGui Vulkan backend error: ", resultName(result)));
            }
        };
        initInfo.MinAllocationSize = 1024 * 1024;

        if (!ImGui_ImplVulkan_Init(&initInfo)) {
            error = "ImGui_ImplVulkan_Init failed";
            ImGui_ImplSDL3_Shutdown();
            platformInitialized_ = false;
            return false;
        }
        imguiInitialized_ = true;
        g_uiAdditive.device = device_;
        g_uiAdditive.format = uiFormat_;
        g_uiAdditive.failed = false;
        return true;
    }

    UiDrawCallback uiAdditiveCallback() const override
    {
        return imguiInitialized_ ? &vulkanUiAdditive : nullptr;
    }

    void newFrame() override
    {
        if (imguiInitialized_) {
            ImGui_ImplVulkan_NewFrame();
        }
    }

    void setRemaster(const RemasterSettings& settings) override
    {
        RemasterSettings structural = settings;
        structural.hdrPaperWhite = remaster_.hdrPaperWhite;
        structural.hdrPeak = remaster_.hdrPeak;
        structural.hdrBlack = remaster_.hdrBlack;
        structural.hdrWideGamut = remaster_.hdrWideGamut;
        structural.hdrCalibrate = remaster_.hdrCalibrate;
        if (remasterActive_ && settings.enabled && structural == remaster_) {
            remaster_ = settings; // HDR levels and the calibration pattern only: no new targets
            updateHdrLevels();
            return;
        }
        if (!settings.enabled && hdrMode_ != 0) {
            // The Classic frame writes display-referred gamma values: in an HDR10 swapchain they would read as
            // PQ (1.0 = 10000 nits). The remaster frame stays on while the output is HDR.
            logWarn("Remaster frame kept on: the output is HDR (restart without --remaster-hdr for Classic)");
            RemasterSettings kept = settings;
            kept.enabled = true;
            setRemaster(kept);
            return;
        }
        remaster_ = settings;
        if (!remasterAvailable_) {
            return;
        }
        quiesceFrameGen();
        gpuIdle(device_, "vkDeviceWaitIdle (remaster settings)");
        // The features the new settings run (the options panel: an explicit user choice) are named by the crash
        // marker before they run.
        gpuSentinel().arm(gpuFeaturesOf(settings), "settings");
        startCanary("settings");
        if (!settings.enabled) {
            remasterActive_ = false;
            applyWorldSampling(false, 0.0f);
            sceneRenderer_.setDepthSampled(false);
            std::string resizeError;
            sceneRenderer_.resize(extent_, resizeError);
            logInfo("Remaster frame off: Classic");
            return;
        }
        configureRemaster();
    }

    std::string remasterUpscaler() const override
    {
        return remasterActive_ ? upscalerLabel_ : std::string();
    }

    std::string takeRemasterNotice() override
    {
        std::string notice;
        notice.swap(pendingNotice_);
        return notice;
    }

    std::string remasterStatus() const override
    {
        if (!remasterActive_) {
            return {};
        }
        if (hdrMode_ != 0) {
            const VulkanFrame::HdrLevels& levels = frame_.hdrLevels();
            return concat("remaster upscaler ", upscalerLabel_, " ", hdrMode_ == 1 ? "HDR10" : "scRGB", " peak ", levels.peak, " paper white ",
                          levels.paperWhite, " black ", levels.black, " (display reports peak ", display_.maxNits,
                          " min ", display_.minNits, ")",
                          frameGenLabel_.empty() ? std::string() : concat(", frame generation ", frameGenLabel_));
        }
        const VkExtent2D render = frame_.renderExtent();
        return concat("remaster upscaler ", upscalerLabel_, " render ", render.width, "x", render.height, " output ",
                      extent_.width, "x", extent_.height,
                      frameGenLabel_.empty() ? std::string() : concat(", frame generation ", frameGenLabel_));
    }

    void setScene(const kotor::Scene* scene) override
    {
        logSanitizeTally();
        scene_ = scene;
        sceneChanged_ = true;
        if (scene_ != nullptr) {
            sceneModule_ = scene_->module;
            // A new module: new geometry, lights and textures. The marker names the features again (a device lost
            // on this module's first frames is recorded) and the heavy ones ramp up again (the canary).
            if (const std::uint32_t features = activeGpuFeatures(); features != 0) {
                gpuSentinel().arm(features, concat("module ", scene_->module));
            }
            startCanary(concat("module ", scene_->module));
        }
        if (scene_ != nullptr && sceneReady_) {
            // The previous scene's buffers and images may still be in flight.
            gpuIdle(device_, "vkDeviceWaitIdle (backend setScene)");
            std::string uploadError;
            if (!sceneRenderer_.upload(*scene_, uploadError)) {
                logError(concat("Vulkan scene upload failed: ", uploadError));
            }
        }
    }

    void syncSceneMeshes(const kotor::Scene* scene) override
    {
        if (scene == nullptr || scene != scene_ || !sceneReady_) {
            setScene(scene);
            return;
        }
        // A mesh this drops may still be in flight.
        gpuIdle(device_, "vkDeviceWaitIdle (backend syncSceneMeshes)");
        std::string uploadError;
        if (!sceneRenderer_.syncMeshes(*scene_, uploadError)) {
            logError(concat("Vulkan scene sync failed: ", uploadError));
        }
    }

    void setCamera(const SceneCamera& camera) override { camera_ = camera; }

    void setTextureCache(std::shared_ptr<kotor::TextureCache> cache) override
    {
        sceneRenderer_.setTextureCache(cache);
        previewRenderer_.setTextureCache(cache);
    }

    void setVsync(bool on) override
    {
        if (on != options_.vsync) {
            options_.vsync = on;
            pendingRecreate_ = true; // createSwapchain picks FIFO or MAILBOX from the option
        }
    }

    void setVideoEffect(const VideoEffectState& effect) override
    {
        postRenderer_.setEffect(effect);
        remasterPost_.setEffect(effect);
        sceneRenderer_.setDistortion(effect.distortEntities, effect.distortPhase);
        sceneRenderer_.setShadows(effect.shadows, {effect.shadowFocus[0], effect.shadowFocus[1], effect.shadowFocus[2]});
    }

    void refreshSceneVertices(const kotor::Scene& scene, std::size_t first, std::size_t count) override
    {
        if (sceneReady_) {
            sceneRenderer_.refreshSceneVertices(scene, first, count);
        }
    }

    void refreshEntityMeshes(const kotor::Scene& scene) override
    {
        if (sceneReady_) {
            sceneRenderer_.refreshEntityMeshes(scene);
        }
    }

    // Reads the last presented swapchain image back as tightly packed RGBA8 in
    // top-down row order (shared by screenshot() and captureFrame()).
    bool readbackPresented(std::vector<std::uint8_t>& rgba)
    {
        if (!initialized_ || swapchain_ == VK_NULL_HANDLE || lastImageIndex_ >= swapchainImages_.size()) {
            return false;
        }
        const VkDeviceSize bytes = static_cast<VkDeviceSize>(extent_.width) * extent_.height * (hdrMode_ == 2 ? 8u : 4u);
        if (lastSubmittedSlot_ < kMaxFramesInFlight) {
            CaptureCopy& copy = captureCopies_[lastSubmittedSlot_];
            if (copy.valid && copy.size == bytes) {
                // The last frame's copy, made before its present: wait for that frame only.
                const VkResult waited = vkWaitForFences(device_, 1, &inFlightFences_[lastSubmittedSlot_], VK_TRUE,
                                                        gpuWaitTimeoutNs());
                checkGpu(waited, "vkWaitForFences (capture)");
                void* mapped = nullptr;
                if (waited != VK_SUCCESS || vkMapMemory(device_, copy.memory, 0, bytes, 0, &mapped) != VK_SUCCESS) {
                    return false;
                }
                rgba.resize(static_cast<std::size_t>(bytes));
                std::memcpy(rgba.data(), mapped, static_cast<std::size_t>(bytes));
                vkUnmapMemory(device_, copy.memory);
                if (format_ == VK_FORMAT_B8G8R8A8_UNORM || format_ == VK_FORMAT_B8G8R8A8_SRGB) {
                    for (std::size_t i = 0; i + 3 < rgba.size(); i += 4) {
                        std::swap(rgba[i], rgba[i + 2]);
                    }
                }
                return true;
            }
        }
        // No copy yet (the first read of a shown window without --screenshot): later frames make one, and this
        // read takes the presented image once everything, the frame generation swapchain's presents included,
        // is done with it.
        captureArmed_ = true;
        if (frameGen_.wrapped()) {
            frameGen_.waitForPresents();
        }
        gpuIdle(device_, "vkDeviceWaitIdle (capture)");
        VkBufferCreateInfo bufferInfo{};
        bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bufferInfo.size = bytes;
        bufferInfo.usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT;
        bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        VkBuffer buffer = VK_NULL_HANDLE;
        if (vkCreateBuffer(device_, &bufferInfo, nullptr, &buffer) != VK_SUCCESS) {
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device_, buffer, &requirements);
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = findMemoryType(requirements.memoryTypeBits,
                                                  VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        VkDeviceMemory memory = VK_NULL_HANDLE;
        if (vkAllocateMemory(device_, &allocate, nullptr, &memory) != VK_SUCCESS) {
            vkDestroyBuffer(device_, buffer, nullptr);
            return false;
        }
        vkBindBufferMemory(device_, buffer, memory, 0);

        VkCommandBufferAllocateInfo commandInfo{};
        commandInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
        commandInfo.commandPool = commandPool_;
        commandInfo.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        commandInfo.commandBufferCount = 1;
        VkCommandBuffer command = VK_NULL_HANDLE;
        if (vkAllocateCommandBuffers(device_, &commandInfo, &command) != VK_SUCCESS) {
            vkDestroyBuffer(device_, buffer, nullptr);
            vkFreeMemory(device_, memory, nullptr);
            return false;
        }
        VkCommandBufferBeginInfo begin{};
        begin.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
        begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
        vkBeginCommandBuffer(command, &begin);
        VkImageMemoryBarrier toTransfer{};
        toTransfer.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        toTransfer.oldLayout = presentedLayout();
        toTransfer.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        toTransfer.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toTransfer.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toTransfer.image = swapchainImages_[lastImageIndex_];
        toTransfer.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        toTransfer.srcAccessMask = 0;
        toTransfer.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &toTransfer);
        VkBufferImageCopy copy{};
        copy.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        copy.imageExtent = {extent_.width, extent_.height, 1};
        vkCmdCopyImageToBuffer(command, swapchainImages_[lastImageIndex_], VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                               buffer, 1, &copy);
        toTransfer.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        toTransfer.newLayout = presentedLayout();
        toTransfer.srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        toTransfer.dstAccessMask = 0;
        vkCmdPipelineBarrier(command, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &toTransfer);
        vkEndCommandBuffer(command);
        VkSubmitInfo submit{};
        submit.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
        submit.commandBufferCount = 1;
        submit.pCommandBuffers = &command;
        vkQueueSubmit(graphicsQueue_, 1, &submit, VK_NULL_HANDLE);
        gpuQueueIdle(device_, graphicsQueue_, "vkQueueWaitIdle (backend readbackPresented)");
        vkFreeCommandBuffers(device_, commandPool_, 1, &command);

        void* mapped = nullptr;
        rgba.assign(static_cast<std::size_t>(bytes), 0u);
        if (vkMapMemory(device_, memory, 0, bytes, 0, &mapped) == VK_SUCCESS) {
            std::memcpy(rgba.data(), mapped, static_cast<std::size_t>(bytes));
            vkUnmapMemory(device_, memory);
        }
        // The preferred swapchain is BGRA; the BMP writer consumes RGBA.
        if (format_ == VK_FORMAT_B8G8R8A8_UNORM || format_ == VK_FORMAT_B8G8R8A8_SRGB) {
            for (std::size_t i = 0; i + 3 < rgba.size(); i += 4) {
                std::swap(rgba[i], rgba[i + 2]);
            }
        }
        vkDestroyBuffer(device_, buffer, nullptr);
        vkFreeMemory(device_, memory, nullptr);
        return true;
    }

    bool captureFrame(CapturedFrame& frame) override
    {
        if (!readbackPresented(frame.rgba)) {
            return false;
        }
        if (hdrMode_ != 0) {
            std::vector<std::uint8_t> raw = std::move(frame.rgba);
            hdrToPreview(raw, hdrMode_, remaster_.hdrWideGamut, frame_.hdrLevels().paperWhite, frame.rgba);
        }
        for (std::size_t i = 3; i < frame.rgba.size(); i += 4) {
            frame.rgba[i] = 255u; // presented frames are opaque
        }
        frame.width = static_cast<int>(extent_.width);
        frame.height = static_cast<int>(extent_.height);
        return true;
    }

    void requestShadowProbe() override { sceneRenderer_.requestShadowProbe(); }
    bool shadowProbe(std::size_t& covered, std::size_t& total) override
    {
        return sceneRenderer_.shadowProbe(covered, total);
    }

    bool screenshot(const std::filesystem::path& path) override
    {
        std::vector<std::uint8_t> rgba;
        if (!readbackPresented(rgba)) {
            return false;
        }
        if (hdrMode_ != 0) {
            // HDR output: the exact swapchain words beside the preview, for the HDR readback tests
            // (scripts/check_remaster_hdr.py). Header: "KHDR", width, height, mode (1 HDR10, 2 scRGB), then rows
            // top-down.
            std::filesystem::path rawPath = path;
            rawPath += ".hdr.raw";
            if (std::ofstream file(rawPath, std::ios::binary); file) {
                const std::uint32_t header[4] = {0x5244484Bu, extent_.width, extent_.height,
                                                 static_cast<std::uint32_t>(hdrMode_)};
                file.write(reinterpret_cast<const char*>(header), sizeof(header));
                file.write(reinterpret_cast<const char*>(rgba.data()), static_cast<std::streamsize>(rgba.size()));
            }
            std::vector<std::uint8_t> raw = std::move(rgba);
            hdrToPreview(raw, hdrMode_, remaster_.hdrWideGamut, frame_.hdrLevels().paperWhite, rgba);
        }
        // Vulkan images are top-down; BMP stores rows bottom-up.
        const std::size_t rowBytes = static_cast<std::size_t>(extent_.width) * 4u;
        for (std::uint32_t y = 0; y < extent_.height / 2u; ++y) {
            std::uint8_t* top = rgba.data() + static_cast<std::size_t>(y) * rowBytes;
            std::uint8_t* bottom = rgba.data() + static_cast<std::size_t>(extent_.height - 1u - y) * rowBytes;
            std::swap_ranges(top, top + rowBytes, bottom);
        }
        return writeBmp(path, static_cast<int>(extent_.width), static_cast<int>(extent_.height), rgba);
    }

    bool uploadMovieFrame(int width, int height, const std::uint8_t* rgba,
                          std::uint64_t& textureId, std::string& error) override
    {
        if (!initialized_ || !sceneReady_) {
            error = "Vulkan scene is not ready for movie frames";
            return false;
        }
        if (!sceneRenderer_.uploadMovieFrame(width, height, rgba, error)) {
            return false;
        }
        if (textureId != 0) {
            ImGui_ImplVulkan_RemoveTexture(
                reinterpret_cast<VkDescriptorSet>(static_cast<std::uintptr_t>(textureId)));
            textureId = 0;
        }
        const VkDescriptorSet descriptor = ImGui_ImplVulkan_AddTexture(
            sceneRenderer_.sampler(), sceneRenderer_.movieFrameView(),
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        if (descriptor == VK_NULL_HANDLE) {
            error = "ImGui Vulkan texture registration failed";
            return false;
        }
        textureId = static_cast<std::uint64_t>(reinterpret_cast<std::uintptr_t>(descriptor));
        return true;
    }

    void releaseMovieFrame(std::uint64_t& textureId) override
    {
        if (device_ != VK_NULL_HANDLE) {
            gpuIdle(device_, "vkDeviceWaitIdle (backend releaseMovieFrame)"); // frames in flight may still sample the image
        }
        if (textureId != 0 && imguiInitialized_) {
            ImGui_ImplVulkan_RemoveTexture(
                reinterpret_cast<VkDescriptorSet>(static_cast<std::uintptr_t>(textureId)));
        }
        textureId = 0;
        sceneRenderer_.destroyMovieFrame();
    }

    bool supportsPreview() const noexcept override { return initialized_ && sceneReady_; }

    bool setPreviewScene(const kotor::Scene* scene, std::string& error) override
    {
        if (!initialized_ || !sceneReady_) {
            error = "Vulkan scene renderer is unavailable";
            return false;
        }
        // Previous frames may still reference the buffers and textures being replaced.
        gpuIdle(device_, "vkDeviceWaitIdle (backend setPreviewScene)");
        previewScene_ = nullptr;
        if (scene == nullptr) {
            if (previewReady_) {
                previewRenderer_.clearScene();
            }
            return true;
        }
        if (!previewReady_) {
            previewRenderer_.setPreviewMode(true);
            if (!previewRenderer_.initialize(device_, physicalDevice_, commandPool_, graphicsQueue_,
                                             uiFormat_, error)) {
                previewRenderer_.shutdown();
                return false;
            }
            previewReady_ = true;
        }
        if (!previewRenderer_.upload(*scene, error)) {
            previewRenderer_.clearScene();
            return false;
        }
        previewScene_ = scene;
        return true;
    }

    void setPreviewViews(const std::vector<PreviewView>& views) override
    {
        const std::size_t count = std::min<std::size_t>(views.size(), kMaxPreviewViews);
        previewViews_.assign(views.begin(), views.begin() + static_cast<std::ptrdiff_t>(count));
    }

    void refreshPreviewMeshes() override
    {
        if (previewReady_ && previewScene_ != nullptr) {
            previewRenderer_.refreshEntityMeshes(*previewScene_);
        }
    }

    // Each image is its own GPU image registered with ImGui. Like the movie path the
    // returned id changes when an existing id is re-uploaded (the old one is released).
    bool uploadUiImage(int width, int height, const std::uint8_t* rgba,
                       std::uint64_t& textureId, std::string& error) override
    {
        if (!initialized_ || !sceneReady_ || !imguiInitialized_) {
            error = "Vulkan UI images need the scene renderer and ImGui";
            return false;
        }
        VulkanScene::UiImage image;
        if (!sceneRenderer_.createUiImage(width, height, rgba, image, error)) {
            return false;
        }
        const VkDescriptorSet descriptor = ImGui_ImplVulkan_AddTexture(
            sceneRenderer_.sampler(), image.view, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        if (descriptor == VK_NULL_HANDLE) {
            sceneRenderer_.destroyUiImage(image);
            error = "ImGui Vulkan texture registration failed";
            return false;
        }
        if (textureId != 0) {
            releaseUiImage(textureId);
        }
        const std::uint64_t id = static_cast<std::uint64_t>(reinterpret_cast<std::uintptr_t>(descriptor));
        uiImages_[id] = image;
        textureId = id;
        return true;
    }

    void releaseUiImage(std::uint64_t& textureId) override
    {
        const auto found = uiImages_.find(textureId);
        if (found != uiImages_.end()) {
            gpuIdle(device_, "vkDeviceWaitIdle (backend releaseUiImage)"); // frames in flight may still sample the image
            if (imguiInitialized_) {
                ImGui_ImplVulkan_RemoveTexture(
                    reinterpret_cast<VkDescriptorSet>(static_cast<std::uintptr_t>(textureId)));
            }
            sceneRenderer_.destroyUiImage(found->second);
            uiImages_.erase(found);
        }
        textureId = 0;
    }

    // A lost device or a GPU wait past its bound ends the process (render/GpuFatal.h); other results are
    // left to the caller.
    static void checkGpu(VkResult result, const char* what)
    {
        if (result == VK_ERROR_DEVICE_LOST) {
            gpuFatal(kExitGpuDeviceLost, what);
        }
        if (result == VK_TIMEOUT || result == VK_NOT_READY) {
            gpuFatal(kExitGpuTimeout, concat(what, " (", gpuWaitTimeoutNs() / 1000000ull, " ms)"));
        }
    }

    FrameStatus renderFrame(std::string& error) override
    {
        const std::uint64_t submittedBefore = submitCount_;
        const FrameStatus status = renderFrameBody(error);
        if (recording_ && !recordHold_ && submitCount_ == submittedBefore) {
            // Capture tooling: a skipped frame keeps its place in the recording (the recorder repeats the last).
            RecordEntry skipped;
            skipped.ready = true;
            recordQueue_.push_back(std::move(skipped));
        }
        return status;
    }

    // --record: copies the frame slot's readback (made before its present, recordPresentTransition) into the
    // recording queue. The slot's fence has signalled; the copy is not touched again until the slot records.
    void harvestRecorded(std::uint32_t slot)
    {
        for (RecordEntry& entry : recordQueue_) {
            if (entry.ready || entry.slot != static_cast<int>(slot)) {
                continue;
            }
            entry.ready = true;
            const CaptureCopy& copy = captureCopies_[slot];
            const VkDeviceSize bytes = static_cast<VkDeviceSize>(entry.frame.width) * entry.frame.height * 4u;
            void* mapped = nullptr;
            if (copy.buffer == VK_NULL_HANDLE || copy.size != bytes
                || vkMapMemory(device_, copy.memory, 0, bytes, 0, &mapped) != VK_SUCCESS) {
                entry.frame.rgba.clear(); // lost (the swapchain was rebuilt): repeated by the recorder
                continue;
            }
            entry.frame.rgba.resize(static_cast<std::size_t>(bytes));
            std::memcpy(entry.frame.rgba.data(), mapped, static_cast<std::size_t>(bytes));
            vkUnmapMemory(device_, copy.memory);
        }
    }

    void setDepthOfField(const DepthOfField& dof) override
    {
        if (dof.on && !dofSettings_.on && !remasterActive_) {
            logWarn("Capture depth of field needs the remaster frame (--remaster); the Classic frame ignores it");
        }
        dofSettings_ = dof;
    }

    bool setFrameRecording(bool on) override
    {
        if (on && (hdrMode_ != 0 || !initialized_)) {
            return false; // HDR10 recording is not done yet (app/Recorder.h)
        }
        recording_ = on;
        if (on) {
            captureArmed_ = true;
        }
        return true;
    }

    void holdFrameRecording(bool hold) override { recordHold_ = hold; }
    void setRendersPerFrame(int renders) override
    {
        rayTracing_.setHistoryScale(static_cast<std::uint32_t>(std::max(renders, 1)));
    }

    void takeRecordedFrames(std::vector<CapturedFrame>& out, bool flush) override
    {
        if (flush) {
            for (std::uint32_t slot = 0; slot < kMaxFramesInFlight; ++slot) {
                bool pending = false;
                for (const RecordEntry& entry : recordQueue_) {
                    pending = pending || (!entry.ready && entry.slot == static_cast<int>(slot));
                }
                if (pending) {
                    const VkResult waited = vkWaitForFences(device_, 1, &inFlightFences_[slot], VK_TRUE, gpuWaitTimeoutNs());
                    checkGpu(waited, "vkWaitForFences (record flush)");
                    harvestRecorded(slot);
                }
            }
        }
        while (!recordQueue_.empty() && recordQueue_.front().ready) {
            out.push_back(std::move(recordQueue_.front().frame));
            recordQueue_.pop_front();
        }
    }

    FrameStatus renderFrameBody(std::string& error)
    {
        if (!initialized_ || device_ == VK_NULL_HANDLE || swapchain_ == VK_NULL_HANDLE) {
            error = "Vulkan backend is not initialized";
            return FrameStatus::Fatal;
        }

        // Minimized: nothing is shown and Windows reports a 0x0 surface, for which no swapchain may be made.
        // The frame is skipped (the application paces background frames) and the swapchain is left as it is.
        if ((SDL_GetWindowFlags(window_) & SDL_WINDOW_MINIMIZED) != 0) {
            return FrameStatus::Ok;
        }
        int pixelWidth = 0;
        int pixelHeight = 0;
        SDL_GetWindowSizeInPixels(window_, &pixelWidth, &pixelHeight);
        if (pixelWidth <= 0 || pixelHeight <= 0) {
            return FrameStatus::Ok; // no area; skip the frame
        }
        if (pendingRecreate_ || static_cast<std::uint32_t>(pixelWidth) != extent_.width
            || static_cast<std::uint32_t>(pixelHeight) != extent_.height) {
            if (surfaceHasNoArea()) {
                pendingRecreate_ = true; // the old swapchain stays until the surface has an area again
                return FrameStatus::Ok;
            }
            if (!recreateSwapchain(error)) {
                return FrameStatus::Fatal;
            }
        }
        // The window moved to another monitor: its HDR peak and luminance range are that monitor's.
        if (hdrMode_ != 0) {
            const SDL_DisplayID display = SDL_GetDisplayForWindow(window_);
            if (display != hdrDisplayId_) {
                if (hdrDisplayId_ != 0) {
                    refreshDisplayHdr();
                    updateHdrLevels();
                }
                hdrDisplayId_ = display;
            }
        }

        // The capability gate refused an FSR runtime shader (render/VulkanGuards.h): no pipeline of it was made, so
        // FSR has not run it. Between frames, as a settings change does: FSR 4 off for the session (3.1, with the
        // notice), or every FSR version off when a 3.1 shader was refused.
        if (std::string refusal = takeFsrShaderRefusal(); !refusal.empty()) {
            restartFsrWithout(refusal);
        }

        const VkFence frameFence = inFlightFences_[currentFrame_];
        gpuProfiler().cpuMark("render-prep");
        VkResult result = vkWaitForFences(device_, 1, &frameFence, VK_TRUE, gpuWaitTimeoutNs());
        gpuProfiler().cpuMark("fence-wait");
        checkGpu(result, "vkWaitForFences (frame in flight)");
        if (result != VK_SUCCESS) {
            error = concat("vkWaitForFences failed: ", resultName(result));
            return FrameStatus::Fatal;
        }
        readGpuTime(currentFrame_);
        gpuProfiler().read(currentFrame_);
        if (recording_) {
            harvestRecorded(currentFrame_);
        }
        // This slot's frame completed: its vertex ring slots may be written again (VulkanScene.h).
        sceneRenderer_.releaseFrameSlot(currentFrame_);
        // GPU safety: this slot's frame completed (the crash marker goes after enough of them), its pass times are
        // checked against the watchdog's limits, and a trip turns its features off before the next frame records.
        gpuSentinel().frameCompleted();
        readWatchdog(currentFrame_);
        if (watchdogTrip_ != 0) {
            applyWatchdogTrip();
        }
        if (std::string refusal = takeShaderRefusal(); !refusal.empty()) {
            appendNotice("A shader failed its integrity check and was not loaded; the feature that needs it is off "
                         "(see the log)");
        }

        std::uint32_t imageIndex = 0;
        result = frameGen_.wrapped()
            ? frameGen_.acquire(device_, swapchain_, gpuWaitTimeoutNs(), imageAvailable_[currentFrame_],
                                VK_NULL_HANDLE, &imageIndex)
            : vkAcquireNextImageKHR(device_, swapchain_, gpuWaitTimeoutNs(), imageAvailable_[currentFrame_],
                                    VK_NULL_HANDLE, &imageIndex);
        gpuProfiler().cpuMark("acquire");
        checkGpu(result, "vkAcquireNextImageKHR");
        if (result == VK_ERROR_OUT_OF_DATE_KHR) {
            pendingRecreate_ = true;
            return FrameStatus::Ok;
        }
        if (result == VK_SUBOPTIMAL_KHR) {
            // The image is acquired and the semaphore will be signalled: this frame must still use and present
            // it (returning here left the semaphore signalled and the image held, and the next acquire then
            // waited on an image that never came back). Recreate after the present.
            pendingRecreate_ = true;
            result = VK_SUCCESS;
        }
        if (result != VK_SUCCESS) {
            error = concat("vkAcquireNextImageKHR failed: ", resultName(result));
            return FrameStatus::Fatal;
        }
        lastImageIndex_ = imageIndex;

        if (vkResetFences(device_, 1, &frameFence) != VK_SUCCESS) {
            error = "vkResetFences failed";
            return FrameStatus::Fatal;
        }

        const VkCommandBuffer commandBuffer = commandBuffers_[currentFrame_];
        if (vkResetCommandBuffer(commandBuffer, 0) != VK_SUCCESS) {
            error = "vkResetCommandBuffer failed";
            return FrameStatus::Fatal;
        }
        // The FSR runtimes make some pipelines on their first dispatch and record that dispatch even when the
        // capability gate refused its shader (no pipeline: the driver faults on it). A command buffer recorded
        // while a refusal happened is never submitted: FSR restarts without the refused version and the frame
        // is recorded again (FSR 4 -> 3.1 -> off, so at most three recordings).
        for (int attempt = 0;; ++attempt) {
            const std::uint32_t refusedBefore = fsrRefusedShaderCount();
            fgPrepared_ = false;
            if (!recordCommandBuffer(commandBuffer, imageIndex, error)) {
                return FrameStatus::Fatal;
            }
            if (fsrRefusedShaderCount() == refusedBefore) {
                break;
            }
            if (attempt >= 2) {
                error = "FSR shaders still refused after restarting FSR off; the frame is not submitted";
                return FrameStatus::Fatal;
            }
            if (std::string refusal = takeFsrShaderRefusal(); !refusal.empty()) {
                restartFsrWithout(refusal);
            }
            if (vkResetCommandBuffer(commandBuffer, 0) != VK_SUCCESS) {
                error = "vkResetCommandBuffer failed";
                return FrameStatus::Fatal;
            }
        }

        const VkPipelineStageFlags waitStage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
        const VkSemaphore waitSemaphore = imageAvailable_[currentFrame_];
        const VkSemaphore signalSemaphore = renderFinished_[imageIndex];

        VkSubmitInfo submitInfo{};
        submitInfo.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
        submitInfo.waitSemaphoreCount = 1;
        submitInfo.pWaitSemaphores = &waitSemaphore;
        submitInfo.pWaitDstStageMask = &waitStage;
        submitInfo.commandBufferCount = 1;
        submitInfo.pCommandBuffers = &commandBuffer;
        submitInfo.signalSemaphoreCount = 1;
        submitInfo.pSignalSemaphores = &signalSemaphore;

        gpuProfiler().cpuMark("record");
        result = vkQueueSubmit(graphicsQueue_, 1, &submitInfo, frameFence);
        gpuProfiler().cpuMark("submit");
        checkGpu(result, "vkQueueSubmit (frame)");
        if (result != VK_SUCCESS) {
            error = concat("vkQueueSubmit failed: ", resultName(result));
            return FrameStatus::Fatal;
        }
        lastSubmittedSlot_ = currentFrame_;
        ++submitCount_;
        if (recording_ && !recordHold_) {
            RecordEntry entry;
            entry.slot = captureCopies_[currentFrame_].valid ? static_cast<int>(currentFrame_) : -1;
            entry.ready = entry.slot < 0;
            entry.frame.width = static_cast<int>(extent_.width);
            entry.frame.height = static_cast<int>(extent_.height);
            entry.frame.bgra = format_ == VK_FORMAT_B8G8R8A8_UNORM || format_ == VK_FORMAT_B8G8R8A8_SRGB;
            recordQueue_.push_back(std::move(entry));
        }
        if (shadowProbeInFlight_) {
            // Test path only (--shadow-probe): wait for this frame, then count its stencil.
            shadowProbeInFlight_ = false;
            gpuQueueIdle(device_, graphicsQueue_, "vkQueueWaitIdle (backend renderFrame)");
            sceneRenderer_.finishShadowProbe();
        }

        VkPresentInfoKHR presentInfo{};
        presentInfo.sType = VK_STRUCTURE_TYPE_PRESENT_INFO_KHR;
        presentInfo.waitSemaphoreCount = 1;
        presentInfo.pWaitSemaphores = &signalSemaphore;
        presentInfo.swapchainCount = 1;
        presentInfo.pSwapchains = &swapchain_;
        presentInfo.pImageIndices = &imageIndex;

        if (frameGen_.wrapped()) {
            // Frame generation presents on the game queue; it generates a frame only after a frame that
            // recorded its inputs (prepare + the HUD-less image), so menus and loading screens pass through.
            if (frameGen_.ready()) {
                frameGen_.configure(swapchain_, fgFrameId_, frame_.hudlessImage(), frame_.hudlessInfo(),
                                    fgPrepared_);
                startFrameGenRecording();
            }
            result = frameGen_.present(graphicsQueue_, &presentInfo);
        } else {
            result = vkQueuePresentKHR(presentQueue_, &presentInfo);
        }
        gpuProfiler().cpuMark("present");
        checkGpu(result, "vkQueuePresentKHR");
        if (result == VK_ERROR_OUT_OF_DATE_KHR || result == VK_SUBOPTIMAL_KHR) {
            pendingRecreate_ = true;
        } else if (result != VK_SUCCESS) {
            error = concat("vkQueuePresentKHR failed: ", resultName(result));
            return FrameStatus::Fatal;
        }

        currentFrame_ = (currentFrame_ + 1) % kMaxFramesInFlight;
        ++frameIndex_;
        return FrameStatus::Ok;
    }

    void shutdown() override
    {
        if (device_ != VK_NULL_HANDLE) {
            // Frame generation goes first: its threads may still be presenting from the scene's depth, the
            // motion vectors and the HUD-less image, all destroyed below.
            quiesceFrameGen();
            gpuIdle(device_, "vkDeviceWaitIdle (backend shutdown)");
            // The device idled without a fault: a clean exit, the crash marker goes.
            logSanitizeTally();
            gpuSentinel().clear();
        }
        watchdog_.shutdown();
        gpuProfiler().shutdown();
        logGpuTimes();
        if (gpuTimes_ != VK_NULL_HANDLE) {
            vkDestroyQueryPool(device_, gpuTimes_, nullptr);
            gpuTimes_ = VK_NULL_HANDLE;
        }
        for (auto& entry : uiImages_) { // leaked UI images
            if (imguiInitialized_) {
                ImGui_ImplVulkan_RemoveTexture(
                    reinterpret_cast<VkDescriptorSet>(static_cast<std::uintptr_t>(entry.first)));
            }
            sceneRenderer_.destroyUiImage(entry.second);
        }
        uiImages_.clear();
        if (g_uiAdditive.pipeline != VK_NULL_HANDLE && device_ != VK_NULL_HANDLE) {
            vkDestroyPipeline(device_, g_uiAdditive.pipeline, nullptr);
        }
        g_uiAdditive = UiAdditive{};
        if (imguiInitialized_) {
            ImGui_ImplVulkan_Shutdown();
            imguiInitialized_ = false;
        }
        if (platformInitialized_) {
            ImGui_ImplSDL3_Shutdown();
            platformInitialized_ = false;
        }

        if (previewReady_) {
            previewRenderer_.shutdown();
            previewReady_ = false;
        }
        previewScene_ = nullptr;
        previewViews_.clear();
        postRenderer_.shutdown();
        if (rayTracingOn_) {
            sceneRenderer_.setRayTracing(nullptr);
            rayTracing_.shutdown();
            rayTracingOn_ = false;
        }
        remasterPost_.shutdown();
        dof_.shutdown();
        heatHaze_.shutdown();
        heatHazeFailed_ = false;
        particleVfx_.shutdown();
        particleVfxFailed_ = false;
        postFx_.shutdown();
        atmosphere_.shutdown();
        relight_.shutdown();
        water_.shutdown();
        waterFailed_ = false;
        waterRevision_ = UINT32_MAX;
        frame_.setUpscaler(nullptr);
        fsr_.destroy();
        frame_.shutdown();
        remasterActive_ = false;
        remasterAvailable_ = false;
        if (sceneReady_) {
            sceneRenderer_.shutdown();
            sceneReady_ = false;
        }
        scene_ = nullptr;

        destroySwapchain();

        if (commandPool_ != VK_NULL_HANDLE) {
            vkDestroyCommandPool(device_, commandPool_, nullptr);
            commandPool_ = VK_NULL_HANDLE;
        }
        for (std::uint32_t i = 0; i < kMaxFramesInFlight; ++i) {
            if (inFlightFences_[i] != VK_NULL_HANDLE) {
                vkDestroyFence(device_, inFlightFences_[i], nullptr);
                inFlightFences_[i] = VK_NULL_HANDLE;
            }
            if (imageAvailable_[i] != VK_NULL_HANDLE) {
                vkDestroySemaphore(device_, imageAvailable_[i], nullptr);
                imageAvailable_[i] = VK_NULL_HANDLE;
            }
        }

        if (device_ != VK_NULL_HANDLE) {
            vkDestroyDevice(device_, nullptr);
            device_ = VK_NULL_HANDLE;
        }
        if (debugMessenger_ != VK_NULL_HANDLE && vkDestroyDebugUtilsMessengerEXT != nullptr) {
            vkDestroyDebugUtilsMessengerEXT(instance_, debugMessenger_, nullptr);
            debugMessenger_ = VK_NULL_HANDLE;
        }
        if (surface_ != VK_NULL_HANDLE && instance_ != VK_NULL_HANDLE) {
            SDL_Vulkan_DestroySurface(instance_, surface_, nullptr);
            surface_ = VK_NULL_HANDLE;
        }
        if (instance_ != VK_NULL_HANDLE) {
            vkDestroyInstance(instance_, nullptr);
            instance_ = VK_NULL_HANDLE;
        }
        volkFinalize();
        initialized_ = false;
        window_ = nullptr;
    }

    const BackendInfo& info() const override { return info_; }

private:
    bool createInstance(std::string& error)
    {
        std::uint32_t loaderVersion = VK_API_VERSION_1_0;
        if (vkEnumerateInstanceVersion != nullptr) {
            vkEnumerateInstanceVersion(&loaderVersion);
        }
        if (loaderVersion < VK_API_VERSION_1_3) {
            error = concat("Vulkan loader supports only ", apiVersionString(loaderVersion),
                           "; Vulkan 1.3+ is required by this scaffold");
            return false;
        }
        instanceApiVersion_ = (loaderVersion >= VK_API_VERSION_1_4) ? VK_API_VERSION_1_4
                                                                     : VK_API_VERSION_1_3;

        std::uint32_t extensionCount = 0;
        const char* const* sdlExtensions = SDL_Vulkan_GetInstanceExtensions(&extensionCount);
        if (sdlExtensions == nullptr) {
            error = concat("SDL_Vulkan_GetInstanceExtensions failed: ", SDL_GetError());
            return false;
        }
        std::vector<const char*> extensions(sdlExtensions, sdlExtensions + extensionCount);

        std::uint32_t availableCount = 0;
        vkEnumerateInstanceExtensionProperties(nullptr, &availableCount, nullptr);
        std::vector<VkExtensionProperties> available(availableCount);
        if (availableCount > 0) {
            vkEnumerateInstanceExtensionProperties(nullptr, &availableCount, available.data());
        }

        {
            // The instance layers the loader sees (implicit ones load without being asked: overlays, capture
            // tools, vendor layers; some are known to crash inside FSR frame generation's swapchain creation).
            std::uint32_t layerCount = 0;
            vkEnumerateInstanceLayerProperties(&layerCount, nullptr);
            std::vector<VkLayerProperties> layers(layerCount);
            if (layerCount > 0) {
                vkEnumerateInstanceLayerProperties(&layerCount, layers.data());
            }
            std::string names;
            for (const VkLayerProperties& layer : layers) {
                names += concat(names.empty() ? "" : ", ", layer.layerName, " ", VK_API_VERSION_MAJOR(layer.specVersion),
                                ".", VK_API_VERSION_MINOR(layer.specVersion), ".", VK_API_VERSION_PATCH(layer.specVersion));
            }
            logInfo(concat("Vulkan instance layers available (implicit ones load unasked): ",
                           names.empty() ? std::string("none") : names));
        }
        bool enableValidation = options_.validate;
        if (enableValidation && !hasExtension(available, VK_EXT_DEBUG_UTILS_EXTENSION_NAME)) {
            logWarn("VK_EXT_debug_utils is not available; validation output disabled");
            enableValidation = false;
        }
        // FSR frame generation: the SDK's swapchain names its queues, semaphores and images through
        // vkSetDebugUtilsObjectNameEXT, fetched with vkGetDeviceProcAddr and called whenever it is not null. The
        // FidelityFX sample always enables VK_EXT_debug_utils on its instance (Cauldron device_vk.cpp); without it
        // the call may reach the driver for an extension the instance never enabled. Same here when asked.
        const bool fgDebugUtils = options_.remaster.enabled && options_.remaster.frameGeneration
            && hasExtension(available, VK_EXT_DEBUG_UTILS_EXTENSION_NAME);
        if (enableValidation || fgDebugUtils) {
            extensions.push_back(VK_EXT_DEBUG_UTILS_EXTENSION_NAME);
        }
        // Remaster HDR output: the HDR swapchain colour spaces (docs/remaster/frame.md). Classic never asks.
        if (options_.remaster.enabled && options_.remaster.hdr != RemasterHdr::Off) {
            if (hasExtension(available, VK_EXT_SWAPCHAIN_COLOR_SPACE_EXTENSION_NAME)) {
                extensions.push_back(VK_EXT_SWAPCHAIN_COLOR_SPACE_EXTENSION_NAME);
                hdrInstance_ = true;
            } else {
                logWarn("VK_EXT_swapchain_colorspace unavailable: HDR output off");
            }
        }

        std::vector<const char*> layers;
        if (enableValidation) {
            std::uint32_t layerCount = 0;
            vkEnumerateInstanceLayerProperties(&layerCount, nullptr);
            std::vector<VkLayerProperties> layerProperties(layerCount);
            if (layerCount > 0) {
                vkEnumerateInstanceLayerProperties(&layerCount, layerProperties.data());
            }
            const bool hasKhronos = std::any_of(
                layerProperties.begin(), layerProperties.end(), [](const VkLayerProperties& layer) {
                    return std::strcmp(layer.layerName, "VK_LAYER_KHRONOS_validation") == 0;
                });
            if (hasKhronos) {
                layers.push_back("VK_LAYER_KHRONOS_validation");
                // FSR 4 frame generation's swapchain (amd_fidelityfx_framegeneration_vk, provider 4.0.0) hands at
                // least one handle straight to the driver, bypassing the layers. The validation layer's unique
                // (wrapped) handles then reach the driver as pointers and it faults (amdvlk64 IcdPresentBuffers,
                // RX 9070 XT, 4 Dec 2026; the same run without validation works). With frame generation asked,
                // validation keeps every check but leaves the handles unwrapped.
                if (fgDebugUtils) {
                    std::uint32_t layerExtensionCount = 0;
                    vkEnumerateInstanceExtensionProperties("VK_LAYER_KHRONOS_validation", &layerExtensionCount, nullptr);
                    std::vector<VkExtensionProperties> layerExtensions(layerExtensionCount);
                    if (layerExtensionCount > 0) {
                        vkEnumerateInstanceExtensionProperties("VK_LAYER_KHRONOS_validation", &layerExtensionCount,
                                                               layerExtensions.data());
                    }
                    if (hasExtension(layerExtensions, VK_EXT_VALIDATION_FEATURES_EXTENSION_NAME)) {
                        extensions.push_back(VK_EXT_VALIDATION_FEATURES_EXTENSION_NAME);
                        validationUnwrapped_ = true;
                    } else {
                        logWarn("Frame generation with validation: VK_EXT_validation_features unavailable, so the "
                                "layer wraps handles and FSR 4 frame generation may crash");
                    }
                }
            } else {
                logWarn("VK_LAYER_KHRONOS_validation is not installed; continuing without it");
            }
        }

        VkApplicationInfo applicationInfo{};
        applicationInfo.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO;
        applicationInfo.pApplicationName = "kotor_engine";
        applicationInfo.applicationVersion = VK_MAKE_API_VERSION(0, 0, 1, 0);
        applicationInfo.pEngineName = "kotor_engine";
        applicationInfo.engineVersion = VK_MAKE_API_VERSION(0, 0, 1, 0);
        applicationInfo.apiVersion = instanceApiVersion_;

        VkInstanceCreateInfo createInfo{};
        createInfo.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO;
        createInfo.pApplicationInfo = &applicationInfo;
        createInfo.enabledExtensionCount = static_cast<std::uint32_t>(extensions.size());
        createInfo.ppEnabledExtensionNames = extensions.data();
        createInfo.enabledLayerCount = static_cast<std::uint32_t>(layers.size());
        createInfo.ppEnabledLayerNames = layers.data();
        const VkValidationFeatureDisableEXT unwrapped[] = {VK_VALIDATION_FEATURE_DISABLE_UNIQUE_HANDLES_EXT};
        VkValidationFeaturesEXT validationFeatures{};
        validationFeatures.sType = VK_STRUCTURE_TYPE_VALIDATION_FEATURES_EXT;
        validationFeatures.disabledValidationFeatureCount = 1;
        validationFeatures.pDisabledValidationFeatures = unwrapped;
        if (validationUnwrapped_) {
            createInfo.pNext = &validationFeatures;
            logInfo("Vulkan validation: unique handles off (FSR frame generation calls the driver directly)");
        }

        VkResult result = vkCreateInstance(&createInfo, nullptr, &instance_);
        if (result != VK_SUCCESS) {
            error = concat("vkCreateInstance failed: ", resultName(result),
                           ". Check the Vulkan loader/ICD installation.");
            return false;
        }

        volkLoadInstance(instance_);

        if (enableValidation && vkCreateDebugUtilsMessengerEXT != nullptr) {
            VkDebugUtilsMessengerCreateInfoEXT messengerInfo{};
            messengerInfo.sType = VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT;
            messengerInfo.messageSeverity = VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT
                | VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT;
            messengerInfo.messageType = VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT
                | VK_DEBUG_UTILS_MESSAGE_TYPE_VALIDATION_BIT_EXT
                | VK_DEBUG_UTILS_MESSAGE_TYPE_PERFORMANCE_BIT_EXT;
            messengerInfo.pfnUserCallback = debugCallback;
            if (vkCreateDebugUtilsMessengerEXT(instance_, &messengerInfo, nullptr, &debugMessenger_)
                != VK_SUCCESS) {
                logWarn("vkCreateDebugUtilsMessengerEXT failed; continuing without messenger");
                debugMessenger_ = VK_NULL_HANDLE;
            }
        }

        logInfo(concat("Vulkan instance created (requested API ", apiVersionString(instanceApiVersion_),
                       ", loader ", apiVersionString(loaderVersion), ")"));
        return true;
    }

    bool createSurface(std::string& error)
    {
        if (!SDL_Vulkan_CreateSurface(window_, instance_, nullptr, &surface_)) {
            error = concat("SDL_Vulkan_CreateSurface failed: ", SDL_GetError(),
                           ". The window may not support Vulkan (headless/dummy video?).");
            return false;
        }
        return true;
    }

    bool pickPhysicalDevice(std::string& error)
    {
        std::uint32_t deviceCount = 0;
        VkResult result = vkEnumeratePhysicalDevices(instance_, &deviceCount, nullptr);
        if (result != VK_SUCCESS || deviceCount == 0) {
            error = "No Vulkan physical devices were reported by the loader/driver";
            return false;
        }

        std::vector<VkPhysicalDevice> devices(deviceCount);
        vkEnumeratePhysicalDevices(instance_, &deviceCount, devices.data());

        int bestScore = -1;
        for (const VkPhysicalDevice device : devices) {
            VkPhysicalDeviceProperties properties{};
            vkGetPhysicalDeviceProperties(device, &properties);

            const auto api = properties.apiVersion;
            if (api < VK_API_VERSION_1_3) {
                logInfo(concat("Skipping '", properties.deviceName, "': API ",
                               apiVersionString(api), " < 1.3"));
                continue;
            }

            VkPhysicalDeviceVulkan13Features features13{};
            features13.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES;
            VkPhysicalDeviceFeatures2 features2{};
            features2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2;
            features2.pNext = &features13;
            vkGetPhysicalDeviceFeatures2(device, &features2);
            if (!features13.dynamicRendering) {
                logInfo(concat("Skipping '", properties.deviceName,
                               "': dynamic rendering is not supported"));
                continue;
            }

            std::uint32_t queueFamilyCount = 0;
            vkGetPhysicalDeviceQueueFamilyProperties(device, &queueFamilyCount, nullptr);
            std::vector<VkQueueFamilyProperties> queueFamilies(queueFamilyCount);
            vkGetPhysicalDeviceQueueFamilyProperties(device, &queueFamilyCount,
                                                     queueFamilies.data());

            std::optional<std::uint32_t> graphicsFamily;
            std::optional<std::uint32_t> presentFamily;
            for (std::uint32_t i = 0; i < queueFamilyCount; ++i) {
                if ((queueFamilies[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) != 0) {
                    if (!graphicsFamily.has_value()) {
                        graphicsFamily = i;
                    }
                    VkBool32 presentSupport = VK_FALSE;
                    vkGetPhysicalDeviceSurfaceSupportKHR(device, i, surface_, &presentSupport);
                    if (presentSupport == VK_TRUE && !presentFamily.has_value()) {
                        presentFamily = i;
                    }
                }
            }
            if (!graphicsFamily.has_value() || !presentFamily.has_value()) {
                logInfo(concat("Skipping '", properties.deviceName,
                               "': no graphics+present queue family"));
                continue;
            }

            std::uint32_t extensionCount = 0;
            vkEnumerateDeviceExtensionProperties(device, nullptr, &extensionCount, nullptr);
            std::vector<VkExtensionProperties> deviceExtensions(extensionCount);
            if (extensionCount > 0) {
                vkEnumerateDeviceExtensionProperties(device, nullptr, &extensionCount,
                                                     deviceExtensions.data());
            }
            if (!hasExtension(deviceExtensions, VK_KHR_SWAPCHAIN_EXTENSION_NAME)) {
                logInfo(concat("Skipping '", properties.deviceName, "': VK_KHR_swapchain missing"));
                continue;
            }

            std::uint32_t formatCount = 0;
            vkGetPhysicalDeviceSurfaceFormatsKHR(device, surface_, &formatCount, nullptr);
            std::uint32_t presentModeCount = 0;
            vkGetPhysicalDeviceSurfacePresentModesKHR(device, surface_, &presentModeCount,
                                                      nullptr);
            if (formatCount == 0 || presentModeCount == 0) {
                logInfo(concat("Skipping '", properties.deviceName,
                               "': no surface formats or present modes"));
                continue;
            }

            int score = 0;
            if (properties.deviceType == VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU) {
                score += 100;
            } else if (properties.deviceType == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU) {
                score += 50;
            }
            if (api >= VK_API_VERSION_1_4) {
                score += 20;
            }
            logInfo(concat("Vulkan candidate: '", properties.deviceName, "' API ",
                           apiVersionString(api), " score ", score));

            if (score > bestScore) {
                bestScore = score;
                physicalDevice_ = device;
                graphicsFamily_ = graphicsFamily.value();
                presentFamily_ = presentFamily.value();
                deviceApiVersion_ = api;
                deviceName_ = properties.deviceName;
                switch (properties.deviceType) {
                case VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU:
                    deviceTypeName_ = "discrete GPU";
                    break;
                case VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU:
                    deviceTypeName_ = "integrated GPU";
                    break;
                default:
                    deviceTypeName_ = "other";
                    break;
                }
            }
        }

        if (physicalDevice_ == VK_NULL_HANDLE) {
            error =
                "No usable Vulkan device found (requires API 1.3+, dynamic rendering, graphics and "
                "present queues, VK_KHR_swapchain).";
            return false;
        }

        logInfo(concat("Selected Vulkan device: ", deviceName_, " (", deviceTypeName_, ", API ",
                       apiVersionString(deviceApiVersion_), ")"));
        return true;
    }

    // Device features the remaster frame and FSR use. The FSR runtimes (upscaler 4.x ML, 3.1, frame
    // generation) need 16-bit/8-bit shader types, subgroup size control, cooperative matrices (FSR 4 ML) and
    // more; the FSR sample enables what the device supports, and so does this, minus the robustness
    // features (which only cost time). The scene's remaster pipelines need independentBlend.
    struct RemasterDeviceFeatures {
        VkPhysicalDeviceFeatures2 features2{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
        VkPhysicalDeviceVulkan11Features features11{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES};
        VkPhysicalDeviceVulkan12Features features12{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES};
        VkPhysicalDeviceVulkan13Features features13{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
        VkPhysicalDeviceCooperativeMatrixFeaturesKHR cooperative{
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_COOPERATIVE_MATRIX_FEATURES_KHR};
        VkPhysicalDeviceShaderFloat8FeaturesEXT float8{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT8_FEATURES_EXT};
        // What the FSR runtimes' shaders declare besides (amd_fidelityfx_framegeneration_vk.dll: SPV_KHR_compute_
        // shader_derivatives, SPV_EXT_shader_image_int64; the FidelityFX sample enables them too). Each only when
        // the device offers it; a shader declaring one the device lacks is refused by the capability gate
        // (render/VulkanGuards.h fsrDeviceProcAddr) and FSR restarts without it.
        VkPhysicalDeviceComputeShaderDerivativesFeaturesKHR derivatives{
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_COMPUTE_SHADER_DERIVATIVES_FEATURES_KHR};
        VkPhysicalDeviceShaderImageAtomicInt64FeaturesEXT imageInt64{
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_IMAGE_ATOMIC_INT64_FEATURES_EXT};
        VkPhysicalDeviceShaderBfloat16FeaturesKHR bfloat16{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_BFLOAT16_FEATURES_KHR};
        VkPhysicalDeviceCooperativeMatrix2FeaturesNV cooperative2{
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_COOPERATIVE_MATRIX_2_FEATURES_NV};
        RayTracingDeviceFeatures rayTracing; // chained only when remaster.rt_* asks (docs/remaster/raytracing.md)
        std::vector<const char*> extensions;
    };

    // VK_EXT_robustness2 and VK_EXT_pipeline_robustness whenever the device has them, in Classic and the
    // remaster alike: an out-of-range buffer or image access then reads zero and drops the write, and a null
    // descriptor is legal, instead of faulting the GPU (with the FSR runtimes in the same queues, a fault
    // there takes the whole driver down).
    struct Robustness {
        VkPhysicalDeviceRobustness2FeaturesEXT robustness2{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ROBUSTNESS_2_FEATURES_EXT};
        VkPhysicalDevicePipelineRobustnessFeaturesEXT pipeline{
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_ROBUSTNESS_FEATURES_EXT};
    };

    // Chains the structs of the extensions the device offers at *tail (vkGetPhysicalDeviceFeatures2 then fills
    // them with what it supports, which is what gets enabled) and adds the extensions.
    static void chainRobustness(Robustness& robust, const std::vector<VkExtensionProperties>& available, void**& tail,
                                std::vector<const char*>& extensions)
    {
        if (hasExtension(available, VK_EXT_ROBUSTNESS_2_EXTENSION_NAME)) {
            *tail = &robust.robustness2;
            tail = &robust.robustness2.pNext;
            extensions.push_back(VK_EXT_ROBUSTNESS_2_EXTENSION_NAME);
        }
        if (hasExtension(available, VK_EXT_PIPELINE_ROBUSTNESS_EXTENSION_NAME)) {
            *tail = &robust.pipeline;
            tail = &robust.pipeline.pNext;
            extensions.push_back(VK_EXT_PIPELINE_ROBUSTNESS_EXTENSION_NAME);
        }
    }

    static void logRobustness(const Robustness& robust, VkBool32 robustBufferAccess, VkBool32 robustImageAccess)
    {
        logInfo(concat("Vulkan robustness: robustBufferAccess ", robustBufferAccess == VK_TRUE, " robustImageAccess ",
                       robustImageAccess == VK_TRUE, " robustBufferAccess2 ",
                       robust.robustness2.robustBufferAccess2 == VK_TRUE, " robustImageAccess2 ",
                       robust.robustness2.robustImageAccess2 == VK_TRUE, " nullDescriptor ",
                       robust.robustness2.nullDescriptor == VK_TRUE, " pipelineRobustness ",
                       robust.pipeline.pipelineRobustness == VK_TRUE));
    }

    void prepareRemasterDevice(RemasterDeviceFeatures& f, Robustness& robust, VkDeviceCreateInfo& createInfo)
    {
        std::uint32_t count = 0;
        vkEnumerateDeviceExtensionProperties(physicalDevice_, nullptr, &count, nullptr);
        std::vector<VkExtensionProperties> available(count);
        vkEnumerateDeviceExtensionProperties(physicalDevice_, nullptr, &count, available.data());
        f.extensions = {VK_KHR_SWAPCHAIN_EXTENSION_NAME};
        const bool cooperative = hasExtension(available, VK_KHR_COOPERATIVE_MATRIX_EXTENSION_NAME);
        const bool float8 = hasExtension(available, VK_EXT_SHADER_FLOAT8_EXTENSION_NAME);
        f.features2.pNext = &f.features11;
        f.features11.pNext = &f.features12;
        f.features12.pNext = &f.features13;
        void** tail = &f.features13.pNext;
        if (cooperative) {
            *tail = &f.cooperative;
            tail = &f.cooperative.pNext;
            f.extensions.push_back(VK_KHR_COOPERATIVE_MATRIX_EXTENSION_NAME);
        }
        if (float8) {
            *tail = &f.float8;
            tail = &f.float8.pNext;
            f.extensions.push_back(VK_EXT_SHADER_FLOAT8_EXTENSION_NAME);
        }
        const auto chainIf = [&](const char* extension, auto& features) {
            if (hasExtension(available, extension)) {
                *tail = &features;
                tail = &features.pNext;
                f.extensions.push_back(extension);
            }
        };
        chainIf(VK_KHR_COMPUTE_SHADER_DERIVATIVES_EXTENSION_NAME, f.derivatives);
        chainIf(VK_EXT_SHADER_IMAGE_ATOMIC_INT64_EXTENSION_NAME, f.imageInt64);
        chainIf(VK_KHR_SHADER_BFLOAT16_EXTENSION_NAME, f.bfloat16);
        chainIf(VK_NV_COOPERATIVE_MATRIX_2_EXTENSION_NAME, f.cooperative2);
        // Remaster ray tracing (docs/remaster/raytracing.md): the ray query extensions only when a
        // remaster.rt_* setting asks and the device has them.
        const RayTracingSettings& rt = options_.remaster.rayTracing;
        if (rt.anyAsked() || rt.stats) {
            rayTracingCaps_ = queryRemasterCaps(physicalDevice_);
            if (rt.rayTracingAsked() && rayTracingCaps_.rayQuery && !rt.forceUnsupported) {
                *tail = f.rayTracing.chain(nullptr);
                tail = f.rayTracing.tail();
                f.extensions.insert(f.extensions.end(), f.rayTracing.extensions.begin(),
                                    f.rayTracing.extensions.end());
                deviceRayQuery_ = true;
            }
        }
        if (options_.remaster.hdr != RemasterHdr::Off && hasExtension(available, VK_EXT_HDR_METADATA_EXTENSION_NAME)) {
            f.extensions.push_back(VK_EXT_HDR_METADATA_EXTENSION_NAME);
            hdrMetadata_ = true;
        }
        // VRAM budget queries (render/VulkanMemoryBudget.h): query-only, no effect on rendering.
        if (hasExtension(available, VK_EXT_MEMORY_BUDGET_EXTENSION_NAME)) {
            f.extensions.push_back(VK_EXT_MEMORY_BUDGET_EXTENSION_NAME);
            memoryBudget_ = true;
        }
        chainRobustness(robust, available, tail, f.extensions);
        vkGetPhysicalDeviceFeatures2(physicalDevice_, &f.features2);
        // robustBufferAccess and robustImageAccess stay as supported (robustBufferAccess2 requires the first).
        robust.robustness2.robustBufferAccess2 =
            robust.robustness2.robustBufferAccess2 == VK_TRUE && f.features2.features.robustBufferAccess == VK_TRUE
            ? VK_TRUE : VK_FALSE;
        // The features go through VkPhysicalDeviceFeatures2 only: with it in the chain pEnabledFeatures must be
        // null (VUID-VkDeviceCreateInfo-pNext-00373), so anisotropy is set here.
        f.features2.features.samplerAnisotropy = anisotropyEnabled_ ? VK_TRUE : VK_FALSE;
        createInfo.pEnabledFeatures = nullptr;
        f.features12.bufferDeviceAddressCaptureReplay = VK_FALSE;
        f.features12.bufferDeviceAddressMultiDevice = VK_FALSE;
        f.features13.dynamicRendering = VK_TRUE;
        f.cooperative.cooperativeMatrixRobustBufferAccess = VK_FALSE;
        f.imageInt64.sparseImageInt64Atomics = VK_FALSE; // no sparse images here
        f.cooperative2.cooperativeMatrixWorkgroupScope = VK_FALSE;
        f.cooperative2.cooperativeMatrixFlexibleDimensions = VK_FALSE;
        if (deviceRayQuery_) {
            f.rayTracing.trim();
        }
        createInfo.pNext = &f.features2;
        createInfo.enabledExtensionCount = static_cast<std::uint32_t>(f.extensions.size());
        createInfo.ppEnabledExtensionNames = f.extensions.data();
        remasterDevice_ = true;
        logRobustness(robust, f.features2.features.robustBufferAccess, f.features13.robustImageAccess);
        logInfo(concat("Vulkan remaster device: independentBlend ", f.features2.features.independentBlend == VK_TRUE,
                       " cooperativeMatrix ", cooperative && f.cooperative.cooperativeMatrix == VK_TRUE, " float8 ",
                       float8 && f.float8.shaderFloat8 == VK_TRUE, " float16 ", f.features12.shaderFloat16 == VK_TRUE,
                       " subgroupSizeControl ", f.features13.subgroupSizeControl == VK_TRUE, " computeDerivatives ",
                       f.derivatives.computeDerivativeGroupLinear == VK_TRUE, " imageInt64Atomics ",
                       f.imageInt64.shaderImageInt64Atomics == VK_TRUE, " bfloat16 ", f.bfloat16.shaderBFloat16Type == VK_TRUE,
                       " VK_NV_cooperative_matrix2 ", hasExtension(available, VK_NV_COOPERATIVE_MATRIX_2_EXTENSION_NAME)));
    }

    // On screen: not --hidden or --headless, and the window is neither hidden nor minimized right now.
    bool windowShown() const
    {
        return !options_.hidden && !options_.headless && window_ != nullptr
            && (SDL_GetWindowFlags(window_) & (SDL_WINDOW_HIDDEN | SDL_WINDOW_MINIMIZED)) == 0;
    }

    bool createDevice(std::string& error)
    {
        static const float priorities[16] = {1.0f, 1.0f, 1.0f, 1.0f, 1.0f, 1.0f, 1.0f, 1.0f,
                                             1.0f, 1.0f, 1.0f, 1.0f, 1.0f, 1.0f, 1.0f, 1.0f};
        std::uint32_t familyCount = 0;
        vkGetPhysicalDeviceQueueFamilyProperties(physicalDevice_, &familyCount, nullptr);
        std::vector<VkQueueFamilyProperties> familyProps(familyCount);
        vkGetPhysicalDeviceQueueFamilyProperties(physicalDevice_, &familyCount, familyProps.data());
        std::vector<std::uint32_t> used(familyCount, 0);
        used[graphicsFamily_] = 1;
        used[presentFamily_] = 1;
        // FSR frame generation: the swapchain also wants an async compute, a present and an image acquire
        // queue of its own (AMD's FidelityFX sample picks them the same way). Classic and the remaster frame
        // without it keep the single queue per family.
        struct Pick {
            std::uint32_t family = UINT32_MAX;
            std::uint32_t index = 0;
        };
        Pick fgAsync;
        Pick fgPresent;
        Pick fgAcquire;
        const bool fgAsked = options_.remaster.enabled && options_.remaster.frameGeneration;
        if (fgAsked && !windowShown()) {
            // The frame generation swapchain presents from its own threads and paces to the display; on a hidden
            // or minimized window that is never shown it has nothing to pace to (a run like that blacked the
            // screen). Refused, logged, and no queues reserved for it.
            fgUnavailable_ = "the window is hidden or minimized; frame generation needs a shown window";
            logWarn(concat("Remaster frame generation: off (", fgUnavailable_, ")"));
        }
        if (fgAsked && fgUnavailable_.empty()) {
            auto take = [&](auto accept) {
                for (std::uint32_t f = 0; f < familyCount; ++f) {
                    if (accept(f) && used[f] < std::min<std::uint32_t>(familyProps[f].queueCount, 16u)) {
                        return Pick{f, used[f]++};
                    }
                }
                return Pick{};
            };
            auto flags = [&](std::uint32_t f) { return familyProps[f].queueFlags; };
            auto presents = [&](std::uint32_t f) {
                VkBool32 supported = VK_FALSE;
                vkGetPhysicalDeviceSurfaceSupportKHR(physicalDevice_, f, surface_, &supported);
                return supported == VK_TRUE;
            };
            // Video and optical flow families take no part (RX 9070 XT, driver 26.11.2: family 3 is video encode
            // only; FSR 4.0.0's swapchain crashed in amdvlk64.dll while creating with its image acquire queue there).
            constexpr VkQueueFlags kGeneral = VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT | VK_QUEUE_TRANSFER_BIT;
            auto general = [&](std::uint32_t f) { return (flags(f) & kGeneral) != 0; };
            auto graphics = [&](std::uint32_t f) { return (flags(f) & VK_QUEUE_GRAPHICS_BIT) != 0; };
            auto compute = [&](std::uint32_t f) { return (flags(f) & VK_QUEUE_COMPUTE_BIT) != 0; };
            fgAsync = take([&](std::uint32_t f) { return compute(f) && !graphics(f); });
            // Present: the FidelityFX sample's first choice is a graphics + compute family that presents (a second
            // queue of the game's family on AMD); the SDK then composes on the present queue. Then compute, then
            // transfer, always presentable.
            fgPresent = take([&](std::uint32_t f) { return presents(f) && graphics(f) && compute(f); });
            if (fgPresent.family == UINT32_MAX) {
                fgPresent = take([&](std::uint32_t f) { return presents(f) && compute(f); });
            }
            if (fgPresent.family == UINT32_MAX) {
                fgPresent = take([&](std::uint32_t f) { return presents(f) && general(f); });
            }
            // Image acquire needs no capability; the sample prefers a family without graphics, compute and
            // transfer, which on this AMD driver is the video encode family. Here: a transfer-only family, then a
            // compute one without graphics, then any general family.
            fgAcquire = take([&](std::uint32_t f) {
                return (flags(f) & VK_QUEUE_TRANSFER_BIT) != 0 && !compute(f) && !graphics(f);
            });
            if (fgAcquire.family == UINT32_MAX) {
                fgAcquire = take([&](std::uint32_t f) { return compute(f) && !graphics(f); });
            }
            if (fgAcquire.family == UINT32_MAX) {
                fgAcquire = take(general);
            }
            if (fgPresent.family == UINT32_MAX || fgAcquire.family == UINT32_MAX) {
                fgUnavailable_ = "no spare GPU queues for frame generation";
            }
        }

        std::vector<VkDeviceQueueCreateInfo> queueInfos;
        for (std::uint32_t f = 0; f < familyCount; ++f) {
            if (used[f] == 0) {
                continue;
            }
            VkDeviceQueueCreateInfo queueInfo{};
            queueInfo.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO;
            queueInfo.queueFamilyIndex = f;
            queueInfo.queueCount = used[f];
            queueInfo.pQueuePriorities = priorities;
            queueInfos.push_back(queueInfo);
        }

        VkPhysicalDeviceVulkan13Features features13{};
        features13.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES;
        features13.dynamicRendering = VK_TRUE;

        std::vector<const char*> deviceExtensions{VK_KHR_SWAPCHAIN_EXTENSION_NAME};
        std::uint32_t extensionCount = 0;
        vkEnumerateDeviceExtensionProperties(physicalDevice_, nullptr, &extensionCount, nullptr);
        std::vector<VkExtensionProperties> availableExtensions(extensionCount);
        vkEnumerateDeviceExtensionProperties(physicalDevice_, nullptr, &extensionCount, availableExtensions.data());
        Robustness robust;

        // Remaster anisotropy (S16-03): the feature is enabled only when asked for and present.
        VkPhysicalDeviceFeatures supported{};
        vkGetPhysicalDeviceFeatures(physicalDevice_, &supported);
        VkPhysicalDeviceFeatures enabled{};
        anisotropyEnabled_ = options_.remaster.anisotropyLevel() > 1 && supported.samplerAnisotropy == VK_TRUE
            && !options_.remaster.postFalls("anisotropy");
        enabled.samplerAnisotropy = anisotropyEnabled_ ? VK_TRUE : VK_FALSE;

        VkDeviceCreateInfo createInfo{};
        createInfo.sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO;
        createInfo.pNext = &features13;
        createInfo.pEnabledFeatures = &enabled;
        createInfo.queueCreateInfoCount = static_cast<std::uint32_t>(queueInfos.size());
        createInfo.pQueueCreateInfos = queueInfos.data();

        // Remaster (docs/remaster/frame.md): only when the settings ask for it at start. Classic gets the
        // robustness features (and anisotropy when asked for) on top of dynamic rendering.
        RemasterDeviceFeatures remasterFeatures;
        if (options_.remaster.enabled) {
            prepareRemasterDevice(remasterFeatures, robust, createInfo);
        } else {
            void* chain = nullptr;
            void** tail = &chain;
            chainRobustness(robust, availableExtensions, tail, deviceExtensions);
            VkPhysicalDeviceVulkan13Features supported13{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES};
            supported13.pNext = chain;
            VkPhysicalDeviceFeatures2 query{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2};
            query.pNext = &supported13;
            vkGetPhysicalDeviceFeatures2(physicalDevice_, &query);
            enabled.robustBufferAccess = query.features.robustBufferAccess;
            features13.robustImageAccess = supported13.robustImageAccess;
            // The scene fragment shaders built for SPIR-V 1.6 declare DemoteToHelperInvocation (their discard):
            // without the feature the driver runs them outside the spec (VUID-VkShaderModuleCreateInfo-pCode-08740).
            // Core and mandatory in Vulkan 1.3.
            features13.shaderDemoteToHelperInvocation = supported13.shaderDemoteToHelperInvocation;
            robust.robustness2.robustBufferAccess2 =
                robust.robustness2.robustBufferAccess2 == VK_TRUE && enabled.robustBufferAccess == VK_TRUE ? VK_TRUE
                                                                                                          : VK_FALSE;
            features13.pNext = chain;
            if (hasExtension(availableExtensions, VK_EXT_MEMORY_BUDGET_EXTENSION_NAME)) {
                deviceExtensions.push_back(VK_EXT_MEMORY_BUDGET_EXTENSION_NAME); // query-only (VRAM budget)
                memoryBudget_ = true;
            }
            createInfo.enabledExtensionCount = static_cast<std::uint32_t>(deviceExtensions.size());
            createInfo.ppEnabledExtensionNames = deviceExtensions.data();
            logRobustness(robust, enabled.robustBufferAccess, features13.robustImageAccess);
        }

        const VkResult result = vkCreateDevice(physicalDevice_, &createInfo, nullptr, &device_);
        if (result != VK_SUCCESS) {
            error = concat("vkCreateDevice failed: ", resultName(result));
            return false;
        }

        volkLoadDevice(device_);
        // Before any other device call: only manifest-verified shaders reach the driver, and a lost device ends
        // the process at the first call that reports it (render/VulkanGuards.h).
        installVulkanGuards();
        // Every module (ours, the FSR runtimes') may declare only what this create info enabled.
        setDeviceShaderSupport(describeDevice(createInfo, physicalDevice_, deviceApiVersion_));
        setVramBudgetExtension(memoryBudget_);
        {
            const VramBudget vram = queryVramBudget(physicalDevice_);
            logInfo(concat("Vulkan VRAM: budget ", vram.budget / (1024u * 1024u), " MiB, in use ",
                           vram.usage / (1024u * 1024u), " MiB",
                           vram.fromDriver ? " (VK_EXT_memory_budget)" : " (heap size; VK_EXT_memory_budget absent)"));
        }
        vkGetDeviceQueue(device_, graphicsFamily_, 0, &graphicsQueue_);
        vkGetDeviceQueue(device_, presentFamily_, 0, &presentQueue_);
        gpuIdleQueues() = {graphicsQueue_, presentQueue_}; // bounded idle waits (render/GpuFatal.h gpuIdle)
        if (fgPresent.family != UINT32_MAX && fgAcquire.family != UINT32_MAX) {
            fgQueues_.game = {graphicsQueue_, graphicsFamily_};
            if (fgAsync.family != UINT32_MAX) {
                vkGetDeviceQueue(device_, fgAsync.family, fgAsync.index, &fgQueues_.asyncCompute.queue);
                fgQueues_.asyncCompute.family = fgAsync.family;
            }
            vkGetDeviceQueue(device_, fgPresent.family, fgPresent.index, &fgQueues_.present.queue);
            fgQueues_.present.family = fgPresent.family;
            vkGetDeviceQueue(device_, fgAcquire.family, fgAcquire.index, &fgQueues_.imageAcquire.queue);
            fgQueues_.imageAcquire.family = fgAcquire.family;
            fgQueuesReady_ = true;
            logInfo(concat("Frame generation queues: present family ", fgPresent.family, " #", fgPresent.index,
                           ", image acquire family ", fgAcquire.family, " #", fgAcquire.index, ", async compute ",
                           fgAsync.family == UINT32_MAX ? std::string("none")
                                                        : concat("family ", fgAsync.family, " #", fgAsync.index)));
            // Every family as the driver reports it: flags, queue count, present support (what the picks rest on).
            for (std::uint32_t f = 0; f < familyCount; ++f) {
                VkBool32 presentable = VK_FALSE;
                vkGetPhysicalDeviceSurfaceSupportKHR(physicalDevice_, f, surface_, &presentable);
                const VkQueueFlags q = familyProps[f].queueFlags;
                std::string names;
                const auto add = [&](VkQueueFlags bit, const char* name) {
                    if ((q & bit) != 0) {
                        names += concat(names.empty() ? "" : "|", name);
                    }
                };
                add(VK_QUEUE_GRAPHICS_BIT, "graphics");
                add(VK_QUEUE_COMPUTE_BIT, "compute");
                add(VK_QUEUE_TRANSFER_BIT, "transfer");
                add(VK_QUEUE_SPARSE_BINDING_BIT, "sparse");
                add(VK_QUEUE_PROTECTED_BIT, "protected");
                add(VK_QUEUE_VIDEO_DECODE_BIT_KHR, "video_decode");
                add(VK_QUEUE_VIDEO_ENCODE_BIT_KHR, "video_encode");
                add(VK_QUEUE_OPTICAL_FLOW_BIT_NV, "optical_flow");
                logInfo(concat("Frame generation queue family ", f, ": flags 0x", std::hex, q, std::dec, " (",
                               names.empty() ? std::string("none") : names, "), ", familyProps[f].queueCount,
                               " queues, ", used[f], " taken, present ", presentable == VK_TRUE ? "yes" : "no",
                               f == graphicsFamily_ ? ", game queue" : "", f == fgPresent.family ? ", FG present" : "",
                               f == fgAcquire.family ? ", FG image acquire" : "",
                               f == fgAsync.family ? ", FG async compute" : ""));
            }
        }
        return true;
    }

    bool createCommandResources(std::string& error)
    {
        VkCommandPoolCreateInfo poolInfo{};
        poolInfo.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO;
        poolInfo.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
        poolInfo.queueFamilyIndex = graphicsFamily_;

        VkResult result = vkCreateCommandPool(device_, &poolInfo, nullptr, &commandPool_);
        if (result != VK_SUCCESS) {
            error = concat("vkCreateCommandPool failed: ", resultName(result));
            return false;
        }

        VkCommandBufferAllocateInfo allocateInfo{};
        allocateInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
        allocateInfo.commandPool = commandPool_;
        allocateInfo.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        allocateInfo.commandBufferCount = kMaxFramesInFlight;
        result = vkAllocateCommandBuffers(device_, &allocateInfo, commandBuffers_.data());
        if (result != VK_SUCCESS) {
            error = concat("vkAllocateCommandBuffers failed: ", resultName(result));
            return false;
        }
        return true;
    }

    bool createFrameSync(std::string& error)
    {
        VkSemaphoreCreateInfo semaphoreInfo{};
        semaphoreInfo.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO;
        VkFenceCreateInfo fenceInfo{};
        fenceInfo.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
        fenceInfo.flags = VK_FENCE_CREATE_SIGNALED_BIT;

        for (std::uint32_t i = 0; i < kMaxFramesInFlight; ++i) {
            VkResult result =
                vkCreateSemaphore(device_, &semaphoreInfo, nullptr, &imageAvailable_[i]);
            if (result != VK_SUCCESS) {
                error = concat("vkCreateSemaphore(imageAvailable) failed: ", resultName(result));
                return false;
            }
            result = vkCreateFence(device_, &fenceInfo, nullptr, &inFlightFences_[i]);
            if (result != VK_SUCCESS) {
                error = concat("vkCreateFence failed: ", resultName(result));
                return false;
            }
        }
        return true;
    }

    bool createSwapchain(std::string& error)
    {
        VkSurfaceCapabilitiesKHR capabilities{};
        VkResult result = vkGetPhysicalDeviceSurfaceCapabilitiesKHR(physicalDevice_, surface_,
                                                                    &capabilities);
        if (result != VK_SUCCESS) {
            error = concat("vkGetPhysicalDeviceSurfaceCapabilitiesKHR failed: ",
                           resultName(result));
            return false;
        }

        std::uint32_t formatCount = 0;
        vkGetPhysicalDeviceSurfaceFormatsKHR(physicalDevice_, surface_, &formatCount, nullptr);
        std::vector<VkSurfaceFormatKHR> formats(formatCount);
        if (formatCount > 0) {
            vkGetPhysicalDeviceSurfaceFormatsKHR(physicalDevice_, surface_, &formatCount,
                                                 formats.data());
        }

        std::uint32_t presentModeCount = 0;
        vkGetPhysicalDeviceSurfacePresentModesKHR(physicalDevice_, surface_, &presentModeCount,
                                                  nullptr);
        std::vector<VkPresentModeKHR> presentModes(presentModeCount);
        if (presentModeCount > 0) {
            vkGetPhysicalDeviceSurfacePresentModesKHR(physicalDevice_, surface_,
                                                      &presentModeCount, presentModes.data());
        }

        if (formats.empty() || presentModes.empty()) {
            error = "Surface reports no formats or present modes";
            return false;
        }

        VkSurfaceFormatKHR chosenFormat = formats.front();
        bool formatFound = false;
        // Classic parity: the reference GL path writes texture-space values
        // straight to the default framebuffer. Prefer a UNORM swapchain here
        // too; an SRGB swapchain would encode the already-sRGB texels a second
        // time and wash the whole scene out.
        constexpr std::array<VkFormat, 4> preferredFormats{
            VK_FORMAT_B8G8R8A8_UNORM, VK_FORMAT_R8G8B8A8_UNORM, VK_FORMAT_B8G8R8A8_SRGB,
            VK_FORMAT_R8G8B8A8_SRGB};
        for (const VkFormat preferred : preferredFormats) {
            for (const VkSurfaceFormatKHR& candidate : formats) {
                if (candidate.format == preferred) {
                    chosenFormat = candidate;
                    formatFound = true;
                    break;
                }
            }
            if (formatFound) {
                break;
            }
        }
        if (!formatFound) {
            logWarn(concat("No preferred swapchain format found; using ",
                           formatName(formats.front().format)));
        }

        // Remaster HDR output: HDR10 (PQ) or scRGB when asked for and offered; otherwise the SDR format above.
        hdrMode_ = 0;
        if (hdrInstance_ && !hdrRefused_) {
            const auto offered = [&](VkFormat format, VkColorSpaceKHR space) -> const VkSurfaceFormatKHR* {
                for (const VkSurfaceFormatKHR& candidate : formats) {
                    if (candidate.format == format && candidate.colorSpace == space) {
                        return &candidate;
                    }
                }
                return nullptr;
            };
            const VkSurfaceFormatKHR* hdr10 = offered(VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_COLOR_SPACE_HDR10_ST2084_EXT);
            const VkSurfaceFormatKHR* scrgb = offered(VK_FORMAT_R16G16B16A16_SFLOAT, VK_COLOR_SPACE_EXTENDED_SRGB_LINEAR_EXT);
            const bool wantScrgb = options_.remaster.hdr == RemasterHdr::ScRgb;
            const VkSurfaceFormatKHR* pick = wantScrgb ? (scrgb != nullptr ? scrgb : hdr10)
                                                       : (hdr10 != nullptr ? hdr10 : scrgb);
            if (pick != nullptr) {
                chosenFormat = *pick;
                hdrMode_ = pick == hdr10 ? 1 : 2;
            } else {
                logWarn("The surface offers no HDR10/scRGB format: HDR output off");
            }
        }

        // On a recreation the output stays what it was while the surface still offers it: a Windows HDR toggle
        // or a move to another monitor never switches the output by itself. Only when the surface stops
        // offering it (HDR turned off for this monitor) does the output change, and then the remaster frame's
        // output pass is rebuilt for it below (HDR10 or scRGB values must never reach an SDR swapchain).
        bool outputChanged = false;
        if (formatChosen_) {
            const bool kept = std::any_of(formats.begin(), formats.end(), [&](const VkSurfaceFormatKHR& candidate) {
                return candidate.format == format_ && candidate.colorSpace == colorSpace_;
            });
            if (kept) {
                chosenFormat = {format_, colorSpace_};
                hdrMode_ = colorSpace_ == VK_COLOR_SPACE_HDR10_ST2084_EXT              ? 1
                    : colorSpace_ == VK_COLOR_SPACE_EXTENDED_SRGB_LINEAR_EXT ? 2
                                                                             : 0;
            } else {
                outputChanged = true;
                const VkFormat newUi = hdrMode_ != 0 ? VK_FORMAT_B8G8R8A8_UNORM : chosenFormat.format;
                if (newUi != uiFormat_ || (hdrMode_ != 0 && !remasterAvailable_)) {
                    error = concat("Surface format changed on swapchain recreation (", formatName(format_),
                                   " -> ", formatName(chosenFormat.format),
                                   "); the UI pipelines were built for the original format");
                    return false;
                }
                logWarn(concat("The surface no longer offers ", formatName(format_), " (colour space ", colorSpace_,
                               "): output now ", formatName(chosenFormat.format), " colour space ",
                               chosenFormat.colorSpace, " (", hdrMode_ == 1 ? "HDR10" : hdrMode_ == 2 ? "scRGB" : "SDR",
                               ")"));
            }
        }

        VkExtent2D extent = capabilities.currentExtent;
        if (extent.width == std::numeric_limits<std::uint32_t>::max()) {
            int width = 0;
            int height = 0;
            SDL_GetWindowSizeInPixels(window_, &width, &height);
            extent.width = static_cast<std::uint32_t>(std::clamp(width, 64, 16384));
            extent.height = static_cast<std::uint32_t>(std::clamp(height, 64, 16384));
            extent.width = std::clamp(extent.width, capabilities.minImageExtent.width,
                                      capabilities.maxImageExtent.width);
            extent.height = std::clamp(extent.height, capabilities.minImageExtent.height,
                                       capabilities.maxImageExtent.height);
        }
        if (extent.width == 0 || extent.height == 0) {
            // A minimized window's surface (Windows reports 0x0): no swapchain can be made for it
            // (VUID-VkSwapchainCreateInfoKHR-imageExtent-01689). renderFrame waits until it has an area again.
            error = "the window's surface has no area (minimized)";
            return false;
        }

        std::uint32_t imageCount = capabilities.minImageCount + 1;
        if (capabilities.maxImageCount > 0 && imageCount > capabilities.maxImageCount) {
            imageCount = capabilities.maxImageCount;
        }
        if (imageCount < 2) {
            imageCount = 2;
        }

        VkPresentModeKHR presentMode = VK_PRESENT_MODE_FIFO_KHR;
        if (!options_.vsync) {
            for (const VkPresentModeKHR mode : presentModes) {
                if (mode == VK_PRESENT_MODE_MAILBOX_KHR) {
                    presentMode = mode;
                    break;
                }
            }
            if (presentMode == VK_PRESENT_MODE_FIFO_KHR) {
                logWarn("MAILBOX present mode unavailable; using FIFO with --no-vsync");
            }
        }

        VkSwapchainCreateInfoKHR createInfo{};
        createInfo.sType = VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR;
        createInfo.surface = surface_;
        createInfo.minImageCount = imageCount;
        createInfo.imageFormat = chosenFormat.format;
        createInfo.imageColorSpace = chosenFormat.colorSpace;
        createInfo.imageExtent = extent;
        createInfo.imageArrayLayers = 1;
        // TRANSFER_SRC lets the video effect pass copy the finished scene.
        createInfo.imageUsage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
            | ((capabilities.supportedUsageFlags & VK_IMAGE_USAGE_TRANSFER_SRC_BIT)
                   ? VK_IMAGE_USAGE_TRANSFER_SRC_BIT : 0u);
        createInfo.imageSharingMode = VK_SHARING_MODE_EXCLUSIVE;
        createInfo.preTransform = capabilities.currentTransform;
        createInfo.compositeAlpha = pickCompositeAlpha(capabilities.supportedCompositeAlpha);
        createInfo.presentMode = presentMode;
        createInfo.clipped = VK_TRUE;
        createInfo.oldSwapchain = VK_NULL_HANDLE;

        result = vkCreateSwapchainKHR(device_, &createInfo, nullptr, &swapchain_);
        if (result != VK_SUCCESS) {
            error = concat("vkCreateSwapchainKHR failed: ", resultName(result));
            return false;
        }
        // FSR frame generation takes the swapchain over (its images, acquire and present). If it cannot,
        // the plain swapchain stays and the reason is shown like the upscaler's.
        if (fgQueuesReady_ && fgUnavailable_.empty() && !windowShown()) {
            fgUnavailable_ = "the window is hidden or minimized; frame generation needs a shown window";
            logWarn(concat("Remaster frame generation: off (", fgUnavailable_, ")"));
        }
        if (fgQueuesReady_ && fgUnavailable_.empty()) {
            std::string fgError;
            const VkSwapchainKHR plain = swapchain_;
            if (!frameGen_.wrapSwapchain(physicalDevice_, device_, createInfo, swapchain_, fgQueues_, fgError)) {
                fgUnavailable_ = fgError;
                logWarn(concat("Remaster frame generation: off (", fgError, ")"));
                if (swapchain_ == VK_NULL_HANDLE) {
                    // wrapSwapchain cleared the handle: the SDK normally destroyed the plain swapchain. If it
                    // failed before that, the surface is still taken and the plain swapchain is still good.
                    result = vkCreateSwapchainKHR(device_, &createInfo, nullptr, &swapchain_);
                    if (result == VK_ERROR_NATIVE_WINDOW_IN_USE_KHR) {
                        swapchain_ = plain;
                        result = VK_SUCCESS;
                    }
                    if (result != VK_SUCCESS) {
                        swapchain_ = VK_NULL_HANDLE;
                        error = concat("vkCreateSwapchainKHR failed: ", resultName(result));
                        return false;
                    }
                }
            }
        }

        format_ = chosenFormat.format;
        colorSpace_ = chosenFormat.colorSpace;
        // The UI, previews and ImGui draw SDR; with HDR output they draw into the remaster frame's SDR layer.
        uiFormat_ = hdrMode_ != 0 ? VK_FORMAT_B8G8R8A8_UNORM : format_;
        formatChosen_ = true;
        if (outputChanged && remasterAvailable_) {
            // The output pass (compose / HDR encode), the HUD-less image and the tone map follow the new output.
            // The device is idle here (recreateSwapchain) and frame generation is quiesced.
            frame_.shutdown();
            std::string frameError;
            if (!frame_.initialize(device_, physicalDevice_, format_, sceneRenderer_.depthFormat(), frameError, hdrMode_,
                                   uiFormat_)) {
                error = concat("remaster output pass for the new surface format failed: ", frameError);
                return false;
            }
            postFx_.shutdown();
            enablePostFx();
        }
        if (hdrMode_ != 0) {
            refreshDisplayHdr();
            updateHdrLevels(); // the levels (peak clamped to the display) and the swapchain's HDR metadata
        }
        extent_ = extent;
        presentMode_ = presentMode;

        std::uint32_t swapchainImageCount = 0;
        if (frameGen_.wrapped()) {
            frameGen_.getImages(device_, swapchain_, &swapchainImageCount, nullptr);
            swapchainImages_.resize(swapchainImageCount);
            frameGen_.getImages(device_, swapchain_, &swapchainImageCount, swapchainImages_.data());
            logInfo(concat("Frame generation swapchain: ", swapchainImageCount, " images (asked ",
                           createInfo.minImageCount, ")"));
        } else {
            vkGetSwapchainImagesKHR(device_, swapchain_, &swapchainImageCount, nullptr);
            swapchainImages_.resize(swapchainImageCount);
            if (swapchainImageCount > 0) {
                vkGetSwapchainImagesKHR(device_, swapchain_, &swapchainImageCount,
                                        swapchainImages_.data());
            }
        }

        swapchainViews_.resize(swapchainImages_.size(), VK_NULL_HANDLE);
        for (std::size_t i = 0; i < swapchainImages_.size(); ++i) {
            VkImageViewCreateInfo viewInfo{};
            viewInfo.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
            viewInfo.image = swapchainImages_[i];
            viewInfo.viewType = VK_IMAGE_VIEW_TYPE_2D;
            viewInfo.format = format_;
            viewInfo.components = {VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_IDENTITY,
                                   VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_IDENTITY};
            viewInfo.subresourceRange.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
            viewInfo.subresourceRange.baseMipLevel = 0;
            viewInfo.subresourceRange.levelCount = 1;
            viewInfo.subresourceRange.baseArrayLayer = 0;
            viewInfo.subresourceRange.layerCount = 1;
            result = vkCreateImageView(device_, &viewInfo, nullptr, &swapchainViews_[i]);
            if (result != VK_SUCCESS) {
                error = concat("vkCreateImageView failed: ", resultName(result));
                return false;
            }
        }

        VkSemaphoreCreateInfo semaphoreInfo{};
        semaphoreInfo.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO;
        renderFinished_.resize(swapchainImages_.size(), VK_NULL_HANDLE);
        for (std::size_t i = 0; i < renderFinished_.size(); ++i) {
            result = vkCreateSemaphore(device_, &semaphoreInfo, nullptr, &renderFinished_[i]);
            if (result != VK_SUCCESS) {
                error = concat("vkCreateSemaphore(renderFinished) failed: ", resultName(result));
                return false;
            }
        }

        if (sceneReady_) {
            std::string resizeError;
            sceneRenderer_.resize(extent_, resizeError);
            if (!resizeError.empty()) {
                logError(concat("Vulkan scene depth resize failed: ", resizeError));
            }
            std::string postResizeError;
            postRenderer_.resize(extent_, postResizeError);
            if (!postResizeError.empty()) {
                logError(concat("Vulkan video effect target resize failed: ", postResizeError));
            }
            if (remasterActive_) {
                configureRemaster();
            }
        }

        info_.swapchain =
            concat(formatName(format_), " ", extent_.width, "x", extent_.height, ", ",
                   swapchainImages_.size(), " images, ", presentModeName(presentMode_));
        logInfo(concat("Vulkan swapchain: ", info_.swapchain));
        return true;
    }

    bool recreateSwapchain(std::string& error)
    {
        quiesceFrameGen();
        gpuIdle(device_, "vkDeviceWaitIdle (swapchain recreation)");
        for (std::uint32_t slot = 0; slot < kMaxFramesInFlight; ++slot) {
            harvestRecorded(slot); // the device is idle: every recorded frame is complete
        }
        destroySwapchain();
        if (!createSwapchain(error)) {
            return false;
        }
        if (imguiInitialized_) {
            ImGui_ImplVulkan_SetMinImageCount(static_cast<std::uint32_t>(swapchainImages_.size()));
        }
        pendingRecreate_ = false;
        return true;
    }

    void destroySwapchain()
    {
        if (device_ == VK_NULL_HANDLE) {
            return;
        }
        for (CaptureCopy& copy : captureCopies_) {
            destroyCaptureBuffer(copy);
        }
        for (VkSemaphore semaphore : renderFinished_) {
            if (semaphore != VK_NULL_HANDLE) {
                vkDestroySemaphore(device_, semaphore, nullptr);
            }
        }
        renderFinished_.clear();

        for (VkImageView view : swapchainViews_) {
            if (view != VK_NULL_HANDLE) {
                vkDestroyImageView(device_, view, nullptr);
            }
        }
        swapchainViews_.clear();
        swapchainImages_.clear();

        if (swapchain_ != VK_NULL_HANDLE && frameGen_.wrapped()) {
            frameGen_.finishRecording(device_);
            frameGen_.destroySwapchain(device_, swapchain_);
            swapchain_ = VK_NULL_HANDLE;
        } else if (swapchain_ != VK_NULL_HANDLE) {
            vkDestroySwapchainKHR(device_, swapchain_, nullptr);
            swapchain_ = VK_NULL_HANDLE;
        }
    }

    // Windows reports a 0x0 surface (min and max image extent 0) for a minimized window.
    bool surfaceHasNoArea() const
    {
        VkSurfaceCapabilitiesKHR capabilities{};
        if (vkGetPhysicalDeviceSurfaceCapabilitiesKHR(physicalDevice_, surface_, &capabilities) != VK_SUCCESS) {
            return false; // createSwapchain reports the failure
        }
        const VkExtent2D current = capabilities.currentExtent;
        if (current.width == std::numeric_limits<std::uint32_t>::max()) {
            return capabilities.maxImageExtent.width == 0 || capabilities.maxImageExtent.height == 0;
        }
        return current.width == 0 || current.height == 0;
    }

    // What the window's monitor reports now (HDR on or off, peak, black). Read again on every swapchain
    // creation and when the window moves to another monitor.
    void refreshDisplayHdr()
    {
        if (!hdrInstance_) {
            return;
        }
        const DisplayHdrInfo info = queryDisplayHdr(window_);
        if (!info.known) {
            return;
        }
        if (info.name != display_.name || info.hdrActive != display_.hdrActive || info.maxNits != display_.maxNits
            || info.minNits != display_.minNits) {
            logInfo(concat("Display HDR: ", info.name, " hdr ", info.hdrActive, " min ", info.minNits, " peak ",
                           info.maxNits, " full frame ", info.maxFullFrameNits, " nits"));
        }
        if (hdrMode_ != 0 && !info.hdrActive) {
            logWarn("Windows HDR is off for this monitor: Windows maps the HDR output to SDR");
        }
        display_ = info;
    }

    // HDR output without the remaster frame would show Classic's gamma values as PQ: back to SDR.
    void refuseHdr()
    {
        if (hdrMode_ == 0) {
            return;
        }
        hdrRefused_ = true;
        formatChosen_ = false;
        logWarn("HDR output off: it needs the remaster frame");
        std::string error;
        if (!recreateSwapchain(error)) {
            logError(concat("SDR swapchain after the HDR fallback failed: ", error));
        }
    }

    // The levels the HDR output pass uses (settings over what the display reports), and the swapchain's
    // HDR metadata to match.
    void updateHdrLevels()
    {
        // Nothing above what the panel reports (IDXGIOutput6::GetDesc1 MaxLuminance): a set peak above it is
        // lowered to it, and paper white (UI, HUD, SDR white) never passes the peak. Unknown display: 1000 nits.
        // Non-finite values (a corrupt settings.ini) fall back to the defaults.
        const auto finite = [](float value, float fallback) { return std::isfinite(value) ? value : fallback; };
        const float reported = display_.maxNits > 0.0f && std::isfinite(display_.maxNits) ? display_.maxNits : 0.0f;
        VulkanFrame::HdrLevels levels;
        levels.peak = finite(remaster_.hdrPeak, 0.0f) > 0.0f ? remaster_.hdrPeak : (reported > 0.0f ? reported : 1000.0f);
        if (reported > 0.0f && levels.peak > reported) {
            if (!peakClampLogged_) {
                peakClampLogged_ = true;
                logWarn(concat("HDR peak ", levels.peak, " nits is above the display's reported peak ", reported,
                               " nits: using ", reported));
            }
            levels.peak = reported;
        }
        levels.peak = std::clamp(levels.peak, 80.0f, 10000.0f);
        levels.paperWhite = std::clamp(finite(remaster_.hdrPaperWhite, 200.0f), 80.0f, levels.peak);
        levels.black = std::clamp(std::min(finite(remaster_.hdrBlack, 0.0f), levels.paperWhite * 0.5f), 0.0f, 1.0f);
        levels.wideGamut = remaster_.hdrWideGamut;
        levels.calibrate = remaster_.hdrCalibrate;
        frame_.setHdrLevels(levels);
        applyHdrMetadata();
    }

    void applyHdrMetadata()
    {
        if (!hdrMetadata_ || hdrMode_ == 0 || vkSetHdrMetadataEXT == nullptr || swapchain_ == VK_NULL_HANDLE) {
            return;
        }
        const VulkanFrame::HdrLevels& levels = frame_.hdrLevels();
        VkHdrMetadataEXT metadata{};
        metadata.sType = VK_STRUCTURE_TYPE_HDR_METADATA_EXT;
        // The content's gamut: Rec.709 (mapped into the container), or Rec.2020 with the wide-gamut option.
        if (levels.wideGamut) {
            metadata.displayPrimaryRed = {0.708f, 0.292f};
            metadata.displayPrimaryGreen = {0.170f, 0.797f};
            metadata.displayPrimaryBlue = {0.131f, 0.046f};
        } else {
            metadata.displayPrimaryRed = {0.640f, 0.330f};
            metadata.displayPrimaryGreen = {0.300f, 0.600f};
            metadata.displayPrimaryBlue = {0.150f, 0.060f};
        }
        metadata.whitePoint = {0.3127f, 0.3290f};
        metadata.maxLuminance = levels.peak;
        metadata.minLuminance = levels.black;
        metadata.maxContentLightLevel = levels.peak;
        metadata.maxFrameAverageLightLevel = display_.maxFullFrameNits > 0.0f
            ? std::min(display_.maxFullFrameNits, levels.peak) : levels.paperWhite;
        if (frameGen_.wrapped()) {
            frameGen_.setHdrMetadata(device_, swapchain_, metadata);
        } else {
            vkSetHdrMetadataEXT(device_, 1, &swapchain_, &metadata);
        }
    }

    // The remaster frame (docs/remaster/frame.md): built only when the settings ask for it at start.
    void enableRemasterFrame()
    {
        std::string error;
        // Test hook: behave as a device without the remaster frame (the fallback must be Classic).
        if (const char* forced = SDL_getenv("KOTOR_REMASTER_FORCE_FALLBACK"); forced != nullptr && *forced == '1') {
            logWarn("Remaster frame unavailable, Classic kept: KOTOR_REMASTER_FORCE_FALLBACK");
            refuseHdr();
            return;
        }
        // Lane materials: the surface material overrides and the class debug view (docs/remaster/materials.md).
        sceneRenderer_.setSurfaceMaterials(remaster_.materials, remaster_.debugMaterials);
        // Lane pbr: generated material maps for the relit pass (docs/remaster/pbr.md).
        sceneRenderer_.setPbrDir(remaster_.pbrDir);
        // Lane nature: a scene light file may ask for wind and dense grass (docs/remaster/nature.md).
        sceneRenderer_.setNatureCapable(!remaster_.sceneLight.empty() || !remaster_.sceneLightDir.empty());
        if (!frame_.initialize(device_, physicalDevice_, format_, sceneRenderer_.depthFormat(), error, hdrMode_,
                               uiFormat_)
            || !sceneRenderer_.enableRemaster(VulkanFrame::kColourFormat, VulkanFrame::kMotionFormat,
                                              VulkanFrame::kReactiveFormat, error)
            || !remasterPost_.initialize(device_, physicalDevice_, commandPool_, graphicsQueue_,
                                         VulkanFrame::kColourFormat, error, true)) {
            logWarn(concat("Remaster frame unavailable, Classic kept: ", error));
            frame_.shutdown();
            refuseHdr();
            remasterPost_.shutdown();
            return;
        }
        remasterAvailable_ = true;
        enablePostFx();
        enableAtmosphere();
        enableRelight();
        configureRemaster();
    }

    // Lane atmos: a scene light file's look (exposure, grade, relit lights) and the volumetric haze on the HDR
    // target (render/VulkanAtmosphere.h). Built only when asked (--remaster-volumetrics, a scene light file or
    // folder); it records nothing for a scene that asks for none of it.
    void enableAtmosphere()
    {
        if (!remaster_.atmosphereAsked()) {
            return;
        }
        std::string error;
        if (!atmosphere_.initialize(device_, physicalDevice_, VulkanFrame::kColourFormat,
                                    sceneRenderer_.textureSetLayout(), remaster_.volumetrics, kMaxFramesInFlight,
                                    error)) {
            logWarn(concat("Remaster atmosphere unavailable, frame kept without it: ", error));
            atmosphere_.shutdown();
        }
    }

    // What the ray-traced GI bounces this frame (VulkanRemaster::GiLightBlock, rt_gi.comp). Relit: the relight frame
    // block's key light, sky and lights (filled by relight_.prepare), so the bounce is of the live light. Retail: the
    // scene file's gi_strength for lightmapped surfaces.
    VulkanRemaster::GiLightBlock giLightBlock(bool relit) const
    {
        VulkanRemaster::GiLightBlock out{};
        const kotor::SceneLight* file = scene_ != nullptr ? scene_->sceneLight.get() : nullptr;
        out.mode[1] = file != nullptr ? file->giStrength : kotor::kDefaultGiStrength;
        if (!relit || scene_ == nullptr || scene_->relight == nullptr) {
            return out;
        }
        const VulkanRelight::FrameBlock& block = relight_.frameBlock();
        std::memcpy(out.key, block.keyDirection, sizeof(out.key));
        std::memcpy(out.keyRadiance, block.keyRadiance, sizeof(out.keyRadiance));
        out.keyRadiance[3] = block.cascadeDepth[3]; // the key light's size (tan), as the cascades' PCSS takes it
        std::memcpy(out.sky, block.skyRadiance, sizeof(out.sky));
        std::memcpy(out.ground, block.groundRadiance, sizeof(out.ground));
        const std::size_t count = std::min<std::size_t>(static_cast<std::size_t>(std::max(block.eye[3], 0.0f)),
                                                        VulkanRemaster::kGiLights);
        out.mode[0] = 1.0f;
        out.mode[2] = static_cast<float>(count);
        out.mode[3] = kGiPanelRadiance;
        for (std::size_t i = 0; i < count; ++i) {
            std::memcpy(out.lightPosition[i], block.lightPosition[i], sizeof(out.lightPosition[i]));
            std::memcpy(out.lightColour[i], block.lightColour[i], sizeof(out.lightColour[i]));
            std::memcpy(out.lightSpot[i], block.lightSpot[i], sizeof(out.lightSpot[i]));
            out.lightColour[i][3] = block.lightColour[i][3] > 0.5f ? 2.0f + block.lightCone[i][0] : 0.0f;
        }
        return out;
    }
    // Linear radiance of a white texel on an emissive-class surface (light strips, screens) that a GI ray meets in a
    // relit frame, where nothing else makes it glow (docs/remaster/raytracing.md "GI").
    static constexpr float kGiPanelRadiance = 8.0f;

    // Lane relight: the world lit live (render/VulkanRelight.h) for a scene light file with a "relight" block. Built
    // when a scene light file or folder is given; it records nothing for a scene without the block.
    void enableRelight()
    {
        if (remaster_.sceneLight.empty() && remaster_.sceneLightDir.empty()) {
            return;
        }
        std::string error;
        if (!relight_.initialize(device_, physicalDevice_, sceneRenderer_.textureSetLayout(), kMaxFramesInFlight, error)
            || !sceneRenderer_.enableRelight(VulkanFrame::kColourFormat, VulkanFrame::kMotionFormat,
                                             VulkanFrame::kReactiveFormat, relight_.setLayout(), error)) {
            logWarn(concat("Remaster relight unavailable, frame kept without it: ", error));
            relight_.shutdown();
        }
    }

    // rm-post S16-04: AO, bloom and the SDR tone map on the remaster frame's HDR target. Each is opt-in;
    // a forced fallback (--remaster-post-fallback) or a device that cannot build them keeps the frame
    // without them, so the result is the remaster frame with the option off.
    void enablePostFx()
    {
        VulkanPostFx::Settings settings;
        settings.ao = remaster_.ao && !remaster_.postFalls("ao");
        settings.aoRadius = remaster_.aoRadius;
        settings.aoStrength = remaster_.aoStrength;
        settings.bloom = remaster_.bloom && !remaster_.postFalls("bloom");
        settings.bloomIntensity = remaster_.bloomIntensity;
        settings.bloomKnee = remaster_.bloomKnee;
        // The PBR Neutral tone map squeezes the frame into 0..1 for an SDR output. With HDR output the output
        // pass maps the scene to the display (paper white, roll-off to the peak), so the tone map stays off.
        settings.tonemap = remaster_.tonemap && !remaster_.postFalls("tonemap") && hdrMode_ == 0;
        // The scene target stays gamma-encoded with HDR output too: the world blends in the same space as
        // Classic, and the output pass decodes it (remaster_hdr.frag sceneNits). AO and bloom decode, work in
        // linear light and re-encode, so with both off or neutral the output pass sees the same values.
        settings.sceneGamma = 2.2f;
        std::string error;
        if ((settings.ao || settings.bloom || settings.tonemap)
            && !postFx_.initialize(device_, physicalDevice_, VulkanFrame::kColourFormat, settings, kMaxFramesInFlight,
                                   error)) {
            logWarn(concat("Remaster post unavailable, frame kept without it: ", error));
            postFx_.shutdown();
            settings = {};
        }
        const auto report = [](const char* name, bool requested, bool used) {
            if (requested) {
                logInfo(concat("Remaster ", name, ": requested on, using ", used ? "on" : "off"));
            }
        };
        report("AO", remaster_.ao, settings.ao);
        report("bloom", remaster_.bloom, settings.bloom);
        report("tonemap", remaster_.tonemap, settings.tonemap);
        if (remaster_.tonemap && hdrMode_ != 0) {
            logInfo("Remaster tonemap: off with HDR output (the HDR output pass maps the scene to the display)");
        }
    }

    void recordDepthLayout(VkCommandBuffer commandBuffer, VkImageLayout from, VkImageLayout to)
    {
        VkImageMemoryBarrier barrier{};
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.oldLayout = from;
        barrier.newLayout = to;
        barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.image = sceneRenderer_.depthImage();
        barrier.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
        const bool toRead = to == VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
        barrier.srcAccessMask = toRead ? VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT : VK_ACCESS_SHADER_READ_BIT;
        barrier.dstAccessMask = toRead ? VK_ACCESS_SHADER_READ_BIT
                                       : VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT
                                           | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
        const VkPipelineStageFlags tests = VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT
            | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT;
        vkCmdPipelineBarrier(commandBuffer, toRead ? tests : VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                             toRead ? VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT : tests, 0, 0, nullptr, 0, nullptr, 1,
                             &barrier);
    }

    // World texture sampling for the frame now running (idle device): the remaster's anisotropy (16x unless set)
    // and the upscaler's LOD bias, or Classic's (an explicit anisotropy only, no bias). Logged once per change.
    void applyWorldSampling(bool remasterOn, float lodBias)
    {
        if (!sceneReady_) {
            return;
        }
        RemasterSettings frameSettings = remaster_;
        frameSettings.enabled = remasterOn;
        sceneRenderer_.setWorldSampling(frameSettings.anisotropyLevel(), lodBias);
        if (!remasterOn) {
            return;
        }
        const VkExtent2D render = frame_.renderExtent();
        char bias[16];
        std::snprintf(bias, sizeof(bias), "%.2f", static_cast<double>(sceneRenderer_.worldLodBias()));
        const std::string line = concat("Remaster textures: anisotropy ", sceneRenderer_.anisotropy(), "x, LOD bias ",
                                        bias, " (render ", render.width, "x", render.height, " -> ", extent_.width,
                                        "x", extent_.height, ")");
        if (line != worldSamplingLog_) {
            worldSamplingLog_ = line;
            logInfo(line);
        }
    }

    // Sizes the remaster targets for the swapchain and the settings (idle device).
    void configureRemaster()
    {
        std::string error;
        sceneRenderer_.setDepthSampled(true);
        if (!frame_.configure(remaster_, extent_, error)) {
            logError(concat("Remaster frame targets failed, Classic kept: ", error));
            remasterActive_ = false;
            applyWorldSampling(false, 0.0f);
            sceneRenderer_.setDepthSampled(false);
            sceneRenderer_.resize(extent_, error);
            return;
        }
        sceneRenderer_.resize(frame_.renderExtent(), error);
        // The ray tracing screen targets and the path tracer's images follow the render extent (a window
        // resize, a new render scale): their passes only run while the two sizes match.
        if (rayTracingOn_) {
            rayTracing_.resize(frame_.renderExtent());
        }
        // The temporal upscaler: FSR 4 ML preferred, FSR 3.1 as a named fallback, else the bilinear compose.
        // Every fallback is visible: remasterUpscaler(), a one-time notice, the status and the log.
        frame_.setUpscaler(nullptr);
        fsr_.destroy();
        std::string upscaler = "off";
        bool temporal = false;
        if (remaster_.upscaler != RemasterUpscaler::Bilinear) {
            std::string fsrError;
            if (fsr_.create(device_, physicalDevice_, frame_.renderExtent(), extent_, hdrMode_ != 0, fsrError)) {
                frame_.setUpscaler(&fsr_);
                upscaler = fsr_.label();
                temporal = true;
            } else {
                upscaler = concat("off (FSR unavailable: ", fsrError, ")");
                logWarn(concat("Remaster upscaler: ", upscaler));
            }
        }
        const bool fallback = remaster_.upscaler != RemasterUpscaler::Bilinear && upscaler != "FSR 4 (ML)";
        if (fallback && upscaler != upscalerLabel_) {
            pendingNotice_ = concat("Upscaler: ", upscaler);
        }
        upscalerLabel_ = upscaler;
        // World textures sharpen to what the temporal upscaler resolves (AMD's mip bias); the plain bilinear
        // resample has no sub-pixel detail to recover, so it keeps bias 0 like native.
        applyWorldSampling(true, temporal ? remasterMipLodBias(frame_.renderExtent().width, extent_.width) : 0.0f);
        configureFrameGeneration();
        std::string postError;
        if (dof_.ready() && !dof_.resize(frame_.renderExtent(), postError)) {
            logWarn(concat("Capture depth of field targets failed: ", postError));
            dof_.shutdown();
            dofFailed_ = true;
            postError.clear();
        }
        if (heatHaze_.ready() && !heatHaze_.resize(frame_.renderExtent(), postError)) {
            logWarn(concat("Remaster heat haze targets failed, frame kept without it: ", postError));
            heatHaze_.shutdown();
            heatHazeFailed_ = true;
            postError.clear();
        }
        if (!postFx_.resize(frame_.renderExtent(), postError)) {
            logWarn(concat("Remaster post targets failed, frame kept without them: ", postError));
            postFx_.shutdown();
            postError.clear();
        }
        remasterPost_.resize(frame_.renderExtent(), postError);
        if (!postError.empty()) {
            logWarn(concat("Remaster video effect target failed: ", postError));
        }
        std::string atmosphereError;
        if (!atmosphere_.resize(frame_.renderExtent(), atmosphereError)) {
            logWarn(concat("Remaster atmosphere targets failed, frame kept without them: ", atmosphereError));
            atmosphere_.shutdown();
        }
        atmosphere_.resetHistory();
        remasterActive_ = sceneRenderer_.depthSampleView() != VK_NULL_HANDLE;
        updateHdrLevels();
        sceneChanged_ = true;
        logInfo(concat("Remaster frame on: ", describeRemaster(remaster_)));
    }

    // FSR frame generation on the wrapped swapchain, for the current sizes and output. Every fallback is
    // visible like the upscaler's: the status, the log and a one-time notice.
    // Before anything frame generation reads (depth, motion vectors, the HUD-less image) is destroyed or
    // remade: its presents finished and its context gone, so its threads touch none of it again. The swapchain
    // stays wrapped and presents frames as they are until configureFrameGeneration() runs again.
    void quiesceFrameGen()
    {
        if (!frameGen_.wrapped()) {
            return;
        }
        frameGen_.waitForPresents();
        frameGen_.destroyContext();
        frame_.setFrameGen(nullptr);
    }

    void restartFsrWithout(const std::string& refusal)
    {
        const std::string reason = fsrRefusalReason(refusal);
        const bool machineLearning = fsr_.machineLearning() || frameGen_.machineLearning();
        if (machineLearning) {
            const std::string text = concat("FSR 4 shaders need what this device does not enable: ", reason);
            fsr_.refuseMachineLearning(text);
            frameGen_.refuseMachineLearning(text);
        } else {
            const std::string text = concat("FSR shaders need what this device does not enable: ", reason);
            fsr_.refuseAll(text);
            frameGen_.refuseAll(text);
        }
        logWarn(concat("GPU safety: restarting FSR ", machineLearning ? "without FSR 4 (3.1 fallback)" : "off",
                       ": ", reason));
        if (!remasterActive_) {
            return;
        }
        quiesceFrameGen();
        gpuIdle(device_, "vkDeviceWaitIdle (FSR shader refused)");
        configureRemaster();
    }

    void configureFrameGeneration()
    {
        frame_.setFrameGen(nullptr);
        if (!remaster_.frameGeneration) {
            frameGenLabel_.clear();
            return;
        }
        std::string label;
        if (!frameGen_.wrapped()) {
            label = concat("off (", fgUnavailable_.empty() ? std::string("frame generation swapchain unavailable")
                                                          : fgUnavailable_, ")");
        } else {
            VulkanFrameGen::Output output;
            output.format = format_;
            output.display = extent_;
            output.maxRender = frame_.renderExtent();
            output.hdrMode = hdrMode_;
            output.minNits = hdrMode_ != 0 ? frame_.hdrLevels().black : 0.0f;
            output.maxNits = hdrMode_ != 0 ? frame_.hdrLevels().peak : 80.0f;
            std::string fgError;
            if (frameGen_.createContext(device_, physicalDevice_, output, fgError)
                && frame_.enableHudless(fgError)) {
                frame_.setFrameGen(&frameGen_);
                label = frameGen_.label();
            } else {
                frameGen_.destroyContext();
                label = concat("off (", fgError, ")");
            }
        }
        const bool fallback = label != "FSR 4 frame generation";
        if (fallback) {
            logWarn(concat("Remaster frame generation: ", label));
        } else {
            logInfo(concat("Remaster frame generation: ", label));
        }
        if (fallback && label != frameGenLabel_) {
            pendingNotice_ = pendingNotice_.empty() ? concat("Frame generation: ", label)
                                                    : concat(pendingNotice_, "; frame generation: ", label);
        }
        frameGenLabel_ = label;
    }

    // --remaster-fg-record <dir>: from frame 60 on, the next presented frames go to the folder.
    void startFrameGenRecording()
    {
        if (fgRecordStarted_ || remaster_.fgRecord.empty() || frameIndex_ < 60) {
            return;
        }
        fgRecordStarted_ = true;
        std::string recordError;
        if (!frameGen_.startRecording(physicalDevice_, device_, remaster_.fgRecord, remaster_.fgRecordFrames,
                                      recordError)) {
            logWarn(concat("FSR frame generation recording failed: ", recordError));
        }
    }

    // Lane water (render/VulkanWater.h): built the first time a scene asks for it (a scene light file with a "water"
    // block); this frame's block written before the G-buffer. False when the frame draws no water.
    bool prepareWater(VkCommandBuffer commandBuffer, const SceneMotion& motion, VkExtent2D render, bool rayTracing)
    {
        const kotor::WaterLayout* layout = sceneRenderer_.waterLayout();
        if (layout == nullptr || scene_ == nullptr || sceneRenderer_.depthSampleView() == VK_NULL_HANDLE) {
            return false;
        }
        if (!water_.ready() && !waterFailed_) {
            VulkanWater::Formats formats;
            formats.colour = VulkanFrame::kColourFormat;
            formats.motion = VulkanFrame::kMotionFormat;
            formats.reactive = VulkanFrame::kReactiveFormat;
            formats.sceneDepth = sceneRenderer_.depthFormat();
            if (rayTracingOn_ && rayTracing_.modes().tracedScene()) {
                formats.gbuffer = VulkanRemaster::kGBufferFormats;
                formats.mirror = rayTracing_.modes().rtReflections;
            }
            std::string waterError;
            if (!water_.initialize(device_, physicalDevice_, formats, kMaxFramesInFlight, waterError)) {
                logWarn(concat("Remaster water unavailable, retail water hidden without it: ", waterError));
                water_.shutdown();
                waterFailed_ = true;
            }
            waterRevision_ = UINT32_MAX;
        }
        if (!water_.ready()) {
            return false;
        }
        std::string waterError;
        if (!water_.resize(render, waterError)) {
            logWarn(concat("Remaster water target failed: ", waterError));
            return false;
        }
        if (waterRevision_ != sceneRenderer_.waterRevision()) {
            waterRevision_ = sceneRenderer_.waterRevision();
            water_.setLayout(scene_, layout, layout->materialTexture, sceneRenderer_.waterMaterialF0());
        }
        VulkanWater::Inputs inputs;
        if (atmosphere_.ready()) {
            inputs.skyView = atmosphere_.skyTableView();
            inputs.skySampler = atmosphere_.skyTableSampler();
            inputs.skyScale = atmosphere_.skyTableScale();
        }
        if (rayTracing && rayTracing_.modes().rtReflections) {
            inputs.reflectionView = rayTracing_.reflectionView();
        }
        inputs.depthSampleView = sceneRenderer_.depthSampleView();
        water_.beginFrame(commandBuffer, currentFrame_, *scene_, camera_, motion, render, inputs);
        return water_.active();
    }

    bool recordRemasterFrame(VkCommandBuffer commandBuffer, std::uint32_t imageIndex, std::string& error)
    {
        VkCommandBufferBeginInfo beginInfo{};
        beginInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
        if (vkBeginCommandBuffer(commandBuffer, &beginInfo) != VK_SUCCESS) {
            error = "vkBeginCommandBuffer failed";
            return false;
        }
        if (gpuTimes_ != VK_NULL_HANDLE) { // --gpu-times: the whole frame's GPU time
            vkCmdResetQueryPool(commandBuffer, gpuTimes_, currentFrame_ * 2u, 2u);
            vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, gpuTimes_, currentFrame_ * 2u);
        }
        // GPU watchdog (render/VulkanGuards.h): this frame's pass times, tagged with the canary's workload.
        const float workload = canaryScale();
        watchdog_.beginFrame(commandBuffer, currentFrame_);
        watchdog_.setScale(currentFrame_, workload);
        gpuProfiler().beginFrame(commandBuffer, currentFrame_, frame_.renderExtent().width, frame_.renderExtent().height);
        VkImageMemoryBarrier toColor{};
        toColor.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        toColor.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        toColor.newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        toColor.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toColor.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toColor.image = swapchainImages_[imageIndex];
        toColor.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        toColor.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        // From the acquire semaphore's wait stage, so the layout transition happens after the image is free.
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                             VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0, nullptr, 0, nullptr, 1, &toColor);
        sceneRenderer_.prepareDepth(commandBuffer);
        sceneRenderer_.updateProceduralTextures(commandBuffer, currentFrame_, kMaxFramesInFlight);
        // Animated meshes' vertices into this slot of their ring (ray tracing; VulkanScene.h).
        sceneRenderer_.uploadDynamicVertices(currentFrame_, kMaxFramesInFlight);
        frame_.prepareTargets(commandBuffer);
        const bool rayTracing = rayTracingOn_ && sceneReady_ && scene_ != nullptr;
        if (rayTracing) {
            rayTracing_.setWorkloadScale(workload);
            // A pinned level as asked; auto under --rt-full-workload (final stills on a shared GPU, whose timings say
            // nothing about the player's frame) takes "high"; else the measured level (updateRayQuality).
            rayTracing_.setRayQuality(remaster_.rayTracing.quality >= 0 ? remaster_.rayTracing.quality
                                      : fullWorkloadForced() ? kFullWorkloadQuality : rayQuality_);
            rayTracing_.setGiPooling(remaster_.rayTracing.giPool >= 0 ? remaster_.rayTracing.giPool == 1 : giPooled_);
            rayTracing_.beginFrame(commandBuffer, currentFrame_);
        }
        gpuProfiler().mark(commandBuffer, "setup");

        const std::uint64_t nowNs = SDL_GetTicksNS();
        const double frameMs = lastFrameNs_ != 0 ? static_cast<double>(nowNs - lastFrameNs_) / 1e6 : 16.7;
        lastFrameNs_ = nowNs;
        const SceneMotion& motion = frame_.beginFrame(camera_, sceneChanged_, frameMs);
        sceneChanged_ = false;

        const VkExtent2D render = frame_.renderExtent();
        const float pulse = 0.5f + 0.5f * std::sin(static_cast<float>(frameIndex_) * 0.02f);
        VkClearValue sky{};
        sky.color = {{0.06f, 0.07f + 0.05f * pulse, 0.10f + 0.08f * pulse, 1.0f}};
        if (sceneRenderer_.hasScene()) {
            const kotor::Vec3 clear = sceneRenderer_.clearColour();
            sky.color = {{clear.x, clear.y, clear.z, 1.0f}};
        }
        std::array<VkRenderingAttachmentInfo, 3> targets{};
        const VkImageView views[3] = {frame_.colourView(), frame_.motionView(), frame_.reactiveView()};
        for (std::size_t i = 0; i < 3; ++i) {
            targets[i].sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
            targets[i].imageView = views[i];
            targets[i].imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
            targets[i].loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
            targets[i].storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        }
        // The procedural sky replaces the sky rooms (VulkanAtmosphere::replacesSky): they are left out, and the HDR
        // target starts at 0 so its alpha is the cover of what is drawn over the sky.
        const bool skyReplaced = sceneReady_ && scene_ != nullptr && sceneRenderer_.depthSampleView() != VK_NULL_HANDLE
            && atmosphere_.replacesSky(scene_);
        sceneRenderer_.setHiddenRooms(skyReplaced ? &atmosphere_.skyRoomsOf(*scene_) : nullptr);
        if (skyReplaced) {
            sky.color = {{0.0f, 0.0f, 0.0f, 0.0f}};
        }
        targets[0].clearValue = sky;
        VkRenderingAttachmentInfo depthAttachment{};
        depthAttachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        depthAttachment.imageView = sceneRenderer_.depthView();
        depthAttachment.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        depthAttachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        depthAttachment.clearValue.depthStencil = {1.0f, 0};
        VkRenderingInfo renderingInfo{};
        renderingInfo.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        renderingInfo.renderArea.extent = render;
        renderingInfo.layerCount = 1;
        renderingInfo.colorAttachmentCount = 3;
        renderingInfo.pColorAttachments = targets.data();
        renderingInfo.pDepthAttachment = &depthAttachment;
        renderingInfo.pStencilAttachment = &depthAttachment;
        VkViewport viewport{0.0f, 0.0f, static_cast<float>(render.width), static_cast<float>(render.height), 0.0f, 1.0f};
        VkRect2D scissor{{0, 0}, render};
        const auto begin = [&](bool sceneTargets, bool withDepth) {
            renderingInfo.colorAttachmentCount = sceneTargets ? 3u : 1u;
            renderingInfo.pDepthAttachment = withDepth ? &depthAttachment : nullptr;
            renderingInfo.pStencilAttachment = renderingInfo.pDepthAttachment;
            vkCmdBeginRendering(commandBuffer, &renderingInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
            vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
        };
        const auto resume = [&](bool sceneTargets, bool withDepth) {
            VkMemoryBarrier barrier{};
            barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
            barrier.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
            barrier.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
            vkCmdPipelineBarrier(commandBuffer,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT,
                                 0, 1, &barrier, 0, nullptr, 0, nullptr);
            for (VkRenderingAttachmentInfo& target : targets) {
                target.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            }
            depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            begin(sceneTargets, withDepth);
        };
        const bool drawScene = sceneReady_ && scene_ != nullptr;
        if (drawScene) {
            sceneRenderer_.setRemasterPass(&motion, currentFrame_);
        }
        // The emitters' glow this frame (lamps that switch with the time of day), for the relight block and the rays.
        if (drawScene) {
            sceneRenderer_.updateLampGlow();
        }
        // Lane relight: the key light's shadow cascades and the frame block, outside rendering; before the rays, whose
        // GI bounces the same live light.
        const VkDescriptorSet relightSet = drawScene && relight_.ready()
            ? relight_.prepare(commandBuffer, currentFrame_, *scene_, camera_, render, sceneRenderer_)
            : VK_NULL_HANDLE;
        sceneRenderer_.setRelightPass(relightSet);
        gpuProfiler().mark(commandBuffer, "relight-cascades");
        const bool waterOn = drawScene && prepareWater(commandBuffer, motion, render, rayTracing);
        if (waterOn) {
            sceneRenderer_.setWaterHooks(
                [&](VkCommandBuffer commands, bool traced) {
                    vkCmdEndRendering(commands);
                    VulkanWater::SceneTargets sceneTargets;
                    sceneTargets.colour = frame_.colourImage();
                    sceneTargets.colourView = frame_.colourView();
                    sceneTargets.motionView = frame_.motionView();
                    sceneTargets.reactiveView = frame_.reactiveView();
                    sceneTargets.depth = sceneRenderer_.depthImage();
                    sceneTargets.depthView = sceneRenderer_.depthView();
                    sceneTargets.depthSampleView = sceneRenderer_.depthSampleView();
                    sceneTargets.extent = render;
                    water_.drawScene(commands, sceneTargets, traced);
                    resume(true, true);
                },
                [&](VkCommandBuffer commands, bool mirror) { water_.drawLayer(commands, mirror); });
        }
        if (rayTracing) {
            rayTracing_.setGiLight(giLightBlock(relightSet != VK_NULL_HANDLE));
            // Acceleration structures, shadow map, G-buffer and the AO/GI rays, before the scene pass.
            watchdog_.begin(commandBuffer, GpuWatchdog::kPrepare, true);
            // Lane worlds: the rays leave the sky rooms out when the procedural sky is on (they miss to it).
            rayTracing_.setHiddenRooms(scene_ != nullptr && atmosphere_.skyForRays(scene_) ? &atmosphere_.skyRoomsOf(*scene_) : nullptr);
            sceneRenderer_.prepareRayTracing(commandBuffer, camera_, render);
            watchdog_.end(commandBuffer, GpuWatchdog::kPrepare);
            // The relit surfaces take the traced GI in place of the sky hemisphere (scene_relight.frag).
            const VkImageView gi = rayTracing_.giResultView();
            if (relightSet != VK_NULL_HANDLE && gi != VK_NULL_HANDLE) {
                // Lane worlds: the file's relight gi_fill scales the bounce (the shadow fill under RT GI).
                const kotor::SceneLight* lightFile = scene_ != nullptr ? scene_->sceneLight.get() : nullptr;
                const float giFill = lightFile != nullptr && lightFile->relight ? lightFile->relight->giFill : 1.0f;
                relight_.attachGi(currentFrame_, gi, rayTracing_.gbufferDepthView(), giFill);
            }
        }
        if (rayTracing && rayTracing_.modes().midScene()) {
            // Path tracing / caustics (lane rm-pt) between the solid and the blended surfaces: outside
            // rendering, reading the depth and motion targets, then the pass resumes.
            sceneRenderer_.setMidSceneHook([&](VkCommandBuffer commands) {
                vkCmdEndRendering(commands);
                RemasterSceneTargets sceneTargets;
                sceneTargets.colour = frame_.colourImage();
                sceneTargets.motion = frame_.motionImage();
                sceneTargets.motionView = frame_.motionView();
                sceneTargets.depth = sceneRenderer_.depthImage();
                sceneTargets.depthView = sceneRenderer_.depthSampleView();
                sceneTargets.extent = render;
                gpuProfiler().mark(commands, "raster-solid");
                watchdog_.begin(commands, GpuWatchdog::kMidScene, true);
                rayTracing_.traceMidScene(commands, sceneTargets);
                watchdog_.end(commands, GpuWatchdog::kMidScene);
                gpuProfiler().mark(commands, "pathtrace");
                resume(true, true);
            });
        }
        // The scene depth read-only inside the scene pass (`before`) and writable again (after): the soft particles and
        // the saber volumes read it there.
        const auto depthReadOnly = [&](VkCommandBuffer commands, bool before) {
            vkCmdEndRendering(commands);
            VkImageMemoryBarrier barrier{};
            barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
            barrier.oldLayout = before ? VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL
                                       : VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
            barrier.newLayout = before ? VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL
                                       : VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
            barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
            barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
            barrier.image = sceneRenderer_.depthImage();
            barrier.subresourceRange = {VK_IMAGE_ASPECT_DEPTH_BIT | VK_IMAGE_ASPECT_STENCIL_BIT, 0, 1, 0, 1};
            const VkPipelineStageFlags tests = VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT
                | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT;
            barrier.srcAccessMask = before ? VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                                           : VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_SHADER_READ_BIT;
            barrier.dstAccessMask = before
                ? VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_SHADER_READ_BIT
                : VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
            vkCmdPipelineBarrier(commands, before ? tests : tests | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                                 before ? tests | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT : tests, 0, 0, nullptr, 0,
                                 nullptr, 1, &barrier);
            depthAttachment.imageLayout = before ? VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL
                                                 : VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
            resume(true, true);
        };
        // Lane saber: the blade volumes stop their eye rays at the scene depth.
        if (drawScene && sceneRenderer_.depthSampleView() != VK_NULL_HANDLE) {
            sceneRenderer_.setDepthReadHook(depthReadOnly);
        }
        // Lane vfx (render/VulkanParticleVfx.h): retail's sprites drawn soft, lit and billowing, with the depth
        // read-only around them. Built the first time a scene's light file asks for "particles".
        if (drawScene && VulkanParticleVfx::wanted(scene_) && !particleVfxFailed_
            && sceneRenderer_.depthSampleView() != VK_NULL_HANDLE) {
            if (!particleVfx_.ready()) {
                std::string vfxError;
                if (!particleVfx_.initialize(device_, physicalDevice_, kMaxFramesInFlight, vfxError)
                    || !sceneRenderer_.enableParticleVfx(VulkanFrame::kColourFormat, VulkanFrame::kMotionFormat,
                                                         VulkanFrame::kReactiveFormat, particleVfx_.setLayout(),
                                                         vfxError)) {
                    logWarn(concat("Remaster particles unavailable, retail's look kept: ", vfxError));
                    particleVfx_.shutdown();
                    particleVfxFailed_ = true;
                }
            }
            const VkDescriptorSet particleSet = particleVfx_.ready()
                ? particleVfx_.prepare(currentFrame_, *scene_, camera_, motion, render, sceneRenderer_.depthSampleView(),
                                       relightSet != VK_NULL_HANDLE ? &relight_ : nullptr)
                : VK_NULL_HANDLE;
            sceneRenderer_.setParticleVfxPass(particleSet, kotor::particleVfxForDraw(*scene_), depthReadOnly);
        }
        watchdog_.begin(commandBuffer, GpuWatchdog::kScene, false);
        if (rayTracing) {
            // The traced shadow and reflection passes (after the G-buffer, before the scene pass reads them).
            rayTracing_.traceSceneRays(commandBuffer);
        }
        gpuProfiler().mark(commandBuffer, "rt-pending");
        begin(true, true);
        if (drawScene) {
            sceneRenderer_.draw(commandBuffer, camera_, render);
        }
        gpuProfiler().mark(commandBuffer, "raster");
        sceneRenderer_.setMidSceneHook({});
        sceneRenderer_.setParticleVfxPass(VK_NULL_HANDLE, nullptr, {});
        sceneRenderer_.setDepthReadHook({});
        sceneRenderer_.setWaterHooks({}, {});
        if (rayTracing) {
            rayTracing_.endScene(commandBuffer);
        }
        watchdog_.end(commandBuffer, GpuWatchdog::kScene);
        // The Classic order of FrameBufferModifications (blur, distortion, video effect), on the HDR target.
        const VkImage colourImage = frame_.colourImage();
        if (drawScene && remasterPost_.blurReady()) {
            vkCmdEndRendering(commandBuffer);
            if (remasterPost_.blurPrimed()) {
                remasterPost_.recordCopy(commandBuffer, colourImage);
                resume(false, false);
                remasterPost_.recordBlur(commandBuffer);
                vkCmdEndRendering(commandBuffer);
            }
            remasterPost_.recordAccumulate(commandBuffer, colourImage);
            resume(true, true);
        } else {
            remasterPost_.blurSkipped();
        }
        if (drawScene && remasterPost_.copyView() != VK_NULL_HANDLE && remasterPost_.effect().distorting()
            && sceneRenderer_.distortionVisible()) {
            vkCmdEndRendering(commandBuffer);
            remasterPost_.recordCopy(commandBuffer, colourImage);
            resume(true, true);
            sceneRenderer_.drawDistortion(commandBuffer, camera_, render, remasterPost_.copyView());
        }
        if (drawScene && remasterPost_.needed()) {
            vkCmdEndRendering(commandBuffer);
            remasterPost_.recordCopy(commandBuffer, colourImage);
            resume(false, false);
            remasterPost_.recordDraw(commandBuffer);
        }
        vkCmdEndRendering(commandBuffer);
        sceneRenderer_.setRemasterPass(nullptr, 0);
        sceneRenderer_.setHiddenRooms(nullptr);
        gpuProfiler().mark(commandBuffer, "classic-fx");
        if (rayTracing) {
            rayTracing_.endFrame(commandBuffer);
        }
        // Capture depth of field (app/Cinema.h `dof`): built the first time a script asks for it.
        const bool depthReadable = sceneRenderer_.depthSampleView() != VK_NULL_HANDLE;
        const bool dofWanted = drawScene && dofSettings_.on && depthReadable;
        if (dofWanted && !dof_.ready() && !dofFailed_) {
            std::string dofError;
            if (!dof_.initialize(device_, physicalDevice_, VulkanFrame::kColourFormat, kMaxFramesInFlight, dofError)
                || !dof_.resize(frame_.renderExtent(), dofError)) {
                logWarn(concat("Capture depth of field unavailable: ", dofError));
                dof_.shutdown();
                dofFailed_ = true;
            }
        }
        const bool dofRun = dofWanted && dof_.ready();
        const bool atmosphere = drawScene && depthReadable && atmosphere_.wanted(scene_);
        const bool post = drawScene && depthReadable && (postFx_.active() || dofRun);
        // Lane vfx (render/VulkanHeatHaze.h): built the first time a scene's light file asks for "heat_haze".
        const bool heatWanted = drawScene && depthReadable && !heatHazeFailed_ && VulkanHeatHaze::wanted(scene_);
        if (heatWanted && !heatHaze_.ready()) {
            std::string heatError;
            if (!heatHaze_.initialize(device_, physicalDevice_, VulkanFrame::kColourFormat,
                                      VulkanFrame::kReactiveFormat, kMaxFramesInFlight, heatError)
                || !heatHaze_.resize(frame_.renderExtent(), heatError)) {
                logWarn(concat("Remaster heat haze unavailable: ", heatError));
                heatHaze_.shutdown();
                heatHazeFailed_ = true;
            }
        }
        const bool heat = heatWanted && heatHaze_.ready();
        if (atmosphere || post || heat) {
            recordDepthLayout(commandBuffer, VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                              VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL);
        }
        VulkanPostFx::Camera postCamera;
        postCamera.fovYDegrees = camera_.fovYDegrees;
        postCamera.aspect = render.height > 0 ? static_cast<float>(render.width) / static_cast<float>(render.height) : 1.0f;
        postCamera.nearClip = camera_.nearClip;
        postCamera.farClip = camera_.farClip;
        const bool aoFirst = atmosphere && post && postFx_.active();
        if (atmosphere) {
            // Lane atmos: exposure, haze and grade in linear light, before AO, bloom, the tone map and the upscaler.
            VulkanAtmosphere::Frame atmosphereFrame;
            atmosphereFrame.scene = scene_;
            atmosphereFrame.camera = camera_;
            atmosphereFrame.motion = &motion;
            atmosphereFrame.extent = render;
            atmosphereFrame.colour = colourImage;
            atmosphereFrame.colourView = frame_.colourView();
            atmosphereFrame.depthView = sceneRenderer_.depthSampleView();
            atmosphereFrame.depthLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
            // The path tracer lights the scene light file's lights itself (they are area lights to it).
            atmosphereFrame.relightAllowed = !(rayTracing && rayTracing_.modes().midScene());
            if (aoFirst) {
                // Lane worlds: AO darkens the surface only, before the haze (which then softens it with depth, as
                // everything else at that distance); after it, AO darkened the haze in front of a shadowed spot too.
                postFx_.recordAo(commandBuffer, currentFrame_, colourImage, frame_.colourView(),
                                 sceneRenderer_.depthSampleView(), VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL,
                                 postCamera, frame_.reactiveImage(), frame_.reactiveView());
            }
            if (waterOn) {
                atmosphereFrame.hazeDepthExtra = [&](VkCommandBuffer commands) { water_.drawHazeDepth(commands); };
            }
            atmosphere_.record(commandBuffer, currentFrame_, atmosphereFrame, sceneRenderer_);
            gpuProfiler().mark(commandBuffer, "atmos-composite");
        }
        if (heat) {
            // Lane vfx: the heat haze after the haze and the grade, before AO, bloom, the tone map and the upscaler.
            VulkanHeatHaze::Frame heatFrame;
            heatFrame.scene = scene_;
            heatFrame.camera = camera_;
            heatFrame.motion = &motion;
            heatFrame.extent = render;
            heatFrame.colour = colourImage;
            heatFrame.colourView = frame_.colourView();
            heatFrame.reactiveView = frame_.reactiveView();
            heatFrame.depthView = sceneRenderer_.depthSampleView();
            heatFrame.depthLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL;
            heatHaze_.record(commandBuffer, currentFrame_, heatFrame);
        }
        if (post) {
            // rm-post: AO (unless it ran before the atmosphere), bloom, tone map on the HDR target, reading the scene
            // depth read-only.
            const VulkanPostFx::Camera& camera = postCamera;
            watchdog_.begin(commandBuffer, GpuWatchdog::kPost, true);
            VulkanDof::Camera dofCamera;
            dofCamera.fovYDegrees = camera_.fovYDegrees;
            dofCamera.nearClip = camera_.nearClip;
            dofCamera.farClip = camera_.farClip;
            const std::function<void()> dofPass = [&]() {
                dof_.record(commandBuffer, currentFrame_, colourImage, frame_.colourView(), sceneRenderer_.depthSampleView(),
                            VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL, dofCamera, dofSettings_);
            };
            if (postFx_.active()) {
                // The depth of field runs between AO and bloom (render/VulkanDof.h).
                postFx_.record(commandBuffer, currentFrame_, colourImage, frame_.colourView(),
                               sceneRenderer_.depthSampleView(), VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL, camera,
                               dofRun ? dofPass : std::function<void()>{}, frame_.reactiveImage(),
                               frame_.reactiveView(), aoFirst);
            } else {
                dofPass();
            }
            watchdog_.end(commandBuffer, GpuWatchdog::kPost);
            gpuProfiler().mark(commandBuffer, "post");
        }
        if (atmosphere || post || heat) {
            recordDepthLayout(commandBuffer, VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL,
                              VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        }

        // 0: no generation inputs this frame (menus; and the canary's first frames of a scene, so frame
        // generation starts only once the scene's frames proved fast enough).
        frame_.setFrameGenId(drawScene && canaryPhase_ >= kCanaryPhases - 1 ? fgFrameId_ + 1 : 0);
        watchdog_.begin(commandBuffer, GpuWatchdog::kResolve, true);
        gpuProfiler().mark(commandBuffer, "misc");
        frame_.resolve(commandBuffer, sceneRenderer_, swapchainImages_[imageIndex], swapchainViews_[imageIndex], camera_);
        watchdog_.end(commandBuffer, GpuWatchdog::kResolve);
        gpuProfiler().mark(commandBuffer, "resolve-fsr");
        const bool generationInputs = frame_.frameGenPrepared();
        if (generationInputs && frame_.hdrMode() == 0) {
            frame_.captureHudless(commandBuffer, swapchainImages_[imageIndex]); // before the UI
        }

        // The UI pass at the output resolution, over the composed frame, with its own depth for the previews.
        // HDR output: the UI draws into the SDR layer, which composeHdr then puts at paper white.
        const bool hdr = frame_.hdrMode() != 0;
        frame_.prepareOutputDepth(commandBuffer);
        if (hdr) {
            frame_.prepareUiLayer(commandBuffer);
        }
        VkRenderingAttachmentInfo output{};
        output.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        output.imageView = hdr ? frame_.uiLayerView() : swapchainViews_[imageIndex];
        output.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        output.loadOp = hdr ? VK_ATTACHMENT_LOAD_OP_CLEAR : VK_ATTACHMENT_LOAD_OP_LOAD;
        output.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        VkRenderingAttachmentInfo outputDepth{};
        outputDepth.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        outputDepth.imageView = frame_.outputDepthView();
        outputDepth.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        outputDepth.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        outputDepth.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
        outputDepth.clearValue.depthStencil = {1.0f, 0};
        VkRenderingInfo uiInfo{};
        uiInfo.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        uiInfo.renderArea.extent = extent_;
        uiInfo.layerCount = 1;
        uiInfo.colorAttachmentCount = 1;
        uiInfo.pColorAttachments = &output;
        uiInfo.pDepthAttachment = &outputDepth;
        uiInfo.pStencilAttachment = &outputDepth;
        vkCmdBeginRendering(commandBuffer, &uiInfo);
        VkViewport full{0.0f, 0.0f, static_cast<float>(extent_.width), static_cast<float>(extent_.height), 0.0f, 1.0f};
        VkRect2D fullScissor{{0, 0}, extent_};
        vkCmdSetViewport(commandBuffer, 0, 1, &full);
        vkCmdSetScissor(commandBuffer, 0, 1, &fullScissor);
        if (previewReady_ && previewScene_ != nullptr && !previewViews_.empty()) {
            const std::size_t viewCount = std::min<std::size_t>(previewViews_.size(), kMaxPreviewViews);
            for (std::size_t i = 0; i < viewCount; ++i) {
                previewRenderer_.drawView(commandBuffer, previewViews_[i], extent_);
            }
        }
        vkCmdEndRendering(commandBuffer);
        // ImGui (the remaster panels, the notice, developer panels) in a colour-only pass: its pipeline has no
        // depth format.
        if (ImDrawData* drawData = ImGui::GetDrawData(); drawData != nullptr && drawData->CmdListsCount > 0) {
            output.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            uiInfo.pDepthAttachment = nullptr;
            uiInfo.pStencilAttachment = nullptr;
            vkCmdBeginRendering(commandBuffer, &uiInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &full);
            vkCmdSetScissor(commandBuffer, 0, 1, &fullScissor);
            ImGui_ImplVulkan_RenderDrawData(drawData, commandBuffer);
            vkCmdEndRendering(commandBuffer);
        }
        if (hdr) {
            watchdog_.begin(commandBuffer, GpuWatchdog::kHdr, true);
            frame_.composeHdr(commandBuffer, swapchainViews_[imageIndex]);
            watchdog_.end(commandBuffer, GpuWatchdog::kHdr);
            if (generationInputs) {
                frame_.captureHudless(commandBuffer, swapchainImages_[imageIndex]);
            }
        }
        if (generationInputs) {
            ++fgFrameId_;
            fgPrepared_ = true;
        }
        if (sceneRenderer_.recordShadowProbe(commandBuffer)) {
            shadowProbeInFlight_ = true;
        }
        recordPresentTransition(commandBuffer, toColor);
        gpuProfiler().mark(commandBuffer, "ui");
        gpuProfiler().endFrame();
        if (gpuTimes_ != VK_NULL_HANDLE) {
            vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, gpuTimes_, currentFrame_ * 2u + 1u);
            gpuTimeWritten_[currentFrame_] = true;
        }
        watchdog_.endFrame(commandBuffer);
        if (vkEndCommandBuffer(commandBuffer) != VK_SUCCESS) {
            error = "vkEndCommandBuffer failed";
            return false;
        }
        return true;
    }

    // Readback copies made before the present (recordPresentTransition), one per frame slot.
    struct CaptureCopy {
        VkBuffer buffer = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
        VkDeviceSize size = 0;
        bool valid = false; // the slot's last frame was copied
    };

    // The layout the frame's swapchain image is handed to vkQueuePresentKHR in. The FSR frame generation
    // swapchain's images are its replacement back buffers, not presentable: it reads them as
    // SHADER_READ_ONLY_OPTIMAL (FrameInterpolationSwapchainVK.cpp ReplacementBufferTransferState; Cauldron's
    // Framework::EndFrame leaves the back buffer in a shader-resource state when the swapchain is a frame
    // interpolation one). PRESENT_SRC there tripped validation at the SDK's vkQueueSubmit, every frame.
    VkImageLayout presentedLayout() const
    {
        return frameGen_.wrapped() ? VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL : VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
    }

    // The frame's swapchain image (COLOR_ATTACHMENT_OPTIMAL) to presentedLayout(). With the capture armed, the image
    // is first copied to this frame slot's readback buffer: screenshots and captures read that copy, never a
    // presented image (which the swapchain, or the frame generation swapchain's threads, own again).
    void recordPresentTransition(VkCommandBuffer commandBuffer, const VkImageMemoryBarrier& toColor)
    {
        VkImageMemoryBarrier toPresent = toColor;
        toPresent.oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        toPresent.newLayout = presentedLayout();
        toPresent.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        // The SDK's reads (interpolation, composition) are ordered by its semaphores on its own submits; the
        // access mask only makes the writes visible to shader reads.
        toPresent.dstAccessMask = frameGen_.wrapped() ? VK_ACCESS_SHADER_READ_BIT : 0;
        VkPipelineStageFlags srcStage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
        CaptureCopy& copy = captureCopies_[currentFrame_];
        copy.valid = false;
        if (captureArmed_ && ensureCaptureBuffer(copy)) {
            VkImageMemoryBarrier toTransfer = toPresent;
            toTransfer.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
            toTransfer.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
            vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                                 VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr, 0, nullptr, 1, &toTransfer);
            VkBufferImageCopy region{};
            region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            region.imageExtent = {extent_.width, extent_.height, 1};
            vkCmdCopyImageToBuffer(commandBuffer, toColor.image, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, copy.buffer, 1,
                                   &region);
            VkBufferMemoryBarrier toHost{};
            toHost.sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER;
            toHost.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
            toHost.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
            toHost.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
            toHost.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
            toHost.buffer = copy.buffer;
            toHost.size = VK_WHOLE_SIZE;
            vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 0,
                                 nullptr, 1, &toHost, 0, nullptr);
            toPresent.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
            toPresent.srcAccessMask = 0; // a read before the transition: an execution dependency is enough
            srcStage = VK_PIPELINE_STAGE_TRANSFER_BIT;
            copy.valid = true;
        }
        const VkPipelineStageFlags dstStage =
            frameGen_.wrapped() ? VK_PIPELINE_STAGE_ALL_COMMANDS_BIT : VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT;
        vkCmdPipelineBarrier(commandBuffer, srcStage, dstStage, 0, 0, nullptr, 0, nullptr, 1, &toPresent);
    }

    // This frame slot's readback buffer for the current swapchain size and format (made once per size).
    bool ensureCaptureBuffer(CaptureCopy& copy)
    {
        const VkDeviceSize bytes =
            static_cast<VkDeviceSize>(extent_.width) * extent_.height * (hdrMode_ == 2 ? 8u : 4u);
        if (copy.buffer != VK_NULL_HANDLE && copy.size == bytes) {
            return true;
        }
        destroyCaptureBuffer(copy);
        VkBufferCreateInfo bufferInfo{};
        bufferInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bufferInfo.size = bytes;
        bufferInfo.usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT;
        bufferInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        if (vkCreateBuffer(device_, &bufferInfo, nullptr, &copy.buffer) != VK_SUCCESS) {
            copy.buffer = VK_NULL_HANDLE;
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device_, copy.buffer, &requirements);
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        // Lane perf: the CPU reads this buffer back whole (a recorded frame every frame), so a cached system-memory
        // type: the first HOST_VISIBLE | HOST_COHERENT type can be uncached, or the device's BAR (resizable BAR),
        // where a 1080p frame's memcpy took ~23 ms of a recorded frame (tat_m18aa, RX 9070 XT).
        allocate.memoryTypeIndex = UINT32_MAX;
        {
            VkPhysicalDeviceMemoryProperties memory{};
            vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
            const VkMemoryPropertyFlags cached = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT | VK_MEMORY_PROPERTY_HOST_CACHED_BIT;
            for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
                const VkMemoryPropertyFlags flags = memory.memoryTypes[i].propertyFlags;
                if ((requirements.memoryTypeBits & (1u << i)) != 0 && (flags & cached) == cached
                    && (flags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) == 0) {
                    allocate.memoryTypeIndex = i;
                    break;
                }
            }
        }
        if (allocate.memoryTypeIndex == UINT32_MAX) {
            allocate.memoryTypeIndex = findMemoryType(
                requirements.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        }
        if (allocate.memoryTypeIndex == UINT32_MAX
            || vkAllocateMemory(device_, &allocate, nullptr, &copy.memory) != VK_SUCCESS) {
            vkDestroyBuffer(device_, copy.buffer, nullptr);
            copy = CaptureCopy{};
            return false;
        }
        vkBindBufferMemory(device_, copy.buffer, copy.memory, 0);
        copy.size = bytes;
        return true;
    }

    void destroyCaptureBuffer(CaptureCopy& copy)
    {
        if (copy.buffer != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_, copy.buffer, nullptr);
        }
        if (copy.memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_, copy.memory, nullptr);
        }
        copy = CaptureCopy{};
    }

    bool recordCommandBuffer(VkCommandBuffer commandBuffer, std::uint32_t imageIndex,
                             std::string& error)
    {
        if (remasterActive_ && sceneReady_) {
            return recordRemasterFrame(commandBuffer, imageIndex, error);
        }
        VkCommandBufferBeginInfo beginInfo{};
        beginInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
        if (vkBeginCommandBuffer(commandBuffer, &beginInfo) != VK_SUCCESS) {
            error = "vkBeginCommandBuffer failed";
            return false;
        }
        if (gpuTimes_ != VK_NULL_HANDLE) { // --gpu-times: the whole frame's GPU time
            vkCmdResetQueryPool(commandBuffer, gpuTimes_, currentFrame_ * 2u, 2u);
            vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, gpuTimes_, currentFrame_ * 2u);
        }

        VkImageMemoryBarrier toColor{};
        toColor.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        toColor.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        toColor.newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        toColor.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toColor.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        toColor.image = swapchainImages_[imageIndex];
        toColor.subresourceRange.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
        toColor.subresourceRange.baseMipLevel = 0;
        toColor.subresourceRange.levelCount = 1;
        toColor.subresourceRange.baseArrayLayer = 0;
        toColor.subresourceRange.layerCount = 1;
        toColor.srcAccessMask = 0;
        toColor.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        // From the acquire semaphore's wait stage, so the layout transition happens after the image is free.
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                             VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0, nullptr, 0,
                             nullptr, 1, &toColor);
        if (sceneReady_) {
            sceneRenderer_.prepareDepth(commandBuffer);
            sceneRenderer_.updateProceduralTextures(commandBuffer, currentFrame_, kMaxFramesInFlight);
            // Animated meshes' vertices into this slot of their ring (ray tracing; VulkanScene.h).
            sceneRenderer_.uploadDynamicVertices(currentFrame_, kMaxFramesInFlight);
        }

        const float pulse = 0.5f + 0.5f * std::sin(static_cast<float>(frameIndex_) * 0.02f);
        VkClearValue clearValue{};
        clearValue.color = {{0.06f, 0.07f + 0.05f * pulse, 0.10f + 0.08f * pulse, 1.0f}};
        if (sceneRenderer_.hasScene()) {
            const kotor::Vec3 sky = sceneRenderer_.clearColour();
            clearValue.color = {{sky.x, sky.y, sky.z, 1.0f}};
        }

        VkRenderingAttachmentInfo colorAttachment{};
        colorAttachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        colorAttachment.imageView = swapchainViews_[imageIndex];
        colorAttachment.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        colorAttachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        colorAttachment.clearValue = clearValue;

        VkRenderingAttachmentInfo depthAttachment{};
        depthAttachment.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
        depthAttachment.imageView = sceneRenderer_.depthView();
        depthAttachment.imageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
        depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_CLEAR;
        depthAttachment.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
        depthAttachment.clearValue.depthStencil = {1.0f, 0};

        VkRenderingInfo renderingInfo{};
        renderingInfo.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
        renderingInfo.renderArea.offset = {0, 0};
        renderingInfo.renderArea.extent = extent_;
        renderingInfo.layerCount = 1;
        renderingInfo.colorAttachmentCount = 1;
        renderingInfo.pColorAttachments = &colorAttachment;
        renderingInfo.pDepthAttachment = (sceneReady_ && depthAttachment.imageView != VK_NULL_HANDLE) ? &depthAttachment : nullptr;
        renderingInfo.pStencilAttachment = renderingInfo.pDepthAttachment; // the shadows' stencil

        VkViewport viewport{};
        viewport.width = static_cast<float>(extent_.width);
        viewport.height = static_cast<float>(extent_.height);
        viewport.minDepth = 0.0f;
        viewport.maxDepth = 1.0f;
        VkRect2D scissor{};
        scissor.extent = extent_;

        if (sceneReady_ && scene_ != nullptr && renderingInfo.pDepthAttachment != nullptr
            && sceneRenderer_.msaaReady()) {
            // Remaster MSAA (S16-03): the world pass draws multisampled and resolves into the swapchain
            // image and the single-sample depth/stencil (sample zero); everything after it reopens the
            // single-sample pass below exactly as Classic does.
            VkRenderingAttachmentInfo msColour = colorAttachment;
            msColour.imageView = sceneRenderer_.msaaColorView();
            msColour.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
            msColour.resolveMode = VK_RESOLVE_MODE_AVERAGE_BIT;
            msColour.resolveImageView = swapchainViews_[imageIndex];
            msColour.resolveImageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
            VkRenderingAttachmentInfo msDepth = depthAttachment;
            msDepth.imageView = sceneRenderer_.msaaDepthView();
            msDepth.storeOp = VK_ATTACHMENT_STORE_OP_DONT_CARE;
            msDepth.resolveMode = VK_RESOLVE_MODE_SAMPLE_ZERO_BIT;
            msDepth.resolveImageView = sceneRenderer_.depthView();
            msDepth.resolveImageLayout = VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL;
            VkRenderingInfo msInfo = renderingInfo;
            msInfo.pColorAttachments = &msColour;
            msInfo.pDepthAttachment = &msDepth;
            msInfo.pStencilAttachment = &msDepth;
            vkCmdBeginRendering(commandBuffer, &msInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
            vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
            sceneRenderer_.draw(commandBuffer, camera_, extent_);
            vkCmdEndRendering(commandBuffer);
            VkMemoryBarrier resolved{};
            resolved.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
            resolved.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
            resolved.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_TRANSFER_READ_BIT | VK_ACCESS_SHADER_READ_BIT;
            vkCmdPipelineBarrier(commandBuffer,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT
                                     | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT
                                     | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                                 0, 1, &resolved, 0, nullptr, 0, nullptr);
            colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            vkCmdBeginRendering(commandBuffer, &renderingInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
            vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
        } else {
            vkCmdBeginRendering(commandBuffer, &renderingInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
            vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
            if (sceneReady_ && scene_ != nullptr) {
                sceneRenderer_.draw(commandBuffer, camera_, extent_);
            }
        }

        bool postPassActive = false;

        // FrameBufferModifications 00437520 / 00435bd0 order: speed blur (0x10), then distortion (0x20),
        // then the video effect. Each step ends the pass, copies, and reopens it on the same image.
        const bool depthOn = sceneReady_ && depthAttachment.imageView != VK_NULL_HANDLE;
        const auto resumePass = [&](bool withDepth) {
            VkMemoryBarrier barrier{};
            barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
            barrier.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
            barrier.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
            vkCmdPipelineBarrier(commandBuffer,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                                 VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT,
                                 0, 1, &barrier, 0, nullptr, 0, nullptr);
            colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            renderingInfo.pDepthAttachment = withDepth && depthOn ? &depthAttachment : nullptr;
            renderingInfo.pStencilAttachment = renderingInfo.pDepthAttachment; // the shadows' stencil
            vkCmdBeginRendering(commandBuffer, &renderingInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
            vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
        };
        if (sceneReady_ && scene_ != nullptr && postRenderer_.blurReady()) {
            // ProgFX 1601 speed blur.
            vkCmdEndRendering(commandBuffer);
            if (postRenderer_.blurPrimed()) {
                postRenderer_.recordCopy(commandBuffer, swapchainImages_[imageIndex]);
                resumePass(false);
                postRenderer_.recordBlur(commandBuffer);
                vkCmdEndRendering(commandBuffer);
            }
            postRenderer_.recordAccumulate(commandBuffer, swapchainImages_[imageIndex]);
            resumePass(true);
        } else {
            postRenderer_.blurSkipped();
        }
        if (sceneReady_ && scene_ != nullptr && depthOn && postRenderer_.copyView() != VK_NULL_HANDLE
            && postRenderer_.effect().distorting() && sceneRenderer_.distortionVisible()) {
            // ProgFX 1800 distortion (RenderForceDistortion 004331d0 / 00432d70).
            vkCmdEndRendering(commandBuffer);
            postRenderer_.recordCopy(commandBuffer, swapchainImages_[imageIndex]);
            resumePass(true);
            sceneRenderer_.drawDistortion(commandBuffer, camera_, extent_, postRenderer_.copyView());
        }
        renderingInfo.pDepthAttachment = depthOn ? &depthAttachment : nullptr;
        renderingInfo.pStencilAttachment = renderingInfo.pDepthAttachment; // the shadows' stencil

        // Video effect (ACT_508/510): finish the scene, copy it, then redraw it
        // through the effect before the UI so the HUD is never tinted. Without
        // an active effect the frame stays a single pass.
        if (sceneReady_ && scene_ != nullptr && postRenderer_.needed()) {
            vkCmdEndRendering(commandBuffer);
            postRenderer_.recordCopy(commandBuffer, swapchainImages_[imageIndex]);
            colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
            renderingInfo.pDepthAttachment = nullptr;
            renderingInfo.pStencilAttachment = renderingInfo.pDepthAttachment; // the shadows' stencil
            vkCmdBeginRendering(commandBuffer, &renderingInfo);
            vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
            vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
            postRenderer_.recordDraw(commandBuffer);
            postPassActive = true;
        }

        // 3D GUI previews (after the world pass and its video effect, before the UI).
        if (sceneReady_ && previewReady_ && previewScene_ != nullptr && !previewViews_.empty()
            && depthAttachment.imageView != VK_NULL_HANDLE) {
            if (postPassActive) {
                // The effect pass has no depth attachment; reopen the pass with
                // colour and depth so previews can depth-test.
                vkCmdEndRendering(commandBuffer);
                VkMemoryBarrier reopen{};
                reopen.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
                reopen.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
                reopen.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT
                    | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT
                    | VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT;
                vkCmdPipelineBarrier(commandBuffer,
                                     VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT
                                         | VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT,
                                     VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT
                                         | VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT,
                                     0, 1, &reopen, 0, nullptr, 0, nullptr);
                colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
                depthAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
                renderingInfo.pDepthAttachment = &depthAttachment;
                renderingInfo.pStencilAttachment = renderingInfo.pDepthAttachment; // the shadows' stencil
                vkCmdBeginRendering(commandBuffer, &renderingInfo);
                vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
                vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
            }
            const std::size_t viewCount = std::min<std::size_t>(previewViews_.size(), kMaxPreviewViews);
            for (std::size_t i = 0; i < viewCount; ++i) {
                previewRenderer_.drawView(commandBuffer, previewViews_[i], extent_);
            }
        }

        if (ImDrawData* drawData = ImGui::GetDrawData(); drawData != nullptr && drawData->CmdListsCount > 0) {
            if (renderingInfo.pDepthAttachment != nullptr) {
                // ImGui's pipelines have no depth format: a colour-only pass, like the remaster frame's.
                vkCmdEndRendering(commandBuffer);
                VkMemoryBarrier colour{};
                colour.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
                colour.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
                colour.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_READ_BIT | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
                vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                                     VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 1, &colour, 0, nullptr, 0,
                                     nullptr);
                colorAttachment.loadOp = VK_ATTACHMENT_LOAD_OP_LOAD;
                renderingInfo.pDepthAttachment = nullptr;
                renderingInfo.pStencilAttachment = nullptr;
                vkCmdBeginRendering(commandBuffer, &renderingInfo);
                vkCmdSetViewport(commandBuffer, 0, 1, &viewport);
                vkCmdSetScissor(commandBuffer, 0, 1, &scissor);
            }
            ImGui_ImplVulkan_RenderDrawData(drawData, commandBuffer);
        }

        vkCmdEndRendering(commandBuffer);
        if (sceneReady_ && sceneRenderer_.recordShadowProbe(commandBuffer)) {
            shadowProbeInFlight_ = true;
        }

        recordPresentTransition(commandBuffer, toColor);

        if (gpuTimes_ != VK_NULL_HANDLE) {
            vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, gpuTimes_, currentFrame_ * 2u + 1u);
            gpuTimeWritten_[currentFrame_] = true;
        }
        if (vkEndCommandBuffer(commandBuffer) != VK_SUCCESS) {
            error = "vkEndCommandBuffer failed";
            return false;
        }
        return true;
    }

    // --gpu-times: this slot's last frame has completed (its fence was waited on).
    void readGpuTime(std::uint32_t slot)
    {
        if (gpuTimes_ == VK_NULL_HANDLE || !gpuTimeWritten_[slot]) {
            return;
        }
        std::uint64_t stamps[2]{};
        if (vkGetQueryPoolResults(device_, gpuTimes_, slot * 2u, 2u, sizeof(stamps), stamps, sizeof(std::uint64_t),
                                  VK_QUERY_RESULT_64_BIT) == VK_SUCCESS
            && frameIndex_ > 60u) { // past the scene's first uploads
            gpuFrameMs_.push_back(static_cast<double>(stamps[1] - stamps[0]) * timestampPeriod_ * 1e-6);
        }
        gpuTimeWritten_[slot] = false;
    }

    void logGpuTimes()
    {
        if (gpuFrameMs_.empty()) {
            return;
        }
        std::vector<double> sorted = gpuFrameMs_;
        std::sort(sorted.begin(), sorted.end());
        double total = 0.0;
        for (double ms : sorted) {
            total += ms;
        }
        logInfo(concat("GPU frame: avg ", total / static_cast<double>(sorted.size()), " ms, median ",
                       sorted[sorted.size() / 2u], " ms, p95 ", sorted[sorted.size() * 95u / 100u], " ms over ",
                       sorted.size(), " frames"));
        gpuFrameMs_.clear();
    }

    std::uint32_t findMemoryType(std::uint32_t typeBits, VkMemoryPropertyFlags properties) const
    {
        VkPhysicalDeviceMemoryProperties memory{};
        vkGetPhysicalDeviceMemoryProperties(physicalDevice_, &memory);
        for (std::uint32_t i = 0; i < memory.memoryTypeCount; ++i) {
            if ((typeBits & (1u << i)) != 0
                && (memory.memoryTypes[i].propertyFlags & properties) == properties) {
                return i;
            }
        }
        return 0;
    }

    SDL_Window* window_ = nullptr;
    Options options_;
    BackendInfo info_;

    VkInstance instance_ = VK_NULL_HANDLE;
    VkDebugUtilsMessengerEXT debugMessenger_ = VK_NULL_HANDLE;
    VkSurfaceKHR surface_ = VK_NULL_HANDLE;
    VkPhysicalDevice physicalDevice_ = VK_NULL_HANDLE;
    VkDevice device_ = VK_NULL_HANDLE;

    std::uint32_t instanceApiVersion_ = VK_API_VERSION_1_0;
    std::uint32_t deviceApiVersion_ = VK_API_VERSION_1_0;
    std::uint32_t graphicsFamily_ = 0;
    std::uint32_t presentFamily_ = 0;
    VkQueue graphicsQueue_ = VK_NULL_HANDLE;
    VkQueue presentQueue_ = VK_NULL_HANDLE;

    VkSwapchainKHR swapchain_ = VK_NULL_HANDLE;
    VkFormat format_ = VK_FORMAT_UNDEFINED;
    VkExtent2D extent_{};
    VkPresentModeKHR presentMode_ = VK_PRESENT_MODE_FIFO_KHR;
    bool formatChosen_ = false;
    std::vector<VkImage> swapchainImages_;
    std::vector<VkImageView> swapchainViews_;
    std::vector<VkSemaphore> renderFinished_;

    VkCommandPool commandPool_ = VK_NULL_HANDLE;
    std::array<VkCommandBuffer, kMaxFramesInFlight> commandBuffers_{};
    std::array<VkSemaphore, kMaxFramesInFlight> imageAvailable_{};
    std::array<VkFence, kMaxFramesInFlight> inFlightFences_{};
    std::array<CaptureCopy, kMaxFramesInFlight> captureCopies_{};
    // --record (setFrameRecording): present-ordered frames waiting for their slot's fence.
    struct RecordEntry {
        int slot = -1;      // the frame slot whose readback holds it; -1 skipped
        bool ready = false;
        CapturedFrame frame;
    };
    bool recording_ = false;
    bool recordHold_ = false; // holdFrameRecording: frames render but are not queued (--record-substeps)
    VulkanDof dof_;             // capture depth of field (app/Cinema.h), built on first use
    VulkanHeatHaze heatHaze_;   // lane vfx: heat haze before the upscaler, built when a scene file asks
    bool heatHazeFailed_ = false;
    VulkanParticleVfx particleVfx_; // lane vfx: the particle pipelines' set 5, built when a scene file asks
    bool particleVfxFailed_ = false;
    DepthOfField dofSettings_;
    bool dofFailed_ = false;
    std::deque<RecordEntry> recordQueue_;
    std::uint64_t submitCount_ = 0;
    bool captureArmed_ = false;                     // --hidden / --screenshot, or after the first read
    std::uint32_t lastSubmittedSlot_ = UINT32_MAX; // the frame slot of the last submitted frame

    std::uint32_t currentFrame_ = 0;
    std::uint64_t frameIndex_ = 0;
    bool shadowProbeInFlight_ = false;
    bool anisotropyEnabled_ = false; // remaster: samplerAnisotropy enabled on the device
    VkQueryPool gpuTimes_ = VK_NULL_HANDLE; // --gpu-times
    std::array<bool, kMaxFramesInFlight> gpuTimeWritten_{};
    std::vector<double> gpuFrameMs_;
    float timestampPeriod_ = 0.0f;
    bool pendingRecreate_ = false;
    bool initialized_ = false;
    bool platformInitialized_ = false;
    bool imguiInitialized_ = false;
    bool sceneReady_ = false;
    const kotor::Scene* scene_ = nullptr;
    SceneCamera camera_;
    VulkanScene sceneRenderer_;
    VulkanScene previewRenderer_;
    bool previewReady_ = false;
    const kotor::Scene* previewScene_ = nullptr;
    std::vector<PreviewView> previewViews_;
    std::unordered_map<std::uint64_t, VulkanScene::UiImage> uiImages_;
    VulkanPost postRenderer_;
    std::uint32_t lastImageIndex_ = 0;
    // Remaster frame (docs/remaster/frame.md); untouched while Classic runs.
    RemasterSettings remaster_;
    VulkanFrame frame_;
    VulkanFsr fsr_;
    std::string upscalerLabel_;  // what remasterUpscaler() shows
    std::string worldSamplingLog_; // the last "Remaster textures:" line (logged once per change)
    std::string pendingNotice_;  // takeRemasterNotice()
    // FSR frame generation (--remaster-framegen): the swapchain is wrapped when the device has the queues.
    VulkanFrameGen frameGen_;
    VulkanFrameGen::Queues fgQueues_{};
    bool fgQueuesReady_ = false;
    std::string fgUnavailable_;   // why frame generation is off although it was asked for
    std::string frameGenLabel_;   // what the status shows
    std::uint64_t fgFrameId_ = 0; // rises by one per frame that ran the generation inputs
    bool fgPrepared_ = false;     // this frame recorded prepare() and the HUD-less image
    bool fgRecordStarted_ = false;
    VulkanPost remasterPost_; // the Classic post passes on the HDR scene target
    VulkanPostFx postFx_;     // rm-post AO / bloom / tonemap on the HDR scene target (S16-04)
    VulkanAtmosphere atmosphere_; // lane atmos: scene light look and volumetric haze on the HDR target
    VulkanRelight relight_;       // lane relight: the world lit live (sun, sky, lights) instead of its lightmaps
    VulkanWater water_;           // lane water: our own water surface for a scene light file's "water" block
    bool waterFailed_ = false;
    std::uint32_t waterRevision_ = UINT32_MAX;
    bool remasterDevice_ = false; // the device was created with the remaster features
    bool memoryBudget_ = false;   // VK_EXT_memory_budget enabled (VRAM budget queries)
    // HDR display output (docs/remaster/frame.md).
    bool hdrInstance_ = false;  // VK_EXT_swapchain_colorspace enabled
    bool validationUnwrapped_ = false; // validation layer without unique handles (FSR frame generation)
    bool hdrMetadata_ = false;  // VK_EXT_hdr_metadata enabled
    bool hdrRefused_ = false;   // the remaster frame is unavailable: HDR output would have no tone mapping
    int hdrMode_ = 0;           // 0 SDR, 1 HDR10, 2 scRGB (this swapchain)
    VkFormat uiFormat_ = VK_FORMAT_UNDEFINED;
    VkColorSpaceKHR colorSpace_ = VK_COLOR_SPACE_SRGB_NONLINEAR_KHR;
    DisplayHdrInfo display_;
    SDL_DisplayID hdrDisplayId_ = 0; // the monitor display_ describes (HDR output)
    bool peakClampLogged_ = false;
    bool remasterAvailable_ = false;
    bool remasterActive_ = false;
    bool sceneChanged_ = true;
    std::uint64_t lastFrameNs_ = 0;
    // Remaster ray tracing / shadow maps (docs/remaster/raytracing.md), inside the remaster frame only.
    VulkanRemaster rayTracing_;
    RemasterCaps rayTracingCaps_;
    bool deviceRayQuery_ = false;
    bool rayTracingOn_ = false;

    // After enableRemasterFrame: the settings are read once, at start (like the device features).
    void initializeRayTracing()
    {
        const RayTracingSettings& rt = options_.remaster.rayTracing;
        if (!rt.anyAsked() && !rt.stats) {
            return;
        }
        if (!remasterAvailable_) {
            logWarn("remaster: ray tracing / shadow maps need the remaster frame, which is unavailable; Classic look");
            return;
        }
        std::vector<std::string> notes;
        const RemasterModes modes = resolveRemasterModes(rt, rayTracingCaps_, deviceRayQuery_, notes);
        for (const std::string& note : notes) {
            logWarn(note);
        }
        if (!modes.active() && !rt.stats) {
            return;
        }
        std::string error;
        const std::array<VkFormat, 3> formats{VulkanFrame::kColourFormat, VulkanFrame::kMotionFormat,
                                              VulkanFrame::kReactiveFormat};
        if (!rayTracing_.initialize(device_, physicalDevice_, graphicsQueue_, commandPool_, formats,
                                    sceneRenderer_.depthFormat(), modes, rt, kMaxFramesInFlight,
                                    sceneRenderer_.gbufferPipelineLayout(),
                                    VulkanScene::shaderSpv(sceneRenderer_.sceneVertexFile()), error)) {
            logError(concat("remaster: ray tracing initialization failed, remaster frame without it: ", error));
            rayTracing_.shutdown();
            return;
        }
        sceneRenderer_.setRayTracing(&rayTracing_);
        if (modes.sceneVariant() && !sceneRenderer_.enableRayTracing(VulkanFrame::kColourFormat,
                                                                     VulkanFrame::kMotionFormat,
                                                                     VulkanFrame::kReactiveFormat, error)) {
            logError(concat("remaster: ray tracing scene pipelines failed, remaster frame without them: ", error));
            sceneRenderer_.setRayTracing(nullptr);
            rayTracing_.shutdown();
            return;
        }
        rayTracingOn_ = true;
        rayTracing_.resize(frame_.renderExtent());
    }

    // ---- GPU safety (render/GpuSafety.h, render/VulkanGuards.h) -------------------------------------------
    GpuWatchdog watchdog_;
    bool cpuDevice_ = false;          // a software rasteriser (lavapipe): no OS GPU watchdog, far slower
    std::uint32_t watchdogTrip_ = 0;  // features a completed frame's pass times condemned (applied before recording)
    std::string watchdogReason_;
    std::uint32_t watchdogUnblamedLogs_ = 0;
    // Warm-up: the first frames after a module load or a settings change build every BLAS and may compile
    // shader variants at first use (software devices do); they trip only beyond kWatchdogWarmupFactor x the limit.
    static constexpr std::uint32_t kWatchdogWarmupFrames = 8;
    static constexpr double kWatchdogWarmupFactor = 4.0;
    std::uint32_t watchdogWarmup_ = kWatchdogWarmupFrames;
    std::string sceneModule_;
    // The canary: a scene's heavy features (ray tracing, path tracing, caustics, frame generation) start at a
    // fraction of their workload and ramp up only while the measured passes stay well within the limit.
    static constexpr int kCanaryPhases = 3;
    static constexpr std::array<float, kCanaryPhases> kCanaryScales{1.0f / 16.0f, 1.0f / 4.0f, 1.0f};
    static constexpr std::uint32_t kCanaryReadings = 4; // completed frames measured at a level before ramping
    int canaryPhase_ = kCanaryPhases - 1;
    std::uint32_t canaryReadings_ = 0;
    double canaryMaxMs_ = 0.0;
    bool canaryHoldLogged_ = false;
    // Lane perf: the ray quality level of --rt-quality auto (rays per pixel for GI, rough reflections and AO), its
    // ceiling (lowered when a step had to come back down) and the frames measured at the current level.
    static constexpr std::uint32_t kQualityReadings = 30;
    static constexpr int kFullWorkloadQuality = 2; // --rt-quality auto with --rt-full-workload: high
    int rayQuality_ = 0;
    int rayQualityCeiling_ = 3;
    std::uint32_t qualityReadings_ = 0;
    double qualityFrameMs_ = 0.0;
    double qualityRayMs_ = 0.0;
    // --rt-gi-pool auto (updateGiPooling).
    static constexpr double kGiPoolOn = 0.42;  // pool from this share of the GPU frame for the GI pass
    static constexpr double kGiPoolOff = 0.38; // stop below it (predicted unpooled)
    bool giPooled_ = false;
    std::uint32_t giPoolReadings_ = 0;
    double giPoolFrameMs_ = 0.0;
    double giPoolGiMs_ = 0.0;

    void appendNotice(const std::string& text)
    {
        pendingNotice_ = pendingNotice_.empty() ? text : concat(pendingNotice_, "\n", text);
    }

    // Known-bad (vendor, driver, feature) combinations are refused before the device is created for them.
    void applyGpuBlocklist()
    {
        VkPhysicalDeviceDriverProperties driver{};
        driver.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRIVER_PROPERTIES;
        VkPhysicalDeviceProperties2 properties{};
        properties.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
        properties.pNext = &driver;
        vkGetPhysicalDeviceProperties2(physicalDevice_, &properties);
        cpuDevice_ = properties.properties.deviceType == VK_PHYSICAL_DEVICE_TYPE_CPU;
        GpuDeviceIdentity identity;
        identity.vendorId = properties.properties.vendorID;
        identity.deviceId = properties.properties.deviceID;
        identity.driverId = static_cast<std::uint32_t>(driver.driverID);
        identity.driverVersion = properties.properties.driverVersion;
        identity.deviceName = properties.properties.deviceName;
        identity.driverInfo = concat(driver.driverName, " ", driver.driverInfo);
        logInfo(concat("GPU safety: device vendor 0x", std::hex, identity.vendorId, " device 0x", identity.deviceId,
                       std::dec, " driver id ", identity.driverId, " '", identity.driverInfo, "' version ",
                       identity.driverVersion, cpuDevice_ ? " (software device)" : ""));
        std::vector<std::string> lines;
        const std::uint32_t blocked = gpuBlockedFeatures(identity, lines);
        for (const std::string& line : lines) {
            logWarn(line);
        }
        const std::uint32_t refused = blocked & gpuFeaturesOf(options_.remaster);
        if (refused != 0) {
            disableGpuFeatures(options_.remaster, refused);
            appendNotice(concat("Off on this graphics driver (a known driver problem): ", gpuFeatureList(refused)));
            logWarn(concat("GPU blocklist: refused for this run: ", gpuFeatureList(refused)));
        }
    }

    // The features running now (what the frame actually does, after every fallback).
    std::uint32_t activeGpuFeatures() const
    {
        std::uint32_t features = gpuFeaturesOf(options_.remaster) & kGpuHiresTextures;
        if (!remasterActive_) {
            return features;
        }
        features |= kGpuRemasterFrame;
        if (rayTracingOn_) {
            const RemasterModes& m = rayTracing_.modes();
            features |= (m.rtShadows ? kGpuRtShadows : 0u) | (m.rtAo ? kGpuRtAo : 0u) | (m.rtGi ? kGpuRtGi : 0u)
                | (m.rtReflections ? kGpuRtReflections : 0u) | (m.rtEmissive ? kGpuRtEmissive : 0u)
                | (m.pathTracing ? kGpuPathTracing : 0u) | (m.caustics ? kGpuCaustics : 0u)
                | (m.shadowMaps ? kGpuShadowMaps : 0u);
        }
        if (postFx_.active()) {
            features |= (remaster_.ao ? kGpuPostAo : 0u) | (remaster_.bloom || remaster_.tonemap ? kGpuBloom : 0u);
        }
        if (upscalerLabel_.rfind("FSR", 0) == 0) {
            features |= kGpuFsr;
        }
        if (hdrMode_ != 0) {
            features |= kGpuHdr;
        }
        if (!frameGenLabel_.empty() && frameGenLabel_.rfind("off", 0) != 0) {
            features |= kGpuFrameGen;
        }
        return features;
    }

    float canaryScale() const { return kCanaryScales[static_cast<std::size_t>(canaryPhase_)]; }

    bool fullWorkloadForced() const
    {
        if (remaster_.rayTracing.fullWorkload) {
            return true;
        }
        const char* value = SDL_getenv("KOTOR_RT_FULL_WORKLOAD");
        return value != nullptr && value[0] != '\0' && std::string_view(value) != "0";
    }

    void startCanary(const std::string& reason)
    {
        // A new scene (or settings) starts the ray quality over at base.
        rayQuality_ = 0;
        rayQualityCeiling_ = 3;
        qualityReadings_ = 0;
        qualityFrameMs_ = 0.0;
        qualityRayMs_ = 0.0;
        giPooled_ = false;
        giPoolReadings_ = 0;
        giPoolFrameMs_ = 0.0;
        giPoolGiMs_ = 0.0;
        canaryReadings_ = 0;
        canaryMaxMs_ = 0.0;
        canaryHoldLogged_ = false;
        watchdogWarmup_ = kWatchdogWarmupFrames;
        const std::uint32_t heavy = activeGpuFeatures() & kGpuHeavyFeatures;
        if (heavy == 0) {
            canaryPhase_ = kCanaryPhases - 1;
            return;
        }
        if (!watchdog_.ready()) {
            canaryPhase_ = kCanaryPhases - 1;
            logWarn(concat("GPU canary (", reason, "): no GPU timestamps to measure ", gpuFeatureList(heavy),
                           " with; they run at full workload"));
            return;
        }
        if (fullWorkloadForced()) {
            // Captures on a shared GPU: the ramp would hold a busy GPU's scenes at a reduced workload. The watchdog
            // still turns a feature off past its per-pass or per-frame limit.
            canaryPhase_ = kCanaryPhases - 1;
            logWarn(concat("GPU canary (", reason, "): FORCED FULL WORKLOAD (--rt-full-workload / KOTOR_RT_FULL_WORKLOAD): ",
                           gpuFeatureList(heavy), " run at full workload from the first frame, no ramp; the watchdog limits still hold"));
            return;
        }
        canaryPhase_ = 0;
        logInfo(concat("GPU canary (", reason, "): ", gpuFeatureList(heavy), " start at 1/", 1.0f / kCanaryScales[0],
                       " of their workload; full only once the frames prove fast enough"));
    }

    // A completed frame's pass times (no stall: its fence was waited on): the watchdog's limits, then the canary.
    void readWatchdog(std::uint32_t slot)
    {
        const GpuWatchdog::Reading reading = watchdog_.read(slot);
        if (!reading.valid) {
            return;
        }
        const GpuWatchdog::Limits& configured = watchdog_.limits();
        GpuWatchdog::Limits limits = configured;
        const bool warmup = watchdogWarmup_ > 0;
        if (warmup) {
            --watchdogWarmup_;
            limits.passMs *= kWatchdogWarmupFactor;
            limits.frameMs *= kWatchdogWarmupFactor;
            if (reading.ms[GpuWatchdog::kFrame] > configured.frameMs) {
                logInfo(concat("GPU watchdog: warm-up frame took ", reading.ms[GpuWatchdog::kFrame],
                               " ms (BLAS builds, first-use shader compiles); limits x", kWatchdogWarmupFactor,
                               " for ", kWatchdogWarmupFrames, " frames after a load"));
            }
        }
        const std::uint32_t active = activeGpuFeatures();
        std::uint32_t trip = 0;
        std::string why;
        for (std::uint32_t s = 0; s < GpuWatchdog::kFrame; ++s) {
            const auto segment = static_cast<GpuWatchdog::Segment>(s);
            if ((reading.written & (1u << s)) == 0 || reading.ms[s] <= limits.passMs) {
                continue;
            }
            const std::uint32_t features = GpuWatchdog::segmentFeatures(segment) & active;
            if (features != 0) {
                trip |= features;
                why += concat("the ", GpuWatchdog::segmentName(segment), " pass took ", reading.ms[s], " ms (limit ",
                              limits.passMs, " ms); ");
            } else if (watchdogUnblamedLogs_++ < 4) {
                logWarn(concat("GPU watchdog: the ", GpuWatchdog::segmentName(segment), " pass took ", reading.ms[s],
                               " ms (limit ", limits.passMs, " ms) with no remaster feature in it to turn off"));
            }
        }
        if (trip == 0 && reading.ms[GpuWatchdog::kFrame] > limits.frameMs) {
            int heaviest = -1;
            for (std::uint32_t s = 0; s < GpuWatchdog::kFrame; ++s) {
                const auto segment = static_cast<GpuWatchdog::Segment>(s);
                if ((reading.written & (1u << s)) != 0 && (GpuWatchdog::segmentFeatures(segment) & active) != 0
                    && (heaviest < 0 || reading.ms[s] > reading.ms[static_cast<std::size_t>(heaviest)])) {
                    heaviest = static_cast<int>(s);
                }
            }
            if (heaviest >= 0) {
                const auto segment = static_cast<GpuWatchdog::Segment>(heaviest);
                trip = GpuWatchdog::segmentFeatures(segment) & active;
                why = concat("the frame took ", reading.ms[GpuWatchdog::kFrame], " ms (limit ", limits.frameMs,
                             " ms), the heaviest pass ", GpuWatchdog::segmentName(segment), " ",
                             reading.ms[static_cast<std::size_t>(heaviest)], " ms; ");
            } else if (watchdogUnblamedLogs_++ < 4) {
                logWarn(concat("GPU watchdog: the frame took ", reading.ms[GpuWatchdog::kFrame], " ms (limit ",
                               limits.frameMs, " ms) with no remaster feature to turn off"));
            }
        }
        if (trip != 0) {
            watchdogTrip_ |= trip;
            watchdogReason_ += why;
            return;
        }
        updateRayQuality(reading, warmup);
        updateGiPooling(reading, warmup);
        // The canary: only frames recorded at the current level count, after the warm-up.
        if (warmup || canaryPhase_ >= kCanaryPhases - 1 || reading.scale != canaryScale()) {
            return;
        }
        double heavyMs = 0.0;
        for (const GpuWatchdog::Segment segment : {GpuWatchdog::kPrepare, GpuWatchdog::kScene, GpuWatchdog::kMidScene}) {
            if ((reading.written & (1u << segment)) != 0) {
                heavyMs = std::max(heavyMs, reading.ms[segment]);
            }
        }
        canaryMaxMs_ = std::max(canaryMaxMs_, heavyMs);
        if (++canaryReadings_ < kCanaryReadings) {
            return;
        }
        // Work scales with the level: what the next level would take, if every measured ms grew with it.
        const float next = kCanaryScales[static_cast<std::size_t>(canaryPhase_ + 1)];
        const double predicted = canaryMaxMs_ * static_cast<double>(next / canaryScale());
        if (predicted <= 0.5 * limits.passMs) {
            logInfo(concat("GPU canary: ", canaryMaxMs_, " ms at 1/", 1.0f / canaryScale(), " of the workload, ",
                           predicted, " ms predicted at ", next >= 1.0f ? std::string("full") : concat("1/", 1.0f / next),
                           " (limit ", limits.passMs, " ms): ramping up"));
            ++canaryPhase_;
            canaryReadings_ = 0;
            canaryMaxMs_ = 0.0;
        } else if (!canaryHoldLogged_) {
            canaryHoldLogged_ = true;
            logWarn(concat("GPU canary: ", canaryMaxMs_, " ms at 1/", 1.0f / canaryScale(), " of the workload predicts ",
                           predicted, " ms at the next level, more than half the ", limits.passMs,
                           " ms limit: this scene keeps the reduced workload"));
            appendNotice(concat("Ray tracing runs at reduced quality in this area (the GPU is too slow for the full "
                                "workload: ", static_cast<int>(predicted), " ms a pass predicted)"));
        }
    }

    // Lane perf, --rt-quality auto: at the full workload, every kQualityReadings completed frames, one level up when the
    // GPU frame predicted at the next level fits 90 % of the budget, one down (and the ceiling with it, so it does not
    // swing back) when the measured frame passes the budget by 5 %. The prediction scales the ray passes' segments
    // (prepare: G-buffer, AO, GI, denoise; scene: traced shadows and reflections, and the raster) by the ray count,
    // which overestimates (the raster does not grow), so a step up is never optimistic.
    void updateRayQuality(const GpuWatchdog::Reading& reading, bool warmup)
    {
        if (!rayTracingOn_ || remaster_.rayTracing.quality >= 0 || options_.fixedDt > 0.0 || fullWorkloadForced()) {
            return;
        }
        if (warmup || canaryPhase_ < kCanaryPhases - 1 || reading.scale < 1.0f
            || (reading.written & (1u << GpuWatchdog::kFrame)) == 0) {
            qualityReadings_ = 0;
            qualityFrameMs_ = 0.0;
            qualityRayMs_ = 0.0;
            return;
        }
        qualityFrameMs_ += reading.ms[GpuWatchdog::kFrame];
        for (const GpuWatchdog::Segment segment : {GpuWatchdog::kPrepare, GpuWatchdog::kScene}) {
            if ((reading.written & (1u << segment)) != 0) {
                qualityRayMs_ += reading.ms[segment];
            }
        }
        if (++qualityReadings_ < kQualityReadings) {
            return;
        }
        const double n = static_cast<double>(qualityReadings_);
        const double frameMs = qualityFrameMs_ / n;
        const double rayMs = qualityRayMs_ / n;
        qualityReadings_ = 0;
        qualityFrameMs_ = 0.0;
        qualityRayMs_ = 0.0;
        const double budget = static_cast<double>(remaster_.rayTracing.budgetMs);
        const auto cost = [&](int level) {
            const VulkanRemaster::RayCounts rays = rayTracing_.rayCounts(level);
            return static_cast<double>(rays.gi + rays.reflections) + 0.5 * static_cast<double>(rays.ao);
        };
        const auto describe = [&](int level) {
            const VulkanRemaster::RayCounts rays = rayTracing_.rayCounts(level);
            static constexpr std::array<const char*, 4> kNames{"base", "medium", "high", "ultra"};
            return concat(kNames[static_cast<std::size_t>(level)], " (GI ", rays.gi, ", rough reflections ",
                          rays.reflections, ", AO ", rays.ao, " rays a pixel)");
        };
        if (frameMs > budget * 1.05 && rayQuality_ > 0) {
            rayQualityCeiling_ = rayQuality_ - 1;
            --rayQuality_;
            logInfo(concat("ray quality: GPU frame ", frameMs, " ms over the ", budget, " ms budget: down to ",
                           describe(rayQuality_)));
            return;
        }
        if (rayQuality_ >= rayQualityCeiling_) {
            return;
        }
        const double predicted = frameMs + rayMs * (cost(rayQuality_ + 1) / cost(rayQuality_) - 1.0);
        if (predicted <= budget * 0.9) {
            ++rayQuality_;
            logInfo(concat("ray quality: GPU frame ", frameMs, " ms, ", predicted, " ms predicted at the next level (budget ",
                           budget, " ms): up to ", describe(rayQuality_)));
        } else {
            rayQualityCeiling_ = rayQuality_;
            logInfo(concat("ray quality: GPU frame ", frameMs, " ms, ", predicted, " ms predicted at the next level, over 90 % of the ",
                           budget, " ms budget: stays at ", describe(rayQuality_)));
        }
    }

    // Lane perf, --rt-gi-pool auto: every kQualityReadings completed frames at the full workload, GI pooling (rt_gi.comp:
    // each pixel traces a quarter of its rays and shares its 2x2 block's) turns on when the GI pass took over kGiPoolOn
    // of the GPU frame, and off when, unpooled (four times the pooled pass, which overestimates), it would take under
    // kGiPoolOff. Pooling keeps the sample count but its estimate is a little noisier on finely broken surfaces, so it
    // runs only where GI dominates the frame (kas_m23aa's foliage: 57 % unpooled).
    void updateGiPooling(const GpuWatchdog::Reading& reading, bool warmup)
    {
        const double giMs = rayTracing_.lastGiMs();
        if (!rayTracingOn_ || remaster_.rayTracing.giPool >= 0 || warmup || reading.scale < 1.0f || giMs < 0.0
            || (reading.written & (1u << GpuWatchdog::kFrame)) == 0) {
            giPoolReadings_ = 0;
            giPoolFrameMs_ = 0.0;
            giPoolGiMs_ = 0.0;
            return;
        }
        giPoolFrameMs_ += reading.ms[GpuWatchdog::kFrame];
        giPoolGiMs_ += giMs;
        if (++giPoolReadings_ < kQualityReadings) {
            return;
        }
        const double frameMs = giPoolFrameMs_ / giPoolReadings_;
        const double gi = giPoolGiMs_ / giPoolReadings_;
        giPoolReadings_ = 0;
        giPoolFrameMs_ = 0.0;
        giPoolGiMs_ = 0.0;
        if (frameMs <= 0.0) {
            return;
        }
        if (!giPooled_ && gi / frameMs > kGiPoolOn) {
            giPooled_ = true;
            logInfo(concat("GI pooling on: the GI pass took ", gi, " ms of a ", frameMs, " ms GPU frame"));
        } else if (giPooled_ && 4.0 * gi / (frameMs + 3.0 * gi) < kGiPoolOff) {
            giPooled_ = false;
            logInfo(concat("GI pooling off: the GI pass would take ", 4.0 * gi, " ms of a ", frameMs + 3.0 * gi,
                           " ms GPU frame unpooled"));
        }
    }

    // Turns the watchdog's condemned features off for the rest of the session (idle device, then rebuilt without
    // them) and quarantines them, so the next start keeps them off too until the user re-enables them.
    void applyWatchdogTrip()
    {
        const std::uint32_t features = watchdogTrip_;
        const std::string reason = watchdogReason_;
        watchdogTrip_ = 0;
        watchdogReason_.clear();
        logError(concat("GPU watchdog: ", reason, "turning off ", gpuFeatureList(features),
                        " for the rest of the session"));
        gpuSentinel().quarantine(features, concat("GPU watchdog: ", reason));
        quiesceFrameGen();
        gpuIdle(device_, "vkDeviceWaitIdle (GPU watchdog)");
        if ((features & kGpuRayTracingFeatures) != 0 && rayTracingOn_) {
            // Every ray traced pass goes for this session (the scene pipelines were built for the full set);
            // only the condemned ones are quarantined for the next start.
            sceneRenderer_.setRayTracing(nullptr);
            rayTracing_.shutdown();
            rayTracingOn_ = false;
            disableGpuFeatures(remaster_, kGpuRayTracingFeatures);
            disableGpuFeatures(options_.remaster, kGpuRayTracingFeatures);
            logWarn("GPU watchdog: ray tracing off for this session");
        }
        if ((features & (kGpuPostAo | kGpuBloom)) != 0) {
            disableGpuFeatures(remaster_, features & (kGpuPostAo | kGpuBloom));
            postFx_.shutdown();
            enablePostFx();
            std::string postError;
            if (!postFx_.resize(frame_.renderExtent(), postError)) {
                postFx_.shutdown();
            }
        }
        if ((features & (kGpuFsr | kGpuFrameGen)) != 0) {
            disableGpuFeatures(remaster_, features & (kGpuFsr | kGpuFrameGen));
            configureRemaster();
        } else if (remaster_.frameGeneration) {
            configureFrameGeneration(); // quiesced above
        }
        if ((features & kGpuHdr) != 0) {
            logWarn("GPU watchdog: HDR output keeps its swapchain until the game restarts; it is quarantined, so the "
                    "next start is SDR");
        }
        sceneChanged_ = true;
        appendNotice(concat("GPU watchdog: ", gpuFeatureList(features),
                            " turned off (a GPU pass ran too long).\nStart once with --remaster-reset-safe-mode to "
                            "re-enable."));
        gpuSentinel().arm(activeGpuFeatures(), "after the GPU watchdog");
        startCanary("after the GPU watchdog");
    }

    // What the geometry and light sanitising refused on the module that is ending.
    void logSanitizeTally()
    {
        if (!rayTracingOn_ || sceneModule_.empty()) {
            return;
        }
        const SanitizeTally tally = rayTracing_.takeSanitizeTally();
        if (tally.any()) {
            logWarn(concat("GPU safety: sanitising on ", sceneModule_, ": ", tally.describe()));
        } else {
            logInfo(concat("GPU safety: sanitising on ", sceneModule_, ": nothing refused; ", tally.describe()));
        }
    }

    std::string deviceName_ = "unknown";
    std::string deviceTypeName_ = "unknown";
};

} // namespace

std::unique_ptr<IRenderBackend> createVulkanBackend(std::string& error)
{
    (void)error;
    return std::make_unique<VulkanBackend>();
}

#else

std::unique_ptr<IRenderBackend> createVulkanBackend(std::string& error)
{
    error = "Vulkan backend is disabled in this build (KOTOR_ENGINE_ENABLE_VULKAN=OFF)";
    return nullptr;
}

#endif

} // namespace ke
