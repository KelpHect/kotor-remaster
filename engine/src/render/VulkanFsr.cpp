#include "render/VulkanFsr.h"

#include "core/Log.h"

#include <SDL3/SDL.h>

// The FSR API headers include <vulkan/vulkan.h>; volk.h (VK_NO_PROTOTYPES) came first.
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
        error = concat("amd_fidelityfx_loader_vk.dll not loaded: ", SDL_GetError());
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
                       RemasterUpscaler upscaler, std::string& error)
{
    destroy();
    if (functions_ == nullptr && !load(error)) {
        return false;
    }
    VkDeviceContext deviceContext{device, physicalDevice, vkGetDeviceProcAddr};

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
        error = "no FSR upscaler version for this device";
        return false;
    }

    ffxCreateContextDescUpscale createDesc{};
    createDesc.header.type = FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE;
    // The scene colour is the Classic display-referred, gamma-encoded image (docs/remaster/frame.md).
    createDesc.flags = FFX_UPSCALE_ENABLE_NON_LINEAR_COLORSPACE;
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
    if (upscaler == RemasterUpscaler::Fsr3) {
        for (std::size_t i = 0; i < versions_.size(); ++i) {
            if (versions_[i].rfind("3.", 0) == 0) {
                overrideVersion.versionId = ids[i];
                backend.header.pNext = &overrideVersion.header;
                break;
            }
        }
        if (backend.header.pNext == nullptr) {
            logWarn("FSR 3.1 not offered by the runtime; using its default");
        }
    }
    ffxContext context = nullptr;
    const ffxReturnCode_t result = functions_->createContext(&context, &createDesc.header, nullptr);
    if (result != FFX_API_RETURN_OK || context == nullptr) {
        error = concat("ffxCreateContext(upscale) failed: ", result);
        return false;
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
    logInfo(concat("FSR upscaler ", versionName_, " (offered: ", offered, ") render ", maxRender.width, "x",
                   maxRender.height, " output ", maxOutput.width, "x", maxOutput.height));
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
    desc.exposure = resourceFor(VK_NULL_HANDLE, {});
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
