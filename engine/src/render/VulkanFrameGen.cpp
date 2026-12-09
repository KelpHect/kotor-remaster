#include "render/VulkanFrameGen.h"

#include "core/Log.h"
#include "render/VulkanGuards.h"
#include "render/Bmp.h"
#include "render/GpuFatal.h"

#include <SDL3/SDL.h>

// The FSR API headers include <vulkan/vulkan.h>; volk.h (VK_NO_PROTOTYPES) came first.
#if !defined(_WIN32) && !defined(__declspec)
#define __declspec(x)
#endif
#include "api/include/ffx_api.h"
#include "api/include/vk/ffx_api_vk.h"
#include "framegeneration/include/ffx_framegeneration.h"
#include "framegeneration/include/vk/ffx_api_framegeneration_vk.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <fstream>

namespace ke {

struct VulkanFrameGen::Functions {
    PfnFfxCreateContext createContext = nullptr;
    PfnFfxDestroyContext destroyContext = nullptr;
    PfnFfxConfigure configure = nullptr;
    PfnFfxQuery query = nullptr;
    PfnFfxDispatch dispatch = nullptr;
};

struct VulkanFrameGen::Replacement {
    ffxQueryDescSwapchainReplacementFunctionsVK functions{};
};

namespace {

FfxApiResource resourceFor(VkImage image, const VkImageCreateInfo& info, std::uint32_t state)
{
    if (image == VK_NULL_HANDLE) {
        return ffxApiGetResourceVK(nullptr, FfxApiResourceDescription{}, state);
    }
    return ffxApiGetResourceVK(reinterpret_cast<void*>(image), ffxApiGetImageResourceDescriptionVK(image, info, 0),
                               state);
}

VkImageLayout layoutFor(std::uint32_t state)
{
    switch (state) {
    case FFX_API_RESOURCE_STATE_COMPUTE_READ:
    case FFX_API_RESOURCE_STATE_PIXEL_READ:
    case FFX_API_RESOURCE_STATE_PIXEL_COMPUTE_READ:
        return VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    case FFX_API_RESOURCE_STATE_COPY_SRC:
        return VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    case FFX_API_RESOURCE_STATE_COPY_DEST:
        return VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    case FFX_API_RESOURCE_STATE_PRESENT:
        return VK_IMAGE_LAYOUT_PRESENT_SRC_KHR;
    case FFX_API_RESOURCE_STATE_RENDER_TARGET:
        return VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    default:
        return VK_IMAGE_LAYOUT_GENERAL;
    }
}

ffxReturnCode_t presentHook(ffxCallbackDescFrameGenerationPresent* params, void* user)
{
    return static_cast<VulkanFrameGen*>(user)->onPresent(params);
}

// The swapchain's semaphore waits have no deadline of their own; it calls this about once a millisecond
// while it waits. A wait for one value that lasts longer than the GPU wait bound ends the process
// (render/GpuFatal.h) instead of hanging the game and the screen.
std::int32_t boundedWait(wchar_t*, std::uint64_t value)
{
    thread_local std::uint64_t waitingFor = ~0ull;
    thread_local std::uint64_t start = 0;
    thread_local std::uint64_t last = 0;
    const std::uint64_t now = SDL_GetTicksNS();
    if (value != waitingFor || now - last > 100000000ull) {
        waitingFor = value;
        start = now;
    }
    last = now;
    if (now - start > gpuWaitTimeoutNs()) {
        gpuFatal(kExitGpuTimeout, concat("FSR frame generation swapchain still waiting for value ", value));
    }
    return 0;
}

double nowMs()
{
    return static_cast<double>(SDL_GetPerformanceCounter()) * 1000.0
        / static_cast<double>(SDL_GetPerformanceFrequency());
}

} // namespace

// The generation dispatch the swapchain calls when it wants the generated frame. The back buffer's transfer
// function and luminance range come from the output (sRGB for SDR, PQ for HDR10, scRGB), so the
// interpolation runs in linear light on HDR output too.
struct FrameGenDispatch {
    PfnFfxDispatch dispatch = nullptr;
    ffxContext* context = nullptr;
    std::uint32_t transfer = FFX_API_BACKBUFFER_TRANSFER_FUNCTION_SRGB;
    float minNits = 0.0f;
    float maxNits = 1000.0f;
};
static FrameGenDispatch gDispatch;

static ffxReturnCode_t dispatchGeneration(ffxDispatchDescFrameGeneration* params, void* user)
{
    auto* state = static_cast<FrameGenDispatch*>(user);
    params->backbufferTransferFunction = state->transfer;
    params->minMaxLuminance[0] = state->minNits;
    params->minMaxLuminance[1] = state->maxNits;
    return state->dispatch(state->context, &params->header);
}

VulkanFrameGen::~VulkanFrameGen()
{
    destroyContext();
    delete replacement_;
    delete functions_;
    if (module_ != nullptr) {
        SDL_UnloadObject(static_cast<SDL_SharedObject*>(module_));
    }
}

bool VulkanFrameGen::load(std::string& error)
{
    if (functions_ != nullptr) {
        return true;
    }
    const char* base = SDL_GetBasePath();
    const char* overridePath = SDL_getenv("KOTOR_FSR_LOADER");
    const std::filesystem::path path = overridePath != nullptr && *overridePath != 0
        ? std::filesystem::path(overridePath)
        : std::filesystem::path(base != nullptr ? base : ".") / "amd_fidelityfx_loader_vk.dll";
    SDL_SharedObject* module = SDL_LoadObject(path.string().c_str());
    if (module == nullptr) {
        error = "FSR runtime DLL missing (amd_fidelityfx_loader_vk.dll)";
        return false;
    }
    auto* functions = new Functions;
    functions->createContext = reinterpret_cast<PfnFfxCreateContext>(SDL_LoadFunction(module, "ffxCreateContext"));
    functions->destroyContext = reinterpret_cast<PfnFfxDestroyContext>(SDL_LoadFunction(module, "ffxDestroyContext"));
    functions->configure = reinterpret_cast<PfnFfxConfigure>(SDL_LoadFunction(module, "ffxConfigure"));
    functions->query = reinterpret_cast<PfnFfxQuery>(SDL_LoadFunction(module, "ffxQuery"));
    functions->dispatch = reinterpret_cast<PfnFfxDispatch>(SDL_LoadFunction(module, "ffxDispatch"));
    if (functions->createContext == nullptr || functions->destroyContext == nullptr || functions->configure == nullptr
        || functions->query == nullptr || functions->dispatch == nullptr) {
        delete functions;
        SDL_UnloadObject(module);
        error = "amd_fidelityfx_loader_vk.dll lacks the FSR API entry points";
        return false;
    }
    module_ = module;
    functions_ = functions;
    return true;
}

bool VulkanFrameGen::wrapSwapchain(VkPhysicalDevice physicalDevice, VkDevice device,
                                   const VkSwapchainCreateInfoKHR& createInfo, VkSwapchainKHR& swapchain,
                                   const Queues& queues, std::string& error)
{
    if (functions_ == nullptr && !load(error)) {
        return false;
    }
    device_ = device;
    physicalDevice_ = physicalDevice;
    ffxCreateContextDescFrameGenerationSwapChainVK desc{};
    desc.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_FGSWAPCHAIN_VK;
    desc.physicalDevice = physicalDevice;
    desc.device = device;
    desc.swapchain = &swapchain;
    desc.allocator = nullptr;
    desc.createInfo = createInfo;
    desc.createInfo.oldSwapchain = VK_NULL_HANDLE;
    desc.gameQueue = {queues.game.queue, queues.game.family, nullptr};
    desc.asyncComputeQueue = {queues.asyncCompute.queue, queues.asyncCompute.family, nullptr};
    desc.presentQueue = {queues.present.queue, queues.present.family, nullptr};
    desc.imageAcquireQueue = {queues.imageAcquire.queue, queues.imageAcquire.family, nullptr};
    ffxCreateContextDescFrameGenerationSwapChainVersionVK version{};
    version.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_FRAMEGENERATIONSWAPCHAIN_VERSION_VK;
    version.version = FFX_FRAMEGENERATION_SWAPCHAIN_VK_VERSION;
    desc.header.pNext = &version.header;

    // Which swapchain providers the runtime offers (FSR 3.1's, FSR 4's ML one): logged, and with
    // KOTOR_FSR_FORCE_FALLBACK the 3.x one is asked for by id (the generation context falls back the same way).
    VkDeviceContext deviceContext{device, physicalDevice, vkGetDeviceProcAddr};
    std::uint64_t count = 0;
    ffxQueryDescGetVersions versionQuery{};
    versionQuery.header.type = FFX_API_QUERY_DESC_TYPE_GET_VERSIONS;
    versionQuery.createDescType = FFX_API_CREATE_CONTEXT_DESC_TYPE_FGSWAPCHAIN_VK;
    versionQuery.device = &deviceContext;
    versionQuery.outputCount = &count;
    functions_->query(nullptr, &versionQuery.header);
    std::vector<std::uint64_t> ids(static_cast<std::size_t>(count));
    std::vector<const char*> names(static_cast<std::size_t>(count));
    if (count > 0) {
        versionQuery.versionIds = ids.data();
        versionQuery.versionNames = names.data();
        functions_->query(nullptr, &versionQuery.header);
    }
    std::string offered;
    std::size_t three = names.size();
    for (std::size_t i = 0; i < names.size(); ++i) {
        const std::string name = names[i] != nullptr ? names[i] : "?";
        offered += concat(offered.empty() ? "" : ", ", name);
        if (three == names.size() && name.rfind("3.", 0) == 0) {
            three = i;
        }
    }
    const char* forced = SDL_getenv("KOTOR_FSR_FORCE_FALLBACK");
    const bool forceFallback = forced != nullptr && *forced != 0 && *forced != '0';
    ffxOverrideVersion overrideVersion{};
    overrideVersion.header.type = FFX_API_DESC_TYPE_OVERRIDE_VERSION;
    if (forceFallback && three < ids.size()) {
        overrideVersion.versionId = ids[three];
        version.header.pNext = &overrideVersion.header;
    }
    logInfo(concat("Frame generation swapchain: providers [", offered, "], using ",
                   forceFallback && three < ids.size() ? concat(names[three], " (KOTOR_FSR_FORCE_FALLBACK)")
                                                       : std::string("the runtime's default")));

    ffxContext context = nullptr;
    logInfo(concat("Frame generation swapchain: creating (", createInfo.imageExtent.width, "x",
                   createInfo.imageExtent.height, ", ", createInfo.minImageCount, " images)"));
    const ffxReturnCode_t created = functions_->createContext(&context, &desc.header, nullptr);
    logInfo(concat("Frame generation swapchain: created (code ", created, ")"));
    if (created != FFX_API_RETURN_OK || context == nullptr) {
        if (context != nullptr) {
            functions_->destroyContext(&context, nullptr);
        }
        // The SDK retires the swapchain it was given whether or not its own creation worked
        // (ffxReplaceSwapchainForFrameinterpolationVK destroys it after a failed init too) and only writes the
        // new handle on success: the handle here is stale. The caller makes a plain swapchain again (and keeps
        // the old one only if the surface says it is still in use, i.e. the runtime failed before replacing).
        swapchain = VK_NULL_HANDLE;
        error = concat("frame generation swapchain failed (code ", created, ")");
        return false;
    }
    auto* replacement = new Replacement;
    replacement->functions.header.type = FFX_API_QUERY_DESC_TYPE_FGSWAPCHAIN_FUNCTIONS_VK;
    if (functions_->query(&context, &replacement->functions.header) != FFX_API_RETURN_OK
        || replacement->functions.pOutAcquireNextImageKHR == nullptr) {
        delete replacement;
        functions_->destroyContext(&context, nullptr);
        error = "frame generation swapchain functions unavailable";
        return false;
    }
    delete replacement_;
    replacement_ = replacement;
    swapchainContext_ = context;
    ffxQueryGetProviderVersion resolved{};
    resolved.header.type = FFX_API_QUERY_DESC_TYPE_GET_PROVIDER_VERSION;
    functions_->query(&swapchainContext_, &resolved.header);
    logInfo(concat("Frame generation swapchain: provider ",
                   resolved.versionName != nullptr ? resolved.versionName : "(not reported)", " (id 0x", std::hex,
                   resolved.versionId, std::dec, ")"));
    ffxConfigureDescFrameGenerationSwapChainKeyValueVK wait{};
    wait.header.type = FFX_API_CONFIGURE_DESC_TYPE_FRAMEGENERATIONSWAPCHAIN_KEYVALUE_VK;
    wait.key = FFX_API_CONFIGURE_FG_SWAPCHAIN_KEY_WAITCALLBACK;
    wait.ptr = reinterpret_cast<void*>(&boundedWait);
    functions_->configure(&swapchainContext_, &wait.header);
    return true;
}

void VulkanFrameGen::waitForPresents()
{
    if (swapchainContext_ == nullptr || functions_ == nullptr) {
        return;
    }
    ffxDispatchDescFrameGenerationSwapChainWaitForPresentsVK wait{};
    wait.header.type = FFX_API_DISPATCH_DESC_TYPE_FGSWAPCHAIN_WAIT_FOR_PRESENTS_VK;
    functions_->dispatch(&swapchainContext_, &wait.header);
}

VkResult VulkanFrameGen::getImages(VkDevice device, VkSwapchainKHR swapchain, std::uint32_t* count,
                                   VkImage* images) const
{
    return replacement_->functions.pOutGetSwapchainImagesKHR(device, swapchain, count, images);
}

VkResult VulkanFrameGen::acquire(VkDevice device, VkSwapchainKHR swapchain, std::uint64_t timeout,
                                 VkSemaphore semaphore, VkFence fence, std::uint32_t* index) const
{
    return replacement_->functions.pOutAcquireNextImageKHR(device, swapchain, timeout, semaphore, fence, index);
}

VkResult VulkanFrameGen::present(VkQueue queue, const VkPresentInfoKHR* info) const
{
    return replacement_->functions.pOutQueuePresentKHR(queue, info);
}

void VulkanFrameGen::setHdrMetadata(VkDevice device, VkSwapchainKHR swapchain, const VkHdrMetadataEXT& metadata) const
{
    if (replacement_->functions.pOutSetHdrMetadataEXT != nullptr) {
        replacement_->functions.pOutSetHdrMetadataEXT(device, 1, &swapchain, &metadata);
    }
}

void VulkanFrameGen::destroySwapchain(VkDevice device, VkSwapchainKHR swapchain)
{
    // The SDK's order: no presents in flight, the generation context (its configure-off also waits), the
    // swapchain context, then the swapchain itself.
    waitForPresents();
    destroyContext();
    if (swapchainContext_ != nullptr) {
        ffxContext context = swapchainContext_;
        functions_->destroyContext(&context, nullptr);
        swapchainContext_ = nullptr;
    }
    if (replacement_ != nullptr && swapchain != VK_NULL_HANDLE) {
        replacement_->functions.pOutDestroySwapchainFFXAPI(device, swapchain, nullptr, nullptr);
    }
    delete replacement_;
    replacement_ = nullptr;
    lastSwapchain_ = VK_NULL_HANDLE;
}

bool VulkanFrameGen::createContext(VkDevice device, VkPhysicalDevice physicalDevice, const Output& output,
                                   std::string& error)
{
    destroyContext();
    fallbackReason_.clear();
    versionName_.clear();
    if (!refusedAll_.empty()) {
        error = concat("FSR frame generation refused: ", refusedAll_);
        fallbackReason_ = refusedAll_;
        return false;
    }
    if (functions_ == nullptr && !load(error)) {
        fallbackReason_ = error;
        return false;
    }
    device_ = device;
    physicalDevice_ = physicalDevice;
    output_ = output;
    // The gated entry points (render/VulkanGuards.h): a runtime shader declaring a capability or extension the
    // device did not enable is refused before the driver sees it.
    VkDeviceContext deviceContext{device, physicalDevice, fsrDeviceProcAddr()};

    std::uint64_t count = 0;
    ffxQueryDescGetVersions versionQuery{};
    versionQuery.header.type = FFX_API_QUERY_DESC_TYPE_GET_VERSIONS;
    versionQuery.createDescType = FFX_API_CREATE_CONTEXT_DESC_TYPE_FRAMEGENERATION;
    versionQuery.device = &deviceContext;
    versionQuery.outputCount = &count;
    functions_->query(nullptr, &versionQuery.header);
    std::vector<std::uint64_t> ids(static_cast<std::size_t>(count));
    std::vector<const char*> names(static_cast<std::size_t>(count));
    if (count > 0) {
        versionQuery.versionIds = ids.data();
        versionQuery.versionNames = names.data();
        functions_->query(nullptr, &versionQuery.header);
    }
    std::vector<std::string> versions;
    for (const char* name : names) {
        versions.emplace_back(name != nullptr ? name : "?");
    }
    if (versions.empty()) {
        const char* base = SDL_GetBasePath();
        const bool dll = std::filesystem::exists(std::filesystem::path(base != nullptr ? base : ".")
                                                 / "amd_fidelityfx_framegeneration_vk.dll");
        error = dll ? "no FSR frame generation for this GPU"
                    : "FSR runtime DLL missing (amd_fidelityfx_framegeneration_vk.dll)";
        fallbackReason_ = error;
        return false;
    }

    ffxCreateContextDescFrameGeneration createDesc{};
    createDesc.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_FRAMEGENERATION;
    // Depth is [0, 1] with 1 far (not inverted, finite far plane); synchronous generation on the
    // swapchain's queues (no async workload).
    createDesc.flags = output.hdrMode != 0 ? FFX_FRAMEGENERATION_ENABLE_HIGH_DYNAMIC_RANGE : 0u;
    createDesc.displaySize = {output.display.width, output.display.height};
    createDesc.maxRenderSize = {output.maxRender.width, output.maxRender.height};
    createDesc.backBufferFormat = ffxApiGetSurfaceFormatVK(output.format);
    ffxCreateContextDescFrameGenerationVersion headerVersion{};
    headerVersion.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_FRAMEGENERATION_VERSION;
    headerVersion.version = FFX_FRAMEGENERATION_VERSION;
    ffxCreateContextDescFrameGenerationHudless hudless{};
    hudless.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_FRAMEGENERATION_HUDLESS;
    hudless.hudlessBackBufferFormat = createDesc.backBufferFormat;
    ffxCreateBackendVKDesc backend{};
    backend.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_VK;
    backend.deviceContext = deviceContext;
    ffxOverrideVersion overrideVersion{};
    overrideVersion.header.type = FFX_API_DESC_TYPE_OVERRIDE_VERSION;
    createDesc.header.pNext = &headerVersion.header;
    headerVersion.header.pNext = &hudless.header;
    hudless.header.pNext = &backend.header;
    backend.header.pNext = &overrideVersion.header;

    auto find = [&](const char* prefix) {
        for (std::size_t i = 0; i < versions.size(); ++i) {
            if (versions[i].rfind(prefix, 0) == 0) {
                return i;
            }
        }
        return versions.size();
    };
    const char* forced = SDL_getenv("KOTOR_FSR_FORCE_FALLBACK");
    const bool forceFallback = forced != nullptr && *forced != 0 && *forced != '0';
    ffxContext context = nullptr;
    // A shader the capability gate refuses while the context is made (render/VulkanGuards.h) fails it too.
    std::string refusal;
    auto createWith = [&](std::size_t pick) {
        overrideVersion.versionId = ids[pick];
        context = nullptr;
        (void)takeFsrShaderRefusal();
        ffxReturnCode_t code = functions_->createContext(&context, &createDesc.header, nullptr);
        refusal = takeFsrShaderRefusal();
        if (code == FFX_API_RETURN_OK && !refusal.empty()) {
            code = FFX_API_RETURN_ERROR_RUNTIME_ERROR;
        }
        if (code != FFX_API_RETURN_OK && context != nullptr) {
            // A context the runtime half made before failing still holds its device objects.
            functions_->destroyContext(&context, nullptr);
            context = nullptr;
        }
        return code;
    };
    const std::size_t four = find("4.");
    std::size_t pick = versions.size();
    if (forceFallback) {
        fallbackReason_ = "forced by KOTOR_FSR_FORCE_FALLBACK";
    } else if (four == versions.size()) {
        VkPhysicalDeviceProperties properties{};
        vkGetPhysicalDeviceProperties(physicalDevice, &properties);
        fallbackReason_ = properties.vendorID == 0x1002u ? "driver or GPU without FSR 4 frame generation"
                                                         : "GPU doesn't support FSR 4 frame generation";
    } else if (!refusedMl_.empty()) {
        fallbackReason_ = refusedMl_;
    } else if (const std::string gap = fsr4DeviceGap(); !gap.empty()) {
        refusedMl_ = gap;
        fallbackReason_ = gap;
    } else {
        const ffxReturnCode_t code = createWith(four);
        if (code == FFX_API_RETURN_OK && context != nullptr) {
            pick = four;
            logInfo(concat("Frame generation provider: ", versions[four], " (offered: ", [&] {
                std::string all;
                for (const std::string& v : versions) { all += all.empty() ? v : ", " + v; }
                return all;
            }(), ")"));
        } else if (!refusal.empty()) {
            refusedMl_ = concat("FSR 4 frame generation shaders need what this device does not enable: ", fsrRefusalReason(refusal));
            fallbackReason_ = refusedMl_;
        } else {
            fallbackReason_ = concat("FSR 4 frame generation failed to start (code ", code, ")");
        }
    }
    if (pick == versions.size()) {
        const std::size_t three = find("3.");
        const std::size_t fallback = three != versions.size() ? three : (four == 0 && versions.size() > 1 ? 1 : 0);
        if (forceFallback && three == versions.size()) {
            error = "no FSR 3 frame generation to force";
            return false;
        }
        const ffxReturnCode_t code = createWith(fallback);
        if (!refusal.empty()) {
            refusedAll_ = concat("FSR 3 frame generation shaders need what this device does not enable: ", fsrRefusalReason(refusal));
        }
        if (code != FFX_API_RETURN_OK || context == nullptr) {
            error = concat("FSR frame generation context failed (code ", code, ")",
                           refusedAll_.empty() ? std::string() : concat("; ", refusedAll_));
            fallbackReason_ = error;
            return false;
        }
        pick = fallback;
    }
    versionName_ = versions[pick];
    context_ = context;
    gDispatch.dispatch = functions_->dispatch;
    gDispatch.context = &context_;
    gDispatch.transfer = output.hdrMode == 1   ? FFX_API_BACKBUFFER_TRANSFER_FUNCTION_PQ
                         : output.hdrMode == 2 ? FFX_API_BACKBUFFER_TRANSFER_FUNCTION_SCRGB
                                               : FFX_API_BACKBUFFER_TRANSFER_FUNCTION_SRGB;
    gDispatch.minNits = output.minNits;
    gDispatch.maxNits = output.maxNits;
    return true;
}

void VulkanFrameGen::destroyContext()
{
    if (context_ == nullptr || functions_ == nullptr) {
        context_ = nullptr;
        return;
    }
    if (swapchainContext_ != nullptr) {
        // Generation off and no callbacks before the context goes (the swapchain then presents as is).
        ffxConfigureDescFrameGeneration off{};
        off.header.type = FFX_API_CONFIGURE_DESC_TYPE_FRAMEGENERATION;
        off.frameGenerationEnabled = false;
        off.swapChain = lastSwapchain_;
        functions_->configure(&context_, &off.header);
    }
    ffxContext context = context_;
    functions_->destroyContext(&context, nullptr);
    context_ = nullptr;
}

std::string VulkanFrameGen::label() const
{
    if (context_ == nullptr) {
        return {};
    }
    if (versionName_.rfind("4.", 0) == 0) {
        return "FSR 4 frame generation";
    }
    return concat("FSR ", versionName_, " frame generation (fallback: ", fallbackReason_, ")");
}

bool VulkanFrameGen::prepare(VkCommandBuffer commandBuffer, std::uint64_t frameId, const Prepare& in)
{
    if (context_ == nullptr) {
        return false;
    }
    ffxDispatchDescFrameGenerationPrepareV2 desc{};
    desc.header.type = FFX_API_DISPATCH_DESC_TYPE_FRAMEGENERATION_PREPARE_V2;
    desc.frameID = frameId;
    desc.flags = 0;
    desc.commandList = commandBuffer;
    desc.renderSize = {in.render.width, in.render.height};
    desc.jitterOffset = {in.jitterX, in.jitterY};
    // Motion vectors are UV offsets (previous minus current) at the render size.
    desc.motionVectorScale = {static_cast<float>(in.render.width), static_cast<float>(in.render.height)};
    desc.frameTimeDelta = in.frameMs;
    desc.reset = in.reset;
    desc.cameraNear = in.nearClip;
    desc.cameraFar = in.farClip;
    desc.cameraFovAngleVertical = in.fovYRadians;
    desc.viewSpaceToMetersFactor = 1.0f; // world units are metres
    desc.depth = resourceFor(in.depth, in.depthInfo, FFX_API_RESOURCE_STATE_PIXEL_COMPUTE_READ);
    desc.motionVectors = resourceFor(in.motion, in.motionInfo, FFX_API_RESOURCE_STATE_PIXEL_COMPUTE_READ);
    std::memcpy(desc.cameraPosition, in.position, sizeof(desc.cameraPosition));
    std::memcpy(desc.cameraUp, in.up, sizeof(desc.cameraUp));
    std::memcpy(desc.cameraRight, in.right, sizeof(desc.cameraRight));
    std::memcpy(desc.cameraForward, in.forward, sizeof(desc.cameraForward));
    const ffxReturnCode_t code = functions_->dispatch(&context_, &desc.header);
    if (code != FFX_API_RETURN_OK && !reportedError_) {
        reportedError_ = true;
        logError(concat("FSR frame generation prepare failed (code ", code, ")"));
    }
    return code == FFX_API_RETURN_OK;
}

bool VulkanFrameGen::configure(VkSwapchainKHR swapchain, std::uint64_t frameId, VkImage hudless,
                               const VkImageCreateInfo& hudlessInfo, bool enabled)
{
    if (context_ == nullptr) {
        return false;
    }
    lastSwapchain_ = swapchain;
    ffxConfigureDescFrameGeneration desc{};
    desc.header.type = FFX_API_CONFIGURE_DESC_TYPE_FRAMEGENERATION;
    desc.swapChain = swapchain;
    desc.presentCallback = recording() ? &presentHook : nullptr;
    desc.presentCallbackUserContext = recording() ? this : nullptr;
    desc.frameGenerationCallback = &dispatchGeneration;
    desc.frameGenerationCallbackUserContext = &gDispatch;
    desc.frameGenerationEnabled = enabled;
    desc.allowAsyncWorkloads = false;
    desc.HUDLessColor = resourceFor(hudless, hudlessInfo, FFX_API_RESOURCE_STATE_PIXEL_COMPUTE_READ);
    desc.flags = 0;
    desc.onlyPresentGenerated = false;
    desc.generationRect = {0, 0, static_cast<std::int32_t>(output_.display.width),
                           static_cast<std::int32_t>(output_.display.height)};
    desc.frameID = frameId;
    const ffxReturnCode_t code = functions_->configure(&context_, &desc.header);
    if (code != FFX_API_RETURN_OK && !reportedError_) {
        reportedError_ = true;
        logError(concat("FSR frame generation configure failed (code ", code, ")"));
    }
    return code == FFX_API_RETURN_OK;
}

bool VulkanFrameGen::startRecording(VkPhysicalDevice physicalDevice, VkDevice device,
                                    const std::filesystem::path& folder, int frames, std::string& error)
{
    std::lock_guard lock(recordMutex_);
    const VkDeviceSize pixel = output_.format == VK_FORMAT_R16G16B16A16_SFLOAT ? 8u : 4u;
    const VkDeviceSize bytes = static_cast<VkDeviceSize>(output_.display.width) * output_.display.height * pixel;
    VkPhysicalDeviceMemoryProperties memory{};
    vkGetPhysicalDeviceMemoryProperties(physicalDevice, &memory);
    for (int i = 0; i < frames; ++i) {
        Slot slot;
        VkBufferCreateInfo info{};
        info.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        info.size = bytes;
        info.usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT;
        info.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
        if (vkCreateBuffer(device, &info, nullptr, &slot.buffer) != VK_SUCCESS) {
            error = "frame recording buffer failed";
            return false;
        }
        VkMemoryRequirements requirements{};
        vkGetBufferMemoryRequirements(device, slot.buffer, &requirements);
        std::uint32_t type = UINT32_MAX;
        const VkMemoryPropertyFlags wanted = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
        for (std::uint32_t t = 0; t < memory.memoryTypeCount; ++t) {
            if ((requirements.memoryTypeBits & (1u << t)) != 0 && (memory.memoryTypes[t].propertyFlags & wanted) == wanted) {
                type = t;
                break;
            }
        }
        VkMemoryAllocateInfo allocate{};
        allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        allocate.allocationSize = requirements.size;
        allocate.memoryTypeIndex = type;
        if (type == UINT32_MAX || vkAllocateMemory(device, &allocate, nullptr, &slot.memory) != VK_SUCCESS) {
            vkDestroyBuffer(device, slot.buffer, nullptr);
            error = "frame recording memory failed";
            return false;
        }
        vkBindBufferMemory(device, slot.buffer, slot.memory, 0);
        slots_.push_back(slot);
    }
    nextSlot_ = 0;
    recordFolder_ = folder;
    std::filesystem::create_directories(folder);
    logInfo(concat("FSR frame generation recording: the next ", frames, " presented frames to ", folder.string()));
    return true;
}

std::uint32_t VulkanFrameGen::onPresent(void* raw)
{
    auto* params = static_cast<ffxCallbackDescFrameGenerationPresent*>(raw);
    auto* commandBuffer = static_cast<VkCommandBuffer>(params->commandList);
    auto* source = static_cast<VkImage>(params->currentBackBuffer.resource);
    auto* target = static_cast<VkImage>(params->outputSwapChainBuffer.resource);
    const VkImageLayout sourceLayout = layoutFor(params->currentBackBuffer.state);
    const VkImageLayout targetLayout = layoutFor(params->outputSwapChainBuffer.state);
    const VkExtent3D extent{params->currentBackBuffer.description.width, params->currentBackBuffer.description.height, 1};

    VkImageMemoryBarrier barriers[2]{};
    for (VkImageMemoryBarrier& barrier : barriers) {
        barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        barrier.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        barrier.srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT;
        barrier.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT | VK_ACCESS_TRANSFER_WRITE_BIT;
    }
    barriers[0].image = source;
    barriers[0].oldLayout = sourceLayout;
    barriers[0].newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
    barriers[1].image = target;
    barriers[1].oldLayout = targetLayout;
    barriers[1].newLayout = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                         nullptr, 0, nullptr, 2, barriers);
    VkImageCopy copy{};
    copy.srcSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
    copy.dstSubresource = copy.srcSubresource;
    copy.extent = extent;
    vkCmdCopyImage(commandBuffer, source, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, target,
                   VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &copy);
    {
        std::lock_guard lock(recordMutex_);
        if (nextSlot_ < slots_.size()) {
            Slot& slot = slots_[nextSlot_++];
            VkBufferImageCopy toBuffer{};
            toBuffer.imageSubresource = copy.srcSubresource;
            toBuffer.imageExtent = extent;
            vkCmdCopyImageToBuffer(commandBuffer, source, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, slot.buffer, 1,
                                   &toBuffer);
            slot.used = true;
            slot.generated = params->isGeneratedFrame;
            slot.frameId = params->frameID;
            slot.ms = nowMs();
        }
    }
    for (VkImageMemoryBarrier& barrier : barriers) {
        std::swap(barrier.oldLayout, barrier.newLayout);
        barrier.srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT | VK_ACCESS_TRANSFER_WRITE_BIT;
        barrier.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT;
    }
    vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 0,
                         nullptr, 0, nullptr, 2, barriers);
    return FFX_API_RETURN_OK;
}

void VulkanFrameGen::finishRecording(VkDevice device)
{
    std::lock_guard lock(recordMutex_);
    if (slots_.empty()) {
        return;
    }
    const std::uint32_t width = output_.display.width;
    const std::uint32_t height = output_.display.height;
    std::ofstream csv(recordFolder_ / "fg_frames.csv");
    csv << "index,kind,frame_id,ms,interval_ms,file\n";
    double first = 0.0;
    double previous = 0.0;
    int written = 0;
    int generated = 0;
    std::vector<double> intervals;
    for (std::size_t i = 0; i < slots_.size(); ++i) {
        Slot& slot = slots_[i];
        if (slot.used) {
            const char* kind = slot.generated ? "generated" : "rendered";
            char name[64];
            std::snprintf(name, sizeof(name), "fg_%03zu_%s", i, kind);
            void* mapped = nullptr;
            std::string file;
            if (vkMapMemory(device, slot.memory, 0, VK_WHOLE_SIZE, 0, &mapped) == VK_SUCCESS) {
                const auto* bytes = static_cast<const std::uint8_t*>(mapped);
                if (output_.hdrMode == 0) {
                    // B8G8R8A8 or R8G8B8A8 back buffer: an RGBA picture.
                    const bool bgr = output_.format == VK_FORMAT_B8G8R8A8_UNORM || output_.format == VK_FORMAT_B8G8R8A8_SRGB;
                    std::vector<std::uint8_t> rgba(static_cast<std::size_t>(width) * height * 4);
                    for (std::size_t p = 0; p < static_cast<std::size_t>(width) * height; ++p) {
                        rgba[p * 4 + 0] = bytes[p * 4 + (bgr ? 2 : 0)];
                        rgba[p * 4 + 1] = bytes[p * 4 + 1];
                        rgba[p * 4 + 2] = bytes[p * 4 + (bgr ? 0 : 2)];
                        rgba[p * 4 + 3] = 255;
                    }
                    file = std::string(name) + ".bmp";
                    writeBmpTopDown(recordFolder_ / file, static_cast<int>(width), static_cast<int>(height), rgba);
                } else {
                    // HDR back buffer: the raw words with the screenshot dump's KHDR header.
                    file = std::string(name) + ".hdr.raw";
                    std::ofstream raw(recordFolder_ / file, std::ios::binary);
                    const std::uint32_t header[4] = {0x5244484Bu, width, height, static_cast<std::uint32_t>(output_.hdrMode)};
                    raw.write(reinterpret_cast<const char*>(header), sizeof(header));
                    raw.write(reinterpret_cast<const char*>(bytes),
                              static_cast<std::streamsize>(width) * height * (output_.hdrMode == 2 ? 8 : 4));
                }
                vkUnmapMemory(device, slot.memory);
            }
            if (written == 0) {
                first = slot.ms;
            }
            const double interval = written == 0 ? 0.0 : slot.ms - previous;
            if (written > 0) {
                intervals.push_back(interval);
            }
            previous = slot.ms;
            csv << i << "," << kind << "," << slot.frameId << "," << (slot.ms - first) << "," << interval << ","
                << file << "\n";
            ++written;
            generated += slot.generated ? 1 : 0;
        }
        vkDestroyBuffer(device, slot.buffer, nullptr);
        vkFreeMemory(device, slot.memory, nullptr);
    }
    slots_.clear();
    double mean = 0.0;
    double worst = 0.0;
    for (double interval : intervals) {
        mean += interval;
        worst = std::max(worst, interval);
    }
    mean = intervals.empty() ? 0.0 : mean / static_cast<double>(intervals.size());
    logInfo(concat("FSR frame generation recording: ", written, " presented frames (", generated,
                   " generated) in ", recordFolder_.string(), "; present interval mean ", mean, " ms, worst ",
                   worst, " ms"));
}

} // namespace ke
