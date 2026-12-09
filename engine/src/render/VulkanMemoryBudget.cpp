#include "render/VulkanMemoryBudget.h"

#include "core/Log.h"

#include <atomic>

namespace ke {

namespace {

std::atomic<bool> g_budgetExtension{false};
std::atomic<std::uint64_t> g_engineBytes{0};

} // namespace

void setVramBudgetExtension(bool enabled)
{
    g_budgetExtension = enabled;
}

VramBudget queryVramBudget(VkPhysicalDevice physicalDevice)
{
    VramBudget out;
    if (physicalDevice == VK_NULL_HANDLE) {
        return out;
    }
    VkPhysicalDeviceMemoryBudgetPropertiesEXT budget{};
    budget.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_BUDGET_PROPERTIES_EXT;
    VkPhysicalDeviceMemoryProperties2 properties{};
    properties.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2;
    const bool extension = g_budgetExtension.load() && vkGetPhysicalDeviceMemoryProperties2 != nullptr;
    if (extension) {
        properties.pNext = &budget;
        vkGetPhysicalDeviceMemoryProperties2(physicalDevice, &properties);
    } else {
        vkGetPhysicalDeviceMemoryProperties(physicalDevice, &properties.memoryProperties);
    }
    const VkPhysicalDeviceMemoryProperties& memory = properties.memoryProperties;
    for (std::uint32_t heap = 0; heap < memory.memoryHeapCount && heap < VK_MAX_MEMORY_HEAPS; ++heap) {
        if ((memory.memoryHeaps[heap].flags & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) == 0) {
            continue;
        }
        if (extension && budget.heapBudget[heap] > 0) {
            out.budget += budget.heapBudget[heap];
            out.usage += budget.heapUsage[heap];
        } else {
            out.budget += memory.memoryHeaps[heap].size;
        }
    }
    out.fromDriver = extension;
    if (!extension) {
        out.usage = g_engineBytes.load();
    }
    return out;
}

void noteVramAllocation(VkDeviceSize bytes)
{
    g_engineBytes += bytes;
}

void noteVramFree(VkDeviceSize bytes)
{
    std::uint64_t current = g_engineBytes.load();
    while (!g_engineBytes.compare_exchange_weak(current, current >= bytes ? current - bytes : 0u)) {
    }
}

bool vramAllows(VkPhysicalDevice physicalDevice, VkDeviceSize bytes, const char* what, double share)
{
    const VramBudget b = queryVramBudget(physicalDevice);
    if (b.budget == 0) {
        return true; // nothing known: the allocation itself reports a failure
    }
    const double limit = static_cast<double>(b.budget) * share;
    const double after = static_cast<double>(b.usage) + static_cast<double>(bytes);
    if (after <= limit) {
        return true;
    }
    constexpr double kMiB = 1024.0 * 1024.0;
    logWarn(concat("VRAM budget: ", what, " refused (", static_cast<std::uint64_t>(bytes / kMiB), " MiB more would use ",
                   static_cast<std::uint64_t>(after / kMiB), " of ", static_cast<std::uint64_t>(limit / kMiB),
                   " MiB allowed; budget ", static_cast<std::uint64_t>(b.budget / kMiB), " MiB, in use ",
                   static_cast<std::uint64_t>(b.usage / kMiB), " MiB",
                   b.fromDriver ? ", VK_EXT_memory_budget)" : ", heap size and the engine's own tally)"));
    return false;
}

bool storageRangeAllows(VkPhysicalDevice physicalDevice, VkDeviceSize bytes, const char* what)
{
    if (physicalDevice == VK_NULL_HANDLE) {
        return true;
    }
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice, &properties);
    const VkDeviceSize range = properties.limits.maxStorageBufferRange;
    if (bytes <= range) {
        return true;
    }
    logWarn(concat("Storage buffer range: ", what, " refused (", bytes, " bytes; the device binds at most ", range, ")"));
    return false;
}

} // namespace ke
