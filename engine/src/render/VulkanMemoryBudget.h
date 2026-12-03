#pragma once

#include <volk.h>

#include <cstdint>

namespace ke {

// Device-local memory (VRAM) the process may still take, for the remaster's large allocations (path tracer
// and ray tracing screen targets, high-resolution textures). With VK_EXT_memory_budget enabled on the device
// (VulkanBackend enables it whenever offered) the driver's own budget and this process's usage are read;
// without it the budget is the device-local heaps' size and the usage the bytes the engine itself recorded
// (noteVramAllocation / noteVramFree).
struct VramBudget {
    bool fromDriver = false;     // VK_EXT_memory_budget values (false: heap size and the engine's own tally)
    VkDeviceSize budget = 0;     // device-local heaps together
    VkDeviceSize usage = 0;
};

// Called once by the backend after vkCreateDevice: whether VK_EXT_memory_budget was enabled.
void setVramBudgetExtension(bool enabled);
VramBudget queryVramBudget(VkPhysicalDevice physicalDevice);

// The engine's own tally of its large allocations (used without the extension).
void noteVramAllocation(VkDeviceSize bytes);
void noteVramFree(VkDeviceSize bytes);

// True when `bytes` more fit: usage + bytes stays at or below `share` of the budget (the rest is the
// headroom for the swapchain, the driver, FSR's own resources and other applications). False (and one log
// line naming `what`) otherwise.
bool vramAllows(VkPhysicalDevice physicalDevice, VkDeviceSize bytes, const char* what, double share = 0.85);

// True when one storage buffer of `bytes` can be bound whole (VkPhysicalDeviceLimits::maxStorageBufferRange; a
// larger VK_WHOLE_SIZE binding is invalid and the shader's reads past the range are undefined). False (and one
// log line naming `what`) otherwise.
bool storageRangeAllows(VkPhysicalDevice physicalDevice, VkDeviceSize bytes, const char* what);

} // namespace ke
