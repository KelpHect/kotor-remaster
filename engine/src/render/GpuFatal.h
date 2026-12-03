#pragma once

#include "core/Log.h"

#include <SDL3/SDL.h>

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

[[noreturn]] inline void gpuFatal(int code, const std::string& what)
{
    logError(concat(code == kExitGpuDeviceLost ? "GPU device lost: " : "GPU wait timed out: ", what,
                    " (exit ", code, ")"));
    std::cout.flush();
    std::cerr.flush();
    std::_Exit(code);
}

} // namespace ke
