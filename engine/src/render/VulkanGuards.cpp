#include "render/VulkanGuards.h"

#include "core/Log.h"
#include "render/GpuFatal.h"

#if __has_include("render/ShaderManifest.h")
#include "render/ShaderManifest.h"
#define KOTOR_HAS_SHADER_MANIFEST 1
#else
#define KOTOR_HAS_SHADER_MANIFEST 0
#endif

#include <algorithm>
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <type_traits>
#include <unordered_set>
#include <vector>

namespace ke {

// ---- shader manifest ------------------------------------------------------------------------------------

namespace {

// Third-party SPIR-V compiled into the engine that the engine hands to the driver itself: Dear ImGui's Vulkan
// backend (imgui 1.93.0, backends/imgui_impl_vulkan.cpp __glsl_shader_vert_spv / __glsl_shader_frag_spv). An
// ImGui update changes these; the UI then refuses to start (logged) until they are updated here.
constexpr ShaderManifestEntry kThirdPartyShaders[] = {
    {"imgui __glsl_shader_vert_spv", 1296u, "8871c1fcd41459f5d29b817331c3fdc914ac1c428f3a8b0be60530f062452ed6"},
    {"imgui __glsl_shader_frag_spv", 900u, "1de277fa9e3fa22815608f1dd32fd97b1fbb74eadec68b817570c73fcf6aedc9"},
};

const std::vector<ShaderManifestEntry>& manifestEntries()
{
    static const std::vector<ShaderManifestEntry> entries = [] {
        std::vector<ShaderManifestEntry> out(std::begin(kThirdPartyShaders), std::end(kThirdPartyShaders));
#if KOTOR_HAS_SHADER_MANIFEST
        for (const auto& entry : shader_manifest::kEntries) {
            out.push_back({entry.sink, static_cast<std::uint32_t>(entry.bytes), entry.sha256});
        }
#endif
        return out;
    }();
    return entries;
}

} // namespace

std::span<const ShaderManifestEntry> shaderManifest()
{
    return manifestEntries();
}

// ---- wrapped entry points ---------------------------------------------------------------------------------

namespace {

struct RealEntryPoints {
    PFN_vkCreateShaderModule createShaderModule = nullptr;
    PFN_vkCreateGraphicsPipelines createGraphicsPipelines = nullptr;
    PFN_vkCreateComputePipelines createComputePipelines = nullptr;
    PFN_vkQueueSubmit queueSubmit = nullptr;
    PFN_vkQueueSubmit2 queueSubmit2 = nullptr;
    PFN_vkQueueWaitIdle queueWaitIdle = nullptr;
    PFN_vkDeviceWaitIdle deviceWaitIdle = nullptr;
    PFN_vkWaitForFences waitForFences = nullptr;
    PFN_vkGetFenceStatus getFenceStatus = nullptr;
    PFN_vkGetQueryPoolResults getQueryPoolResults = nullptr;
    PFN_vkAcquireNextImageKHR acquireNextImage = nullptr;
    PFN_vkQueuePresentKHR queuePresent = nullptr;
    PFN_vkMapMemory mapMemory = nullptr;
    PFN_vkWaitSemaphores waitSemaphores = nullptr;
    PFN_vkGetSemaphoreCounterValue getSemaphoreCounterValue = nullptr;
};
RealEntryPoints g_real;
PFN_vkGetDeviceProcAddr g_realGetDeviceProcAddr = nullptr; // volk's, at install time (the loader's)
std::mutex g_supportMutex;
DeviceShaderSupport g_support;
bool g_supportSet = false;
std::atomic<std::uint32_t> g_fsrRefused{0};
std::string g_fsrRefusal;
std::atomic<std::uint32_t> g_refused{0};
std::mutex g_refusalMutex;
std::string g_refusal;
std::atomic<std::uint64_t> g_submits{0};
std::uint64_t g_forceLostAt = 0;
std::string g_tamperTarget;

// A lost device ends the process before anything else touches it (render/GpuFatal.h, exit 70).
inline VkResult lostCheck(VkResult result, const char* what)
{
    if (result == VK_ERROR_DEVICE_LOST) {
        gpuFatal(kExitGpuDeviceLost, concat(what, " reported VK_ERROR_DEVICE_LOST"));
    }
    return result;
}

void noteRefusal(const std::string& line)
{
    g_refused.fetch_add(1);
    logError(line);
    std::lock_guard lock(g_refusalMutex);
    g_refusal = g_refusal.empty() ? line : g_refusal;
}

// True when `code` is a shipped, build-time validated module (its SHA-256 and size are in the manifest).
bool verifiedSpirv(const std::uint32_t* code, std::size_t bytes, const char* where)
{
    if (code == nullptr || bytes == 0 || bytes % 4u != 0) {
        noteRefusal(concat("GPU safety: shader refused (", where, "): no SPIR-V or a size of ", bytes,
                           " bytes (not whole words)"));
        return false;
    }
    Sha256 digest = sha256(code, bytes);
    const ShaderManifestEntry* entry = findShaderManifestEntry(shaderManifest(), digest, bytes);
    if (entry != nullptr && !g_tamperTarget.empty() && g_tamperTarget == entry->name) {
        // Test hook: the module as if one byte had changed after the build (its digest no longer matches).
        std::vector<std::uint32_t> copy(code, code + bytes / 4u);
        copy[copy.size() / 2u] ^= 0x00010000u;
        digest = sha256(copy.data(), bytes);
        logWarn(concat("GPU safety: KOTOR_GPU_DEBUG_TAMPER_SHADER changed one byte of ", entry->name));
        entry = findShaderManifestEntry(shaderManifest(), digest, bytes);
    }
    if (entry == nullptr) {
        noteRefusal(concat("GPU safety: shader refused (", where, "): ", bytes, " bytes, SHA-256 ", sha256Hex(digest),
                           " is not in the build-time shader manifest (", shaderManifest().size(),
                           " entries); the feature that needs it stays off"));
        return false;
    }
    return true;
}

// "" when the device may run `code`: everything it declares was enabled at device creation (SpirvCapabilities.h).
std::string unmetOnDevice(const std::uint32_t* code, std::size_t bytes)
{
    std::lock_guard lock(g_supportMutex);
    if (!g_supportSet) {
        return {}; // before the device is described (no module is created then)
    }
    return unmetSpirvRequirement(scanSpirv(code, bytes), g_support);
}

bool capableSpirv(const std::uint32_t* code, std::size_t bytes, const char* where)
{
    const std::string unmet = unmetOnDevice(code, bytes);
    if (!unmet.empty()) {
        noteRefusal(concat("GPU safety: shader refused (", where, "): ", bytes, " bytes, ", unmet,
                           ", not enabled on this device; the feature that needs it stays off"));
        return false;
    }
    return true;
}

VKAPI_ATTR VkResult VKAPI_CALL guardedCreateShaderModule(VkDevice device, const VkShaderModuleCreateInfo* info,
                                                         const VkAllocationCallbacks* allocator, VkShaderModule* module)
{
    if (info == nullptr || !verifiedSpirv(info->pCode, info->codeSize, "vkCreateShaderModule")
        || !capableSpirv(info->pCode, info->codeSize, "vkCreateShaderModule")) {
        if (module != nullptr) {
            *module = VK_NULL_HANDLE;
        }
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    return g_real.createShaderModule(device, info, allocator, module);
}

// A stage must name a module (a created, hence verified, one) or carry verified SPIR-V inline in its chain.
bool stageAcceptable(const VkPipelineShaderStageCreateInfo& stage)
{
    if (stage.module != VK_NULL_HANDLE) {
        return true;
    }
    for (const auto* next = static_cast<const VkBaseInStructure*>(stage.pNext); next != nullptr; next = next->pNext) {
        if (next->sType == VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO) {
            const auto* inline_ = reinterpret_cast<const VkShaderModuleCreateInfo*>(next);
            return verifiedSpirv(inline_->pCode, inline_->codeSize, "inline pipeline stage")
                && capableSpirv(inline_->pCode, inline_->codeSize, "inline pipeline stage");
        }
    }
    return false;
}

template <typename CreateInfo>
bool pipelinesAcceptable(std::uint32_t count, const CreateInfo* infos, const char* kind)
{
    for (std::uint32_t i = 0; i < count; ++i) {
        const VkPipelineShaderStageCreateInfo* stages = nullptr;
        std::uint32_t stageCount = 0;
        if constexpr (std::is_same_v<CreateInfo, VkComputePipelineCreateInfo>) {
            stages = &infos[i].stage;
            stageCount = 1;
        } else {
            stages = infos[i].pStages;
            stageCount = infos[i].stageCount;
        }
        for (std::uint32_t s = 0; s < stageCount; ++s) {
            if (!stageAcceptable(stages[s])) {
                noteRefusal(concat("GPU safety: ", kind, " pipeline refused: stage ", s,
                                   " has no verified shader module (refused or not created)"));
                return false;
            }
        }
    }
    return true;
}

VKAPI_ATTR VkResult VKAPI_CALL guardedCreateGraphicsPipelines(VkDevice device, VkPipelineCache cache,
                                                              std::uint32_t count,
                                                              const VkGraphicsPipelineCreateInfo* infos,
                                                              const VkAllocationCallbacks* allocator,
                                                              VkPipeline* pipelines)
{
    if (!pipelinesAcceptable(count, infos, "graphics")) {
        for (std::uint32_t i = 0; i < count; ++i) {
            pipelines[i] = VK_NULL_HANDLE;
        }
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    return lostCheck(g_real.createGraphicsPipelines(device, cache, count, infos, allocator, pipelines),
                     "vkCreateGraphicsPipelines");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedCreateComputePipelines(VkDevice device, VkPipelineCache cache,
                                                             std::uint32_t count,
                                                             const VkComputePipelineCreateInfo* infos,
                                                             const VkAllocationCallbacks* allocator,
                                                             VkPipeline* pipelines)
{
    if (!pipelinesAcceptable(count, infos, "compute")) {
        for (std::uint32_t i = 0; i < count; ++i) {
            pipelines[i] = VK_NULL_HANDLE;
        }
        return VK_ERROR_INITIALIZATION_FAILED;
    }
    return lostCheck(g_real.createComputePipelines(device, cache, count, infos, allocator, pipelines),
                     "vkCreateComputePipelines");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedQueueSubmit(VkQueue queue, std::uint32_t count, const VkSubmitInfo* submits,
                                                  VkFence fence)
{
    const std::uint64_t n = g_submits.fetch_add(1) + 1;
    if (g_forceLostAt != 0 && n >= g_forceLostAt) {
        logWarn(concat("GPU safety: KOTOR_GPU_DEBUG_DEVICE_LOST: submission ", n, " reports VK_ERROR_DEVICE_LOST"));
        return lostCheck(VK_ERROR_DEVICE_LOST, "vkQueueSubmit (forced, KOTOR_GPU_DEBUG_DEVICE_LOST)");
    }
    return lostCheck(g_real.queueSubmit(queue, count, submits, fence), "vkQueueSubmit");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedQueueSubmit2(VkQueue queue, std::uint32_t count, const VkSubmitInfo2* submits,
                                                   VkFence fence)
{
    return lostCheck(g_real.queueSubmit2(queue, count, submits, fence), "vkQueueSubmit2");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedQueueWaitIdle(VkQueue queue)
{
    return lostCheck(g_real.queueWaitIdle(queue), "vkQueueWaitIdle");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedDeviceWaitIdle(VkDevice device)
{
    return lostCheck(g_real.deviceWaitIdle(device), "vkDeviceWaitIdle");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedWaitForFences(VkDevice device, std::uint32_t count, const VkFence* fences,
                                                    VkBool32 waitAll, std::uint64_t timeout)
{
    return lostCheck(g_real.waitForFences(device, count, fences, waitAll, timeout), "vkWaitForFences");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedGetFenceStatus(VkDevice device, VkFence fence)
{
    return lostCheck(g_real.getFenceStatus(device, fence), "vkGetFenceStatus");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedGetQueryPoolResults(VkDevice device, VkQueryPool pool, std::uint32_t first,
                                                          std::uint32_t count, std::size_t size, void* data,
                                                          VkDeviceSize stride, VkQueryResultFlags flags)
{
    return lostCheck(g_real.getQueryPoolResults(device, pool, first, count, size, data, stride, flags),
                     "vkGetQueryPoolResults");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedAcquireNextImage(VkDevice device, VkSwapchainKHR swapchain, std::uint64_t timeout,
                                                       VkSemaphore semaphore, VkFence fence, std::uint32_t* index)
{
    return lostCheck(g_real.acquireNextImage(device, swapchain, timeout, semaphore, fence, index),
                     "vkAcquireNextImageKHR");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedQueuePresent(VkQueue queue, const VkPresentInfoKHR* info)
{
    return lostCheck(g_real.queuePresent(queue, info), "vkQueuePresentKHR");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedMapMemory(VkDevice device, VkDeviceMemory memory, VkDeviceSize offset,
                                                VkDeviceSize size, VkMemoryMapFlags flags, void** data)
{
    return lostCheck(g_real.mapMemory(device, memory, offset, size, flags, data), "vkMapMemory");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedWaitSemaphores(VkDevice device, const VkSemaphoreWaitInfo* info,
                                                     std::uint64_t timeout)
{
    return lostCheck(g_real.waitSemaphores(device, info, timeout), "vkWaitSemaphores");
}

VKAPI_ATTR VkResult VKAPI_CALL guardedGetSemaphoreCounterValue(VkDevice device, VkSemaphore semaphore,
                                                               std::uint64_t* value)
{
    return lostCheck(g_real.getSemaphoreCounterValue(device, semaphore, value), "vkGetSemaphoreCounterValue");
}

template <typename Pfn>
void wrap(Pfn& global, Pfn& real, Pfn guarded)
{
    if (global == nullptr || global == guarded) {
        return; // not loaded (extension absent), or already wrapped
    }
    real = global;
    global = guarded;
}

} // namespace

// ---- the FSR runtimes' entry points --------------------------------------------------------------------

namespace {

struct FsrEntryPoints {
    PFN_vkCreateShaderModule createShaderModule = nullptr;
    PFN_vkCreateComputePipelines createComputePipelines = nullptr;
    PFN_vkCreateGraphicsPipelines createGraphicsPipelines = nullptr;
};
std::mutex g_fsrMutex;
FsrEntryPoints g_fsrReal;

void noteFsrRefusal(const std::string& line)
{
    g_fsrRefused.fetch_add(1);
    std::lock_guard lock(g_refusalMutex);
    if (g_fsrRefusal.empty()) {
        logError(line); // the first of a context's modules; the rest follow from the same cause
        g_fsrRefusal = line;
    }
}

const FsrEntryPoints& fsrReal(VkDevice device)
{
    std::lock_guard lock(g_fsrMutex);
    if (g_fsrReal.createShaderModule == nullptr && g_realGetDeviceProcAddr != nullptr) {
        g_fsrReal.createShaderModule = reinterpret_cast<PFN_vkCreateShaderModule>(
            g_realGetDeviceProcAddr(device, "vkCreateShaderModule"));
        g_fsrReal.createComputePipelines = reinterpret_cast<PFN_vkCreateComputePipelines>(
            g_realGetDeviceProcAddr(device, "vkCreateComputePipelines"));
        g_fsrReal.createGraphicsPipelines = reinterpret_cast<PFN_vkCreateGraphicsPipelines>(
            g_realGetDeviceProcAddr(device, "vkCreateGraphicsPipelines"));
    }
    return g_fsrReal;
}

// The FSR runtimes' modules are not ours (no manifest entry): only the capability check applies.
// KOTOR_FSR4_ALLOW_UNADVERTISED=1 (diagnostic): AMD's signed FSR runtime modules pass even when they declare a
// capability the driver does not advertise (FSR 4's CooperativeMatrixConversionsNV on AMD's own driver, which
// its compiler may accept unlisted). Logged once; the default refuses them.
bool fsrAllowUnadvertised()
{
    static const bool on = [] {
        const std::string v = gpuSafetyEnv("KOTOR_FSR4_ALLOW_UNADVERTISED");
        return !v.empty() && v != "0";
    }();
    return on;
}

// AMD's FSR 4 runtime modules declare VK_NV_cooperative_matrix2 capabilities (CooperativeMatrixConversionsNV)
// that AMD's driver compiles without advertising the extension (FSR 4 ML verified on an RX 9070 XT, driver
// 26.11.2, 4 Dec 2026). On an AMD device only, an FSR runtime module is checked as if that one extension and
// its features were enabled; anything else it declares must still be met. "" when it may run.
std::string fsrUnmetOnDevice(const std::uint32_t* code, std::size_t bytes)
{
    std::lock_guard lock(g_supportMutex);
    if (!g_supportSet) {
        return {};
    }
    const SpirvDeclarations module = scanSpirv(code, bytes);
    std::string unmet = unmetSpirvRequirement(module, g_support);
    if (unmet.empty() || g_support.vendorId != 0x1002u) {
        return unmet;
    }
    DeviceShaderSupport amd = g_support;
    amd.extensions.insert("VK_NV_cooperative_matrix2");
    for (const char* feature : {"cooperativeMatrixWorkgroupScope", "cooperativeMatrixFlexibleDimensions",
                                "cooperativeMatrixReductions", "cooperativeMatrixConversions",
                                "cooperativeMatrixPerElementOperations", "cooperativeMatrixTensorAddressing",
                                "cooperativeMatrixBlockLoads"}) {
        amd.features.insert(feature);
    }
    if (unmetSpirvRequirement(module, amd).empty()) {
        static std::once_flag logged;
        std::call_once(logged, [&] {
            logInfo(concat("GPU safety: FSR runtime module allowed on AMD: ", unmet,
                           " (AMD's compiler accepts it unadvertised)"));
        });
        return {};
    }
    return unmet;
}

bool fsrModuleAllowed(const std::uint32_t* code, std::size_t bytes, const char* where)
{
    const std::string unmet = code == nullptr ? std::string("no SPIR-V") : fsrUnmetOnDevice(code, bytes);
    if (!unmet.empty() && code != nullptr && fsrAllowUnadvertised()) {
        static std::once_flag logged;
        std::call_once(logged, [&] {
            logWarn(concat("GPU safety: FSR shader allowed by KOTOR_FSR4_ALLOW_UNADVERTISED (", where, "): ", unmet));
        });
        return true;
    }
    if (!unmet.empty()) {
        noteFsrRefusal(concat("GPU safety: FSR shader refused (", where, "): ", unmet,
                              ", not enabled on this device (VUID-VkShaderModuleCreateInfo-pCode-08740/08742); "
                              "FSR restarts without it"));
        return false;
    }
    return true;
}

VKAPI_ATTR VkResult VKAPI_CALL fsrCreateShaderModule(VkDevice device, const VkShaderModuleCreateInfo* info,
                                                     const VkAllocationCallbacks* allocator, VkShaderModule* module)
{
    if (info == nullptr || !fsrModuleAllowed(info->pCode, info->codeSize, "vkCreateShaderModule")) {
        if (module != nullptr) {
            *module = VK_NULL_HANDLE;
        }
        return VK_ERROR_FEATURE_NOT_PRESENT;
    }
    return fsrReal(device).createShaderModule(device, info, allocator, module);
}

// A stage without a module carries its SPIR-V inline (VkShaderModuleCreateInfo in its chain, maintenance5).
bool fsrStageAllowed(const VkPipelineShaderStageCreateInfo& stage)
{
    if (stage.module != VK_NULL_HANDLE) {
        return true; // made by fsrCreateShaderModule, so already checked
    }
    for (auto* next = static_cast<const VkBaseInStructure*>(stage.pNext); next != nullptr; next = next->pNext) {
        if (next->sType == VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO) {
            const auto* inline_ = reinterpret_cast<const VkShaderModuleCreateInfo*>(next);
            return fsrModuleAllowed(inline_->pCode, inline_->codeSize, "pipeline stage");
        }
    }
    return true; // no module and no code: the driver rejects it (a module identifier is not used by FSR)
}

template <typename CreateInfo>
bool fsrPipelinesAllowed(std::uint32_t count, const CreateInfo* infos, VkPipeline* pipelines)
{
    for (std::uint32_t i = 0; i < count; ++i) {
        const VkPipelineShaderStageCreateInfo* stages = nullptr;
        std::uint32_t stageCount = 0;
        if constexpr (std::is_same_v<CreateInfo, VkComputePipelineCreateInfo>) {
            stages = &infos[i].stage;
            stageCount = 1;
        } else {
            stages = infos[i].pStages;
            stageCount = infos[i].stageCount;
        }
        for (std::uint32_t s = 0; s < stageCount; ++s) {
            if (!fsrStageAllowed(stages[s])) {
                for (std::uint32_t p = 0; p < count; ++p) {
                    pipelines[p] = VK_NULL_HANDLE;
                }
                return false;
            }
        }
    }
    return true;
}

VKAPI_ATTR VkResult VKAPI_CALL fsrCreateComputePipelines(VkDevice device, VkPipelineCache cache, std::uint32_t count,
                                                         const VkComputePipelineCreateInfo* infos,
                                                         const VkAllocationCallbacks* allocator, VkPipeline* pipelines)
{
    if (!fsrPipelinesAllowed(count, infos, pipelines)) {
        return VK_ERROR_FEATURE_NOT_PRESENT;
    }
    return fsrReal(device).createComputePipelines(device, cache, count, infos, allocator, pipelines);
}

VKAPI_ATTR VkResult VKAPI_CALL fsrCreateGraphicsPipelines(VkDevice device, VkPipelineCache cache, std::uint32_t count,
                                                          const VkGraphicsPipelineCreateInfo* infos,
                                                          const VkAllocationCallbacks* allocator, VkPipeline* pipelines)
{
    if (!fsrPipelinesAllowed(count, infos, pipelines)) {
        return VK_ERROR_FEATURE_NOT_PRESENT;
    }
    return fsrReal(device).createGraphicsPipelines(device, cache, count, infos, allocator, pipelines);
}

// A pipeline the gate refused is VK_NULL_HANDLE, and the FSR runtimes bind and dispatch it anyway: the driver
// faults while recording (an access violation in the ICD, before anything reaches the GPU). The runtime's
// binds and dispatches go through these: a null bind is dropped and marks the command buffer, its dispatches
// are dropped until a real pipeline is bound, and each one counts as a refusal, so the backend never submits
// that command buffer (it restarts FSR without the refused version and records the frame again).
struct FsrCommandEntryPoints {
    PFN_vkCmdBindPipeline bindPipeline = nullptr;
    PFN_vkCmdDispatch dispatch = nullptr;
    PFN_vkCmdDispatchIndirect dispatchIndirect = nullptr;
};
std::mutex g_fsrCommandMutex;
FsrCommandEntryPoints g_fsrCommands;
std::unordered_set<VkCommandBuffer> g_fsrNullBound;

const FsrCommandEntryPoints& fsrCommands(VkDevice device)
{
    std::lock_guard lock(g_fsrCommandMutex);
    if (g_fsrCommands.bindPipeline == nullptr && g_realGetDeviceProcAddr != nullptr) {
        g_fsrCommands.bindPipeline =
            reinterpret_cast<PFN_vkCmdBindPipeline>(g_realGetDeviceProcAddr(device, "vkCmdBindPipeline"));
        g_fsrCommands.dispatch = reinterpret_cast<PFN_vkCmdDispatch>(g_realGetDeviceProcAddr(device, "vkCmdDispatch"));
        g_fsrCommands.dispatchIndirect =
            reinterpret_cast<PFN_vkCmdDispatchIndirect>(g_realGetDeviceProcAddr(device, "vkCmdDispatchIndirect"));
    }
    return g_fsrCommands;
}

bool fsrNullBound(VkCommandBuffer commandBuffer)
{
    std::lock_guard lock(g_fsrCommandMutex);
    return g_fsrNullBound.count(commandBuffer) != 0;
}

VKAPI_ATTR void VKAPI_CALL fsrCmdBindPipeline(VkCommandBuffer commandBuffer, VkPipelineBindPoint bindPoint,
                                              VkPipeline pipeline)
{
    if (pipeline == VK_NULL_HANDLE) {
        {
            std::lock_guard lock(g_fsrCommandMutex);
            g_fsrNullBound.insert(commandBuffer);
        }
        noteFsrRefusal("GPU safety: FSR bound a refused (null) pipeline; its dispatches are dropped and the frame "
                       "is not submitted");
        return;
    }
    {
        std::lock_guard lock(g_fsrCommandMutex);
        g_fsrNullBound.erase(commandBuffer);
    }
    g_fsrCommands.bindPipeline(commandBuffer, bindPoint, pipeline);
}

VKAPI_ATTR void VKAPI_CALL fsrCmdDispatch(VkCommandBuffer commandBuffer, std::uint32_t x, std::uint32_t y,
                                          std::uint32_t z)
{
    if (fsrNullBound(commandBuffer)) {
        g_fsrRefused.fetch_add(1);
        return;
    }
    g_fsrCommands.dispatch(commandBuffer, x, y, z);
}

VKAPI_ATTR void VKAPI_CALL fsrCmdDispatchIndirect(VkCommandBuffer commandBuffer, VkBuffer buffer, VkDeviceSize offset)
{
    if (fsrNullBound(commandBuffer)) {
        g_fsrRefused.fetch_add(1);
        return;
    }
    g_fsrCommands.dispatchIndirect(commandBuffer, buffer, offset);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL fsrGetDeviceProcAddr(VkDevice device, const char* name)
{
    if (name != nullptr) {
        if (std::strcmp(name, "vkCmdBindPipeline") == 0 && fsrCommands(device).bindPipeline != nullptr) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrCmdBindPipeline);
        }
        if (std::strcmp(name, "vkCmdDispatch") == 0 && fsrCommands(device).dispatch != nullptr) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrCmdDispatch);
        }
        if (std::strcmp(name, "vkCmdDispatchIndirect") == 0 && fsrCommands(device).dispatchIndirect != nullptr) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrCmdDispatchIndirect);
        }
        if (std::strcmp(name, "vkCreateShaderModule") == 0) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrCreateShaderModule);
        }
        if (std::strcmp(name, "vkCreateComputePipelines") == 0) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrCreateComputePipelines);
        }
        if (std::strcmp(name, "vkCreateGraphicsPipelines") == 0) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrCreateGraphicsPipelines);
        }
        if (std::strcmp(name, "vkGetDeviceProcAddr") == 0) {
            return reinterpret_cast<PFN_vkVoidFunction>(&fsrGetDeviceProcAddr);
        }
    }
    return g_realGetDeviceProcAddr != nullptr ? g_realGetDeviceProcAddr(device, name) : nullptr;
}

} // namespace

DeviceShaderSupport describeDevice(const VkDeviceCreateInfo& createInfo, VkPhysicalDevice physicalDevice,
                                   std::uint32_t apiVersion)
{
    DeviceShaderSupport out;
    out.apiVersion = apiVersion;
    VkPhysicalDeviceSubgroupProperties subgroup{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_PROPERTIES};
    VkPhysicalDeviceProperties2 properties{VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2};
    properties.pNext = &subgroup;
    vkGetPhysicalDeviceProperties2(physicalDevice, &properties);
    out.subgroupOperations = subgroup.supportedOperations;
    out.vendorId = properties.properties.vendorID;
    for (std::uint32_t i = 0; i < createInfo.enabledExtensionCount; ++i) {
        out.extensions.insert(createInfo.ppEnabledExtensionNames[i]);
    }
#define KE_FEATURE(s, member)                                                                                          \
    if ((s).member == VK_TRUE) {                                                                                       \
        out.features.insert(#member);                                                                                  \
    }
    const auto core = [&](const VkPhysicalDeviceFeatures& f) {
        KE_FEATURE(f, geometryShader)
        KE_FEATURE(f, tessellationShader)
        KE_FEATURE(f, shaderFloat64)
        KE_FEATURE(f, shaderInt64)
        KE_FEATURE(f, shaderInt16)
        KE_FEATURE(f, shaderImageGatherExtended)
        KE_FEATURE(f, shaderStorageImageMultisample)
        KE_FEATURE(f, shaderUniformBufferArrayDynamicIndexing)
        KE_FEATURE(f, shaderSampledImageArrayDynamicIndexing)
        KE_FEATURE(f, shaderStorageBufferArrayDynamicIndexing)
        KE_FEATURE(f, shaderStorageImageArrayDynamicIndexing)
        KE_FEATURE(f, shaderClipDistance)
        KE_FEATURE(f, shaderCullDistance)
        KE_FEATURE(f, imageCubeArray)
        KE_FEATURE(f, sampleRateShading)
        KE_FEATURE(f, shaderResourceResidency)
        KE_FEATURE(f, shaderResourceMinLod)
        KE_FEATURE(f, shaderStorageImageReadWithoutFormat)
        KE_FEATURE(f, shaderStorageImageWriteWithoutFormat)
        KE_FEATURE(f, multiViewport)
    };
    if (createInfo.pEnabledFeatures != nullptr) {
        core(*createInfo.pEnabledFeatures);
    }
    for (auto* next = static_cast<const VkBaseInStructure*>(createInfo.pNext); next != nullptr; next = next->pNext) {
        switch (next->sType) {
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2:
            core(reinterpret_cast<const VkPhysicalDeviceFeatures2*>(next)->features);
            break;
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceVulkan11Features*>(next);
            KE_FEATURE(f, storageBuffer16BitAccess)
            KE_FEATURE(f, uniformAndStorageBuffer16BitAccess)
            KE_FEATURE(f, storagePushConstant16)
            KE_FEATURE(f, storageInputOutput16)
            KE_FEATURE(f, multiview)
            KE_FEATURE(f, variablePointersStorageBuffer)
            KE_FEATURE(f, variablePointers)
            KE_FEATURE(f, shaderDrawParameters)
            break;
        }
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceVulkan12Features*>(next);
            KE_FEATURE(f, storageBuffer8BitAccess)
            KE_FEATURE(f, uniformAndStorageBuffer8BitAccess)
            KE_FEATURE(f, storagePushConstant8)
            KE_FEATURE(f, shaderBufferInt64Atomics)
            KE_FEATURE(f, shaderSharedInt64Atomics)
            KE_FEATURE(f, shaderFloat16)
            KE_FEATURE(f, shaderInt8)
            KE_FEATURE(f, shaderInputAttachmentArrayDynamicIndexing)
            KE_FEATURE(f, shaderUniformTexelBufferArrayDynamicIndexing)
            KE_FEATURE(f, shaderStorageTexelBufferArrayDynamicIndexing)
            KE_FEATURE(f, shaderUniformBufferArrayNonUniformIndexing)
            KE_FEATURE(f, shaderSampledImageArrayNonUniformIndexing)
            KE_FEATURE(f, shaderStorageBufferArrayNonUniformIndexing)
            KE_FEATURE(f, shaderStorageImageArrayNonUniformIndexing)
            KE_FEATURE(f, shaderInputAttachmentArrayNonUniformIndexing)
            KE_FEATURE(f, shaderUniformTexelBufferArrayNonUniformIndexing)
            KE_FEATURE(f, shaderStorageTexelBufferArrayNonUniformIndexing)
            KE_FEATURE(f, runtimeDescriptorArray)
            KE_FEATURE(f, vulkanMemoryModel)
            KE_FEATURE(f, vulkanMemoryModelDeviceScope)
            KE_FEATURE(f, bufferDeviceAddress)
            KE_FEATURE(f, shaderOutputViewportIndex)
            KE_FEATURE(f, shaderOutputLayer)
            break;
        }
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceVulkan13Features*>(next);
            KE_FEATURE(f, shaderDemoteToHelperInvocation)
            KE_FEATURE(f, shaderIntegerDotProduct)
            break;
        }
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_COOPERATIVE_MATRIX_FEATURES_KHR:
            KE_FEATURE(*reinterpret_cast<const VkPhysicalDeviceCooperativeMatrixFeaturesKHR*>(next), cooperativeMatrix)
            break;
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT8_FEATURES_EXT: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceShaderFloat8FeaturesEXT*>(next);
            KE_FEATURE(f, shaderFloat8)
            KE_FEATURE(f, shaderFloat8CooperativeMatrix)
            break;
        }
#ifdef VK_KHR_shader_bfloat16
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_BFLOAT16_FEATURES_KHR: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceShaderBfloat16FeaturesKHR*>(next);
            KE_FEATURE(f, shaderBFloat16Type)
            KE_FEATURE(f, shaderBFloat16DotProduct)
            KE_FEATURE(f, shaderBFloat16CooperativeMatrix)
            break;
        }
#endif
#ifdef VK_KHR_compute_shader_derivatives
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_COMPUTE_SHADER_DERIVATIVES_FEATURES_KHR: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceComputeShaderDerivativesFeaturesKHR*>(next);
            KE_FEATURE(f, computeDerivativeGroupQuads)
            KE_FEATURE(f, computeDerivativeGroupLinear)
            break;
        }
#endif
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_IMAGE_ATOMIC_INT64_FEATURES_EXT:
            KE_FEATURE(*reinterpret_cast<const VkPhysicalDeviceShaderImageAtomicInt64FeaturesEXT*>(next),
                       shaderImageInt64Atomics)
            break;
#ifdef VK_NV_cooperative_matrix2
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_COOPERATIVE_MATRIX_2_FEATURES_NV: {
            const auto& f = *reinterpret_cast<const VkPhysicalDeviceCooperativeMatrix2FeaturesNV*>(next);
            KE_FEATURE(f, cooperativeMatrixReductions)
            KE_FEATURE(f, cooperativeMatrixConversions)
            KE_FEATURE(f, cooperativeMatrixPerElementOperations)
            KE_FEATURE(f, cooperativeMatrixTensorAddressing)
            KE_FEATURE(f, cooperativeMatrixBlockLoads)
            break;
        }
#endif
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_QUERY_FEATURES_KHR:
            KE_FEATURE(*reinterpret_cast<const VkPhysicalDeviceRayQueryFeaturesKHR*>(next), rayQuery)
            break;
        case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAGMENT_SHADER_BARYCENTRIC_FEATURES_KHR:
            KE_FEATURE(*reinterpret_cast<const VkPhysicalDeviceFragmentShaderBarycentricFeaturesKHR*>(next),
                       fragmentShaderBarycentric)
            break;
        default:
            break;
        }
    }
#undef KE_FEATURE
    return out;
}

bool deviceFeatureEnabled(const char* feature)
{
    std::lock_guard lock(g_supportMutex);
    return g_supportSet && g_support.features.count(feature) != 0;
}

std::string fsr4DeviceGap()
{
    bool amd = false;
    {
        std::lock_guard lock(g_supportMutex);
        amd = g_supportSet && g_support.vendorId == 0x1002u;
    }
    if (amd || deviceFeatureEnabled("cooperativeMatrixConversions") || fsrAllowUnadvertised()) {
        return {};
    }
    return "FSR 4 ML shaders need VK_NV_cooperative_matrix2 (cooperativeMatrixConversions), not enabled on this device";
}

void setDeviceShaderSupport(DeviceShaderSupport support)
{
    std::string features;
    for (const std::string& feature : support.features) {
        features += (features.empty() ? "" : " ") + feature;
    }
    logInfo(concat("GPU safety: shader capability gate: API ", support.apiVersion >> 22u, ".",
                   (support.apiVersion >> 12u) & 0x3FFu, ", ", support.extensions.size(), " extensions, ",
                   support.features.size(), " shader features enabled (", features, ")"));
    std::lock_guard lock(g_supportMutex);
    g_support = std::move(support);
    g_supportSet = true;
}

PFN_vkGetDeviceProcAddr fsrDeviceProcAddr()
{
    return &fsrGetDeviceProcAddr;
}

std::string takeFsrShaderRefusal()
{
    std::lock_guard lock(g_refusalMutex);
    std::string out;
    out.swap(g_fsrRefusal);
    return out;
}

std::string fsrRefusalReason(const std::string& line)
{
    std::string text = line;
    if (const std::size_t at = text.find("): "); at != std::string::npos) {
        text = text.substr(at + 3);
    }
    if (const std::size_t at = text.find(", not enabled on this device"); at != std::string::npos) {
        text = text.substr(0, at);
    }
    return text;
}

std::uint32_t fsrRefusedShaderCount()
{
    return g_fsrRefused.load();
}

void installVulkanGuards()
{
    if (g_realGetDeviceProcAddr == nullptr) {
        g_realGetDeviceProcAddr = vkGetDeviceProcAddr;
    }
    if (const std::string text = gpuSafetyEnv("KOTOR_GPU_DEBUG_DEVICE_LOST"); !text.empty()) {
        g_forceLostAt = std::strtoull(text.c_str(), nullptr, 10);
    }
    if (std::string text = gpuSafetyEnv("KOTOR_GPU_DEBUG_TAMPER_SHADER"); !text.empty()) {
        g_tamperTarget = text;
    }
    wrap(vkCreateShaderModule, g_real.createShaderModule, &guardedCreateShaderModule);
    wrap(vkCreateGraphicsPipelines, g_real.createGraphicsPipelines, &guardedCreateGraphicsPipelines);
    wrap(vkCreateComputePipelines, g_real.createComputePipelines, &guardedCreateComputePipelines);
    wrap(vkQueueSubmit, g_real.queueSubmit, &guardedQueueSubmit);
    wrap(vkQueueSubmit2, g_real.queueSubmit2, &guardedQueueSubmit2);
    wrap(vkQueueWaitIdle, g_real.queueWaitIdle, &guardedQueueWaitIdle);
    wrap(vkDeviceWaitIdle, g_real.deviceWaitIdle, &guardedDeviceWaitIdle);
    wrap(vkWaitForFences, g_real.waitForFences, &guardedWaitForFences);
    wrap(vkGetFenceStatus, g_real.getFenceStatus, &guardedGetFenceStatus);
    wrap(vkGetQueryPoolResults, g_real.getQueryPoolResults, &guardedGetQueryPoolResults);
    wrap(vkAcquireNextImageKHR, g_real.acquireNextImage, &guardedAcquireNextImage);
    wrap(vkQueuePresentKHR, g_real.queuePresent, &guardedQueuePresent);
    wrap(vkMapMemory, g_real.mapMemory, &guardedMapMemory);
    wrap(vkWaitSemaphores, g_real.waitSemaphores, &guardedWaitSemaphores);
    wrap(vkGetSemaphoreCounterValue, g_real.getSemaphoreCounterValue, &guardedGetSemaphoreCounterValue);
    logInfo(concat("GPU safety: shader manifest ", shaderManifest().size(), " entries",
                   KOTOR_HAS_SHADER_MANIFEST ? "" : " (ShaderManifest.h missing from this build: every shader is refused)",
                   "; lost-device exits wrapped", g_forceLostAt != 0 ? concat(" (forced at submission ", g_forceLostAt, ")") : std::string()));
}

std::uint32_t refusedShaderCount()
{
    return g_refused.load();
}

std::string takeShaderRefusal()
{
    std::lock_guard lock(g_refusalMutex);
    std::string out;
    out.swap(g_refusal);
    return out;
}

// ---- watchdog ---------------------------------------------------------------------------------------------

const char* GpuWatchdog::segmentName(Segment segment)
{
    switch (segment) {
    case kPrepare: return "ray tracing prepare";
    case kScene: return "scene";
    case kMidScene: return "path tracing";
    case kPost: return "post";
    case kResolve: return "resolve";
    case kHdr: return "hdr compose";
    case kFrame: return "frame";
    case kSegmentCount: break;
    }
    return "?";
}

std::uint32_t GpuWatchdog::segmentFeatures(Segment segment)
{
    switch (segment) {
    case kPrepare: return kGpuRayTracingFeatures;
    case kScene: return kGpuRtShadows | kGpuRtReflections | kGpuShadowMaps;
    case kMidScene: return kGpuPathTracing | kGpuCaustics;
    case kPost: return kGpuPostAo | kGpuBloom;
    case kResolve: return kGpuFsr;
    case kHdr: return kGpuHdr;
    case kFrame:
    case kSegmentCount: break;
    }
    return 0;
}

namespace {

double envMs(const char* name, double fallback)
{
    const std::string text = gpuSafetyEnv(name);
    if (text.empty()) {
        return fallback;
    }
    const double value = std::strtod(text.c_str(), nullptr);
    return value > 0.0 ? value : fallback;
}

} // namespace

bool GpuWatchdog::initialize(VkDevice device, VkPhysicalDevice physicalDevice, std::uint32_t queueFamily,
                             std::uint32_t slots, bool cpuDevice)
{
    shutdown();
    device_ = device;
    slots_ = std::min(slots, kMaxSlots);
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice, &properties);
    std::uint32_t familyCount = 0;
    vkGetPhysicalDeviceQueueFamilyProperties(physicalDevice, &familyCount, nullptr);
    std::vector<VkQueueFamilyProperties> families(familyCount);
    vkGetPhysicalDeviceQueueFamilyProperties(physicalDevice, &familyCount, families.data());
    const std::uint32_t validBits = queueFamily < familyCount ? families[queueFamily].timestampValidBits : 0u;
    if (validBits == 0 || properties.limits.timestampPeriod <= 0.0f) {
        logWarn("GPU watchdog: the queue has no timestamps; per-pass GPU time limits are off");
        return false;
    }
    validMask_ = validBits >= 64 ? ~0ull : (1ull << validBits) - 1ull;
    periodNs_ = properties.limits.timestampPeriod;
    const double factor = cpuDevice ? 40.0 : 1.0;
    limits_.passMs = envMs("KOTOR_GPU_WATCHDOG_PASS_MS", 100.0 * factor);
    limits_.frameMs = envMs("KOTOR_GPU_WATCHDOG_FRAME_MS", 250.0 * factor);
    VkQueryPoolCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
    info.queryType = VK_QUERY_TYPE_TIMESTAMP;
    info.queryCount = kSegmentCount * 2u * slots_;
    if (vkCreateQueryPool(device_, &info, nullptr, &pool_) != VK_SUCCESS) {
        pool_ = VK_NULL_HANDLE;
        logWarn("GPU watchdog: no timestamp query pool; per-pass GPU time limits are off");
        return false;
    }
    recorded_ = {};
    if (const std::string text = gpuSafetyEnv("KOTOR_GPU_DEBUG_SLOW_PASS"); !text.empty()) {
        // Busy work only where no GPU watchdog of the OS can reset anything: a software device (lavapipe).
        const std::size_t colon = text.find(':');
        const std::string name = text.substr(0, colon);
        for (std::uint32_t s = 0; s < kSegmentCount; ++s) {
            std::string candidate = segmentName(static_cast<Segment>(s));
            for (char& c : candidate) {
                c = c == ' ' ? '_' : c;
            }
            if (name == candidate) {
                slowSegment_ = static_cast<int>(s);
            }
        }
        std::uint32_t mib = 256;
        slowCount_ = 8;
        if (colon != std::string::npos) {
            const std::string amount = text.substr(colon + 1);
            const std::size_t x = amount.find('x');
            mib = static_cast<std::uint32_t>(std::strtoul(amount.c_str(), nullptr, 10));
            slowCount_ = x != std::string::npos ? static_cast<std::uint32_t>(std::strtoul(amount.c_str() + x + 1, nullptr, 10)) : 8u;
        }
        slowBytes_ = static_cast<VkDeviceSize>(std::clamp<std::uint32_t>(mib, 1u, 1024u)) * 1024u * 1024u;
        slowCount_ = std::clamp<std::uint32_t>(slowCount_, 1u, 64u);
        if (!cpuDevice) {
            logWarn("GPU watchdog: KOTOR_GPU_DEBUG_SLOW_PASS ignored on a hardware GPU (software devices only)");
            slowSegment_ = -1;
        } else if (slowSegment_ < 0 || slowSegment_ == kScene || slowSegment_ == kFrame) {
            logWarn(concat("GPU watchdog: KOTOR_GPU_DEBUG_SLOW_PASS segment '", name,
                           "' unknown or inside rendering (ray_tracing_prepare, path_tracing, post, resolve, hdr_compose)"));
            slowSegment_ = -1;
        } else {
            VkBufferCreateInfo buffer{};
            buffer.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
            buffer.size = slowBytes_;
            buffer.usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT;
            VkMemoryRequirements requirements{};
            VkPhysicalDeviceMemoryProperties memory{};
            vkGetPhysicalDeviceMemoryProperties(physicalDevice, &memory);
            if (vkCreateBuffer(device_, &buffer, nullptr, &slowBuffer_) == VK_SUCCESS) {
                vkGetBufferMemoryRequirements(device_, slowBuffer_, &requirements);
                std::uint32_t type = UINT32_MAX;
                for (std::uint32_t i = 0; i < memory.memoryTypeCount && type == UINT32_MAX; ++i) {
                    if ((requirements.memoryTypeBits & (1u << i)) != 0) {
                        type = i;
                    }
                }
                VkMemoryAllocateInfo allocate{};
                allocate.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
                allocate.allocationSize = requirements.size;
                allocate.memoryTypeIndex = type;
                if (type == UINT32_MAX || vkAllocateMemory(device_, &allocate, nullptr, &slowMemory_) != VK_SUCCESS
                    || vkBindBufferMemory(device_, slowBuffer_, slowMemory_, 0) != VK_SUCCESS) {
                    slowSegment_ = -1;
                }
            } else {
                slowSegment_ = -1;
            }
            if (slowSegment_ >= 0) {
                logWarn(concat("GPU watchdog: KOTOR_GPU_DEBUG_SLOW_PASS: ", slowCount_, " x ", slowBytes_ >> 20u,
                               " MiB of buffer fills inside the ", segmentName(static_cast<Segment>(slowSegment_)),
                               " segment every frame"));
            }
        }
    }
    logInfo(concat("GPU watchdog: on, limits ", limits_.passMs, " ms per pass, ", limits_.frameMs, " ms per frame",
                   cpuDevice ? " (software device: x40)" : ""));
    return true;
}

void GpuWatchdog::shutdown()
{
    if (device_ == VK_NULL_HANDLE) {
        return;
    }
    if (pool_ != VK_NULL_HANDLE) {
        vkDestroyQueryPool(device_, pool_, nullptr);
        pool_ = VK_NULL_HANDLE;
    }
    if (slowBuffer_ != VK_NULL_HANDLE) {
        vkDestroyBuffer(device_, slowBuffer_, nullptr);
        slowBuffer_ = VK_NULL_HANDLE;
    }
    if (slowMemory_ != VK_NULL_HANDLE) {
        vkFreeMemory(device_, slowMemory_, nullptr);
        slowMemory_ = VK_NULL_HANDLE;
    }
    slowSegment_ = -1;
    recorded_ = {};
    device_ = VK_NULL_HANDLE;
}

void GpuWatchdog::beginFrame(VkCommandBuffer commandBuffer, std::uint32_t slot)
{
    if (pool_ == VK_NULL_HANDLE) {
        return;
    }
    slot_ = slot % slots_;
    vkCmdResetQueryPool(commandBuffer, pool_, slot_ * kSegmentCount * 2u, kSegmentCount * 2u);
    beganMask_[slot_] = 0;
    endedMask_[slot_] = 0;
    recorded_[slot_] = true;
    begin(commandBuffer, kFrame, true);
}

void GpuWatchdog::begin(VkCommandBuffer commandBuffer, Segment segment, bool outsideRendering)
{
    const std::uint32_t bit = 1u << segment;
    if (pool_ == VK_NULL_HANDLE || !recorded_[slot_] || (beganMask_[slot_] & bit) != 0) {
        return;
    }
    vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, pool_,
                        (slot_ * kSegmentCount + segment) * 2u);
    beganMask_[slot_] |= bit;
    if (outsideRendering && slowSegment_ == static_cast<int>(segment)) {
        busyWork(commandBuffer, segment);
    }
}

void GpuWatchdog::end(VkCommandBuffer commandBuffer, Segment segment)
{
    const std::uint32_t bit = 1u << segment;
    if (pool_ == VK_NULL_HANDLE || (beganMask_[slot_] & bit) == 0 || (endedMask_[slot_] & bit) != 0) {
        return;
    }
    vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, pool_,
                        (slot_ * kSegmentCount + segment) * 2u + 1u);
    endedMask_[slot_] |= bit;
}

void GpuWatchdog::endFrame(VkCommandBuffer commandBuffer)
{
    end(commandBuffer, kFrame);
}

void GpuWatchdog::busyWork(VkCommandBuffer commandBuffer, Segment segment)
{
    (void)segment;
    VkMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    barrier.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    for (std::uint32_t i = 0; i < slowCount_; ++i) {
        // Each fill after the last one (and after the last frame's): no write-after-write hazard.
        vkCmdPipelineBarrier(commandBuffer, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1,
                             &barrier, 0, nullptr, 0, nullptr);
        vkCmdFillBuffer(commandBuffer, slowBuffer_, 0, VK_WHOLE_SIZE, 0x5A5A0000u + i);
    }
}

GpuWatchdog::Reading GpuWatchdog::read(std::uint32_t slot)
{
    Reading reading;
    slot %= std::max(slots_, 1u);
    if (pool_ == VK_NULL_HANDLE || !recorded_[slot]) {
        return reading;
    }
    recorded_[slot] = false;
    reading.scale = scales_[slot];
    const std::uint32_t both = beganMask_[slot] & endedMask_[slot];
    for (std::uint32_t s = 0; s < kSegmentCount; ++s) {
        if ((both & (1u << s)) == 0) {
            continue;
        }
        std::uint64_t values[4]{}; // begin, begin availability, end, end availability
        const VkResult result = vkGetQueryPoolResults(device_, pool_, (slot * kSegmentCount + s) * 2u, 2u,
                                                      sizeof(values), values, 2u * sizeof(std::uint64_t),
                                                      VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WITH_AVAILABILITY_BIT);
        if (result != VK_SUCCESS || values[1] == 0 || values[3] == 0) {
            continue;
        }
        const std::uint64_t begin = values[0] & validMask_;
        const std::uint64_t end = values[2] & validMask_;
        const std::uint64_t ticks = end >= begin ? end - begin : (validMask_ - begin) + end + 1u;
        reading.ms[s] = static_cast<double>(ticks) * periodNs_ * 1e-6;
        reading.written |= 1u << s;
    }
    reading.valid = (reading.written & (1u << kFrame)) != 0;
    return reading;
}

} // namespace ke
