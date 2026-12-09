#pragma once

#include "core/Log.h"
#include "render/GpuSafety.h"

#include <SDL3/SDL.h>
#include <volk.h>

#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <string>

namespace ke {

// GPU failures the engine does not try to survive: a lost device or a GPU wait that never ends. The
// process logs what happened and exits at once with its own code, without touching the device again (no
// retries, no teardown on a lost device, where the FSR swapchain threads could block forever).
constexpr int kExitGpuDeviceLost = 70;
constexpr int kExitGpuTimeout = 71;

// Every fence, semaphore and acquire wait is bounded by this (5 s; KOTOR_GPU_TIMEOUT_MS overrides it for
// slow software devices such as lavapipe with GPU-assisted validation).
inline std::uint64_t gpuWaitTimeoutNs()
{
    static const std::uint64_t timeout = [] {
        const char* text = SDL_getenv("KOTOR_GPU_TIMEOUT_MS");
        const long long ms = text != nullptr ? std::atoll(text) : 0;
        return static_cast<std::uint64_t>(ms > 0 ? ms : 5000) * 1000000ull;
    }();
    return timeout;
}

// The features that were running are quarantined first (render/GpuSafety.h): the next start keeps them off
// until the user re-enables them, so the failure cannot repeat on its own.
[[noreturn]] inline void gpuFatal(int code, const std::string& what)
{
    logError(concat(code == kExitGpuDeviceLost ? "GPU device lost: " : "GPU wait timed out: ", what,
                    " (exit ", code, ")"));
    gpuSentinel().fatal(concat(code == kExitGpuDeviceLost ? "device lost: " : "GPU wait timed out: ", what));
    std::cout.flush();
    std::cerr.flush();
    std::_Exit(code);
}

// The queues the engine submits to (the backend registers them after device creation), for gpuIdle().
struct GpuIdleQueues {
    VkQueue graphics = VK_NULL_HANDLE;
    VkQueue present = VK_NULL_HANDLE;
};
inline GpuIdleQueues& gpuIdleQueues()
{
    static GpuIdleQueues queues;
    return queues;
}

// A lost device ends the process; so does a wait past the bound.
inline void gpuCheck(VkResult result, const char* what)
{
    if (result == VK_ERROR_DEVICE_LOST) {
        gpuFatal(kExitGpuDeviceLost, what);
    }
    if (result == VK_TIMEOUT) {
        gpuFatal(kExitGpuTimeout, concat(what, " (", gpuWaitTimeoutNs() / 1000000ull, " ms)"));
    }
}

// Everything submitted to `queue` so far has finished, waited for with the same bound as the frame fence
// (vkQueueWaitIdle has no timeout: a submission stuck on a semaphore that never signals would hang forever).
inline void gpuQueueIdle(VkDevice device, VkQueue queue, const char* what)
{
    if (device == VK_NULL_HANDLE || queue == VK_NULL_HANDLE) {
        return;
    }
    VkFenceCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
    VkFence fence = VK_NULL_HANDLE;
    if (vkCreateFence(device, &info, nullptr, &fence) != VK_SUCCESS) {
        gpuCheck(vkQueueWaitIdle(queue), what);
        return;
    }
    VkResult result = vkQueueSubmit(queue, 0, nullptr, fence); // signals once all earlier work is done
    if (result == VK_SUCCESS) {
        result = vkWaitForFences(device, 1, &fence, VK_TRUE, gpuWaitTimeoutNs());
    }
    gpuCheck(result, what); // ends the process on a lost device or a timeout (the fence is left to the OS)
    vkDestroyFence(device, fence, nullptr);
    if (result != VK_SUCCESS) {
        gpuCheck(vkQueueWaitIdle(queue), what);
    }
}

// The device is idle: the engine's queues first, each bounded (gpuQueueIdle), then vkDeviceWaitIdle for the
// queues the FSR frame generation swapchain owns (their presents were waited for before: quiesceFrameGen).
inline void gpuIdle(VkDevice device, const char* what)
{
    if (device == VK_NULL_HANDLE) {
        return;
    }
    const GpuIdleQueues& queues = gpuIdleQueues();
    gpuQueueIdle(device, queues.graphics, what);
    if (queues.present != queues.graphics) {
        gpuQueueIdle(device, queues.present, what);
    }
    gpuCheck(vkDeviceWaitIdle(device), what);
}

} // namespace ke
