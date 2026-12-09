#include "render/VulkanFsr.h"

#include "core/Log.h"
#include "render/VulkanGuards.h"

#include <SDL3/SDL.h>

// The FSR API headers include <vulkan/vulkan.h>; volk.h (VK_NO_PROTOTYPES) came first.
#if !defined(_WIN32) && !defined(__declspec)
#define __declspec(x)
#endif
#include "api/include/ffx_api.h"
#include "api/include/vk/ffx_api_vk.h"
#include "upscalers/include/ffx_upscale.h"

#include <cstring>
#include <filesystem>

namespace ke {

struct VulkanFsr::Functions {
    PfnFfxCreateContext createContext = nullptr;
    PfnFfxDestroyContext destroyContext = nullptr;
    PfnFfxConfigure configure = nullptr;
    PfnFfxQuery query = nullptr;
    PfnFfxDispatch dispatch = nullptr;
};

namespace {

void fsrMessage(std::uint32_t type, const wchar_t* message)
{
    std::string text;
    for (const wchar_t* c = message; c != nullptr && *c != 0; ++c) {
        text.push_back(*c < 128 ? static_cast<char>(*c) : '?');
    }
    if (type == FFX_API_MESSAGE_TYPE_ERROR) {
        logError(concat("FSR: ", text));
    } else {
        logWarn(concat("FSR: ", text));
    }
}

FfxApiResource resourceFor(VkImage image, const VkImageCreateInfo& info)
{
    if (image == VK_NULL_HANDLE) {
        return ffxApiGetResourceVK(nullptr, FfxApiResourceDescription{}, FFX_API_RESOURCE_STATE_PIXEL_COMPUTE_READ);
    }
    return ffxApiGetResourceVK(reinterpret_cast<void*>(image), ffxApiGetImageResourceDescriptionVK(image, info, 0),
                               FFX_API_RESOURCE_STATE_PIXEL_COMPUTE_READ);
}

} // namespace

VulkanFsr::~VulkanFsr()
{
    destroy();
    delete functions_;
    if (module_ != nullptr) {
        SDL_UnloadObject(static_cast<SDL_SharedObject*>(module_));
    }
}

// Why the runtime offers no FSR 4 provider on this device: the hardware, or a driver without what it needs.
static std::string fsr4UnsupportedReason(VkPhysicalDevice physicalDevice)
{
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice, &properties);
    if (properties.vendorID != 0x1002u) {
        return "GPU doesn't support FSR 4 ML";
    }
    std::uint32_t count = 0;
    vkEnumerateDeviceExtensionProperties(physicalDevice, nullptr, &count, nullptr);
    std::vector<VkExtensionProperties> extensions(count);
    vkEnumerateDeviceExtensionProperties(physicalDevice, nullptr, &count, extensions.data());
    bool float8 = false;
    bool cooperativeMatrix = false;
    for (const VkExtensionProperties& extension : extensions) {
        float8 |= std::strcmp(extension.extensionName, "VK_EXT_shader_float8") == 0;
        cooperativeMatrix |= std::strcmp(extension.extensionName, "VK_KHR_cooperative_matrix") == 0;
    }
    if (!float8 || !cooperativeMatrix) {
        return "driver too old for FSR 4 ML";
    }
    return "GPU doesn't support FSR 4 ML";
}

std::string VulkanFsr::label() const
{
    if (context_ == nullptr) {
        return {};
    }
    if (machineLearning()) {
        return "FSR 4 (ML)";
    }
    return concat("FSR ", versionName_, " (fallback: ", fallbackReason_, ")");
}

bool VulkanFsr::load(std::string& error)
{
    if (functions_ != nullptr) {
        return true;
    }
    // KOTOR_FSR_LOADER: another loader path (tests point it at a missing file to check the fallback).
    const char* base = SDL_GetBasePath();
    const char* overridePath = SDL_getenv("KOTOR_FSR_LOADER");
    const std::filesystem::path path = overridePath != nullptr && *overridePath != 0
        ? std::filesystem::path(overridePath)
        : std::filesystem::path(base != nullptr ? base : ".") / "amd_fidelityfx_loader_vk.dll";
    SDL_SharedObject* module = SDL_LoadObject(path.string().c_str());
    if (module == nullptr) {
        error = "FSR runtime DLL missing (amd_fidelityfx_loader_vk.dll)";
        logWarn(concat("FSR loader not loaded: ", SDL_GetError()));
        return false;
    }
    auto* functions = new Functions;
    functions->createContext = reinterpret_cast<PfnFfxCreateContext>(SDL_LoadFunction(module, "ffxCreateContext"));
    functions->destroyContext = reinterpret_cast<PfnFfxDestroyContext>(SDL_LoadFunction(module, "ffxDestroyContext"));
    functions->configure = reinterpret_cast<PfnFfxConfigure>(SDL_LoadFunction(module, "ffxConfigure"));
    functions->query = reinterpret_cast<PfnFfxQuery>(SDL_LoadFunction(module, "ffxQuery"));
    functions->dispatch = reinterpret_cast<PfnFfxDispatch>(SDL_LoadFunction(module, "ffxDispatch"));
    if (functions->createContext == nullptr || functions->destroyContext == nullptr || functions->query == nullptr
        || functions->dispatch == nullptr) {
        delete functions;
        SDL_UnloadObject(module);
        error = "amd_fidelityfx_loader_vk.dll lacks the FSR API entry points";
        return false;
    }
    module_ = module;
    functions_ = functions;
    return true;
}

bool VulkanFsr::create(VkDevice device, VkPhysicalDevice physicalDevice, VkExtent2D maxRender, VkExtent2D maxOutput,
                       bool highDynamicRange, std::string& error)
{
    destroy();
    fallbackReason_.clear();
    if (!refusedAll_.empty()) {
        error = concat("FSR refused: ", refusedAll_);
        fallbackReason_ = refusedAll_;
        return false;
    }
    if (device == refusedDevice_ && device != VK_NULL_HANDLE) {
        error = refusedError_;
        fallbackReason_ = refusedReason_;
        return false;
    }
    if (functions_ == nullptr && !load(error)) {
        fallbackReason_ = error;
        return false;
    }
    // The gated entry points (render/VulkanGuards.h): a runtime shader declaring a capability or extension the
    // device did not enable is refused before the driver sees it.
    VkDeviceContext deviceContext{device, physicalDevice, fsrDeviceProcAddr()};

    // What the runtime offers here (newest first).
    std::uint64_t count = 0;
    ffxQueryDescGetVersions versionQuery{};
    versionQuery.header.type = FFX_API_QUERY_DESC_TYPE_GET_VERSIONS;
    versionQuery.createDescType = FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE;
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
    versions_.clear();
    for (std::size_t i = 0; i < names.size(); ++i) {
        versions_.emplace_back(names[i] != nullptr ? names[i] : "?");
    }
    if (versions_.empty()) {
        const char* base = SDL_GetBasePath();
        const bool upscalerDll = std::filesystem::exists(
            std::filesystem::path(base != nullptr ? base : ".") / "amd_fidelityfx_upscaler_vk.dll");
        error = upscalerDll ? "no FSR upscaler for this GPU" : "FSR runtime DLL missing (amd_fidelityfx_upscaler_vk.dll)";
        fallbackReason_ = error;
        return false;
    }

    ffxCreateContextDescUpscale createDesc{};
    createDesc.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE;
    // The scene colour is the Classic display-referred, gamma-encoded image (docs/remaster/frame.md), with SDR
    // and HDR output alike. With HDR output it is not clamped to 1 (no SDR tone map runs: highlights above
    // paper white stay above 1 for the HDR output pass to roll off), so FSR is told the input is HDR; with
    // SDR output it stays in FSR's 0..1 non-linear mode.
    createDesc.flags = FFX_UPSCALE_ENABLE_NON_LINEAR_COLORSPACE
        | (highDynamicRange ? FFX_UPSCALE_ENABLE_HIGH_DYNAMIC_RANGE : 0u);
    highDynamicRange_ = highDynamicRange;
    createDesc.maxRenderSize = {maxRender.width, maxRender.height};
    createDesc.maxUpscaleSize = {maxOutput.width, maxOutput.height};
    createDesc.fpMessage = &fsrMessage;
    ffxCreateContextDescUpscaleVersion headerVersion{};
    headerVersion.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE_VERSION;
    headerVersion.version = FFX_UPSCALER_VERSION;
    ffxCreateBackendVKDesc backend{};
    backend.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_VK;
    backend.deviceContext = deviceContext;
    ffxOverrideVersion overrideVersion{};
    overrideVersion.header.type = FFX_API_DESC_TYPE_OVERRIDE_VERSION;
    createDesc.header.pNext = &headerVersion.header;
    headerVersion.header.pNext = &backend.header;
    // FSR 4 ML by name; where it cannot run, the runtime's FSR 3.1 with the reason (never silent).
    // KOTOR_FSR_FORCE_FALLBACK=1 skips FSR 4 (tests of the fallback path on an FSR 4 GPU).
    auto find = [&](const char* prefix) {
        for (std::size_t i = 0; i < versions_.size(); ++i) {
            if (versions_[i].rfind(prefix, 0) == 0) {
                return i;
            }
        }
        return versions_.size();
    };
    const char* forced = SDL_getenv("KOTOR_FSR_FORCE_FALLBACK");
    const bool forceFallback = forced != nullptr && *forced != 0 && *forced != '0';
    ffxContext context = nullptr;
    // A shader the capability gate refuses while the context is made (render/VulkanGuards.h) fails it too.
    std::string refusal;
    auto createWith = [&](std::size_t pick) {
        overrideVersion.versionId = ids[pick];
        backend.header.pNext = &overrideVersion.header;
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
    std::size_t pick = find("4.");
    if (forceFallback) {
        fallbackReason_ = "forced by KOTOR_FSR_FORCE_FALLBACK";
        pick = versions_.size();
    } else if (pick == versions_.size()) {
        fallbackReason_ = fsr4UnsupportedReason(physicalDevice);
    } else if (!refusedMl_.empty()) {
        fallbackReason_ = refusedMl_;
        pick = versions_.size();
    } else if (const std::string gap = fsr4DeviceGap(); !gap.empty()) {
        refusedMl_ = gap;
        fallbackReason_ = gap;
        pick = versions_.size();
    } else {
        const ffxReturnCode_t result = createWith(pick);
        if (!refusal.empty()) {
            refusedMl_ = concat("FSR 4 ML shaders need what this device does not enable: ", fsrRefusalReason(refusal));
            fallbackReason_ = refusedMl_;
            pick = versions_.size();
        } else if (result != FFX_API_RETURN_OK || context == nullptr) {
            fallbackReason_ = concat("FSR 4 ML failed to start (code ", result, ")");
            pick = versions_.size();
        }
    }
    if (pick == versions_.size()) {
        pick = find("3.");
        if (pick == versions_.size()) {
            error = concat("no FSR 3.1 fallback either (", fallbackReason_, ")");
            return false;
        }
        const ffxReturnCode_t result = createWith(pick);
        if (!refusal.empty()) {
            refusedAll_ = concat("FSR 3.1 shaders need what this device does not enable: ", fsrRefusalReason(refusal));
        }
        if (result != FFX_API_RETURN_OK || context == nullptr) {
            error = concat("FSR 3.1 fallback failed to start (code ", result, "; ", fallbackReason_,
                           refusedAll_.empty() ? std::string() : concat("; ", refusedAll_), ")");
            refusedDevice_ = device;
            refusedError_ = error;
            refusedReason_ = fallbackReason_;
            return false;
        }
    }
    context_ = context;
    ffxQueryGetProviderVersion provider{};
    provider.header.type = FFX_API_QUERY_DESC_TYPE_GET_PROVIDER_VERSION;
    functions_->query(&context, &provider.header);
    versionName_ = provider.versionName != nullptr ? provider.versionName : "?";
    std::string offered;
    for (const std::string& name : versions_) {
        offered += (offered.empty() ? "" : ", ") + name;
    }
    if (!machineLearning() && fallbackReason_.empty()) {
        fallbackReason_ = "the runtime chose it";
    }
    // The inputs this version requires (FFX_API_QUERY_DESC_TYPE_UPSCALE_GET_RESOURCE_REQUIREMENTS) against what
    // dispatch() hands it: colour, depth, motion vectors, exposure and the reactive mask (no transparency and
    // composition mask). A required one we do not provide is an integration error: logged, named.
    {
        ffxQueryDescUpscaleGetResourceRequirements requirements{};
        requirements.header.type = FFX_API_QUERY_DESC_TYPE_UPSCALE_GET_RESOURCE_REQUIREMENTS;
        const ffxReturnCode_t queried = functions_->query(&context, &requirements.header);
        const std::uint64_t provided = FFX_API_QUERY_RESOURCE_INPUT_COLOR | FFX_API_QUERY_RESOURCE_INPUT_DEPTH
            | FFX_API_QUERY_RESOURCE_INPUT_MV | FFX_API_QUERY_RESOURCE_INPUT_EXPOSURE
            | FFX_API_QUERY_RESOURCE_INPUT_REACTIVEMASK;
        if (queried != FFX_API_RETURN_OK) {
            logInfo(concat("FSR upscaler ", versionName_, ": no resource requirements query (code ", queried, ")"));
        } else if ((requirements.required_resources & ~provided) != 0) {
            logError(concat("FSR upscaler ", versionName_, " requires inputs not provided: mask 0x",
                            requirements.required_resources & ~provided, " (required 0x",
                            requirements.required_resources, ")"));
        } else {
            logInfo(concat("FSR upscaler ", versionName_, " inputs: required mask ", requirements.required_resources,
                           ", optional mask ", requirements.optional_resources, ", all required provided"));
        }
    }
    logInfo(concat("FSR upscaler ", versionName_, " (offered: ", offered, ") render ", maxRender.width, "x",
                   maxRender.height, " output ", maxOutput.width, "x", maxOutput.height,
                   highDynamicRange ? ", HDR input (non-linear, above 1)" : ", SDR input (non-linear 0..1)"));
    if (machineLearning()) {
        logInfo(concat("Remaster upscaler: ", label()));
    } else {
        logWarn(concat("Remaster upscaler: ", label()));
    }
    reportedError_ = false;
    return true;
}

void VulkanFsr::destroy()
{
    if (context_ != nullptr && functions_ != nullptr) {
        ffxContext context = context_;
        functions_->destroyContext(&context, nullptr);
    }
    context_ = nullptr;
    versionName_.clear();
}

bool VulkanFsr::dispatch(VkCommandBuffer commandBuffer, const Inputs& in)
{
    if (context_ == nullptr) {
        return false;
    }
    ffxDispatchDescUpscale desc{};
    desc.header.type = FFX_API_DISPATCH_DESC_TYPE_UPSCALE;
    desc.commandList = commandBuffer;
    desc.color = resourceFor(in.colour, in.colourInfo);
    desc.depth = resourceFor(in.depth, in.depthInfo);
    desc.motionVectors = resourceFor(in.motion, in.motionInfo);
    desc.exposure = resourceFor(in.exposure, in.exposureInfo);
    desc.reactive = resourceFor(in.reactive, in.reactiveInfo);
    desc.transparencyAndComposition = resourceFor(VK_NULL_HANDLE, {});
    desc.output = resourceFor(in.output, in.outputInfo);
    desc.jitterOffset = {in.jitterX, in.jitterY};
    // Motion vectors are in UV units (docs/remaster/frame.md).
    desc.motionVectorScale = {static_cast<float>(in.render.width), static_cast<float>(in.render.height)};
    desc.renderSize = {in.render.width, in.render.height};
    desc.upscaleSize = {in.upscale.width, in.upscale.height};
    desc.enableSharpening = in.sharpness > 0.0f;
    desc.sharpness = in.sharpness;
    desc.frameTimeDelta = in.frameMs;
    desc.preExposure = 1.0f;
    desc.reset = in.reset;
    desc.cameraNear = in.nearClip;
    desc.cameraFar = in.farClip;
    desc.cameraFovAngleVertical = in.fovYRadians;
    desc.viewSpaceToMetersFactor = 1.0f; // KotOR units are metres
    desc.flags = FFX_UPSCALE_FLAG_NON_LINEAR_COLOR_SRGB;
    ffxContext context = context_;
    const ffxReturnCode_t result = functions_->dispatch(&context, &desc.header);
    if (result != FFX_API_RETURN_OK) {
        if (!reportedError_) {
            logError(concat("ffxDispatch(upscale) failed: ", result));
            reportedError_ = true;
        }
        return false;
    }
    return true;
}

} // namespace ke
