#include "render/GpuProfiler.h"

#include "core/Log.h"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstring>

namespace ke {

namespace {

void addTo(std::vector<std::pair<std::string, double>>& sums, const char* label, double value)
{
    for (auto& [name, sum] : sums) {
        if (name == label) {
            sum += value;
            return;
        }
    }
    sums.emplace_back(label, value);
}

std::string fixed(double value, int digits)
{
    char text[32];
    std::snprintf(text, sizeof(text), "%.*f", digits, value);
    return text;
}

} // namespace

GpuProfiler& gpuProfiler()
{
    static GpuProfiler profiler;
    return profiler;
}

bool GpuProfiler::initialize(VkDevice device, VkPhysicalDevice physicalDevice, std::uint32_t slots,
                             std::uint32_t interval)
{
    shutdown();
    VkPhysicalDeviceProperties properties{};
    vkGetPhysicalDeviceProperties(physicalDevice, &properties);
    if (properties.limits.timestampComputeAndGraphics != VK_TRUE || properties.limits.timestampPeriod <= 0.0f) {
        logWarn("--perf-log: the device has no graphics/compute timestamps; no per-pass times");
        return false;
    }
    device_ = device;
    periodNs_ = properties.limits.timestampPeriod;
    slots_ = std::min(slots, kMaxSlots);
    interval_ = std::max(interval, 1u);
    VkQueryPoolCreateInfo info{};
    info.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
    info.queryType = VK_QUERY_TYPE_TIMESTAMP;
    info.queryCount = kMaxMarks * slots_;
    if (vkCreateQueryPool(device_, &info, nullptr, &pool_) != VK_SUCCESS) {
        pool_ = VK_NULL_HANDLE;
        logWarn("--perf-log: no timestamp query pool; no per-pass times");
        return false;
    }
    slotData_ = {};
    slotCounters_.assign(slots_, {});
    logInfo(concat("--perf-log: per-pass GPU times, one summary every ", interval_, " frames"));
    return true;
}

void GpuProfiler::shutdown()
{
    if (pool_ != VK_NULL_HANDLE) {
        if (frames_ > 0) {
            flush();
        }
        vkDestroyQueryPool(device_, pool_, nullptr);
    }
    pool_ = VK_NULL_HANDLE;
    device_ = VK_NULL_HANDLE;
    recording_ = false;
    sums_.clear();
    counters_.clear();
    frames_ = 0;
    totalMs_ = 0.0;
    maxMs_ = 0.0;
}

void GpuProfiler::read(std::uint32_t slot)
{
    if (pool_ == VK_NULL_HANDLE || slot >= slots_ || !slotData_[slot].recorded) {
        return;
    }
    Slot& data = slotData_[slot];
    data.recorded = false;
    if (data.marks < 2u) {
        return;
    }
    std::array<std::uint64_t, kMaxMarks> values{};
    if (vkGetQueryPoolResults(device_, pool_, slot * kMaxMarks, data.marks, sizeof(std::uint64_t) * data.marks,
                              values.data(), sizeof(std::uint64_t), VK_QUERY_RESULT_64_BIT)
        != VK_SUCCESS) {
        return;
    }
    const double toMs = periodNs_ * 1.0e-6;
    for (std::uint32_t i = 1; i < data.marks; ++i) {
        const double ms = values[i] >= values[i - 1] ? static_cast<double>(values[i] - values[i - 1]) * toMs : 0.0;
        addTo(sums_, data.labels[i], ms);
    }
    const double total = static_cast<double>(values[data.marks - 1u] - values[0]) * toMs;
    // A spike (half again the window's running average, after 30 frames): its passes, for the 1 % lows. At most 12
    // lines a window.
    if (frames_ >= 30u && total > 1.5 * totalMs_ / static_cast<double>(frames_) && spikesLogged_ < 12u) {
        ++spikesLogged_;
        std::string line = concat("perf spike ", fixed(total, 2), " ms (avg ", fixed(totalMs_ / static_cast<double>(frames_), 2), "):");
        for (std::uint32_t i = 1; i < data.marks; ++i) {
            const double ms = values[i] >= values[i - 1] ? static_cast<double>(values[i] - values[i - 1]) * toMs : 0.0;
            if (ms >= 0.3) {
                line += concat(" ", data.labels[i], " ", fixed(ms, 2));
            }
        }
        for (const auto& [name, value] : slotCounters_[slot]) {
            line += concat(" | ", name, " ", fixed(value, 0));
        }
        logInfo(line);
    }
    totalMs_ += total;
    maxMs_ = std::max(maxMs_, total);
    frameTotals_.push_back(total);
    for (const auto& [name, value] : slotCounters_[slot]) {
        addTo(counters_, name.c_str(), value);
    }
    slotCounters_[slot].clear();
    width_ = data.width;
    height_ = data.height;
    if (++frames_ >= interval_) {
        flush();
    }
}

void GpuProfiler::flush()
{
    const double n = static_cast<double>(frames_);
    std::string line = concat("perf gpu ms (avg of ", frames_, " frames, ", width_, "x", height_, "):");
    lastSummary_.clear();
    for (const auto& [name, sum] : sums_) {
        line += concat(" ", name, " ", fixed(sum / n, 3), " |");
        lastSummary_.emplace_back(name, sum / n);
    }
    line += concat(" total ", fixed(totalMs_ / n, 3), " (max ", fixed(maxMs_, 2), "; ", frameTimeStats(frameTotals_), ")");
    lastSummary_.emplace_back("total", totalMs_ / n);
    if (!counters_.empty()) {
        line += " | per frame:";
        for (const auto& [name, sum] : counters_) {
            line += concat(" ", name, " ", fixed(sum / n, 1));
        }
    }
    logInfo(line);
    sums_.clear();
    counters_.clear();
    frameTotals_.clear();
    frames_ = 0;
    totalMs_ = 0.0;
    maxMs_ = 0.0;
}

namespace {
std::int64_t steadyNs()
{
    return std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch())
        .count();
}
} // namespace

void GpuProfiler::cpuFrameStart()
{
    if (!window_) {
        return;
    }
    if (cpuLastNs_ != 0) {
        cpuMark("loop-tail");
    }
    cpuLastNs_ = steadyNs();
    ++cpuFrames_;
}

void GpuProfiler::cpuMark(const char* label)
{
    if (!window_ || cpuLastNs_ == 0) {
        return;
    }
    const std::int64_t now = steadyNs();
    addTo(cpuSums_, label, static_cast<double>(now - cpuLastNs_) * 1.0e-6);
    cpuLastNs_ = now;
}

void GpuProfiler::startWindow()
{
    window_ = true;
    cpuLastNs_ = 0;
    cpuFrames_ = 0;
    cpuSums_.clear();
    sums_.clear();
    counters_.clear();
    frameTotals_.clear();
    frames_ = 0;
    totalMs_ = 0.0;
    maxMs_ = 0.0;
    spikesLogged_ = 0;
}

void GpuProfiler::stopWindow(const std::string& label)
{
    window_ = false;
    if (cpuFrames_ > 0) {
        std::string line = concat("perf cpu ms '", label, "' (avg of ", cpuFrames_, " frames):");
        for (const auto& [name, sum] : cpuSums_) {
            line += concat(" ", name, " ", fixed(sum / static_cast<double>(cpuFrames_), 3), " |");
        }
        logInfo(line);
    }
    if (pool_ == VK_NULL_HANDLE || frames_ == 0) {
        return;
    }
    logInfo(concat("perf window '", label, "':"));
    flush();
}

std::string frameTimeStats(std::vector<double> ms)
{
    if (ms.empty()) {
        return "no frames";
    }
    std::sort(ms.begin(), ms.end());
    double total = 0.0;
    for (double value : ms) {
        total += value;
    }
    const std::size_t worst = std::max<std::size_t>(1u, ms.size() / 100u);
    double worstTotal = 0.0;
    for (std::size_t i = ms.size() - worst; i < ms.size(); ++i) {
        worstTotal += ms[i];
    }
    const auto at = [&](double q) { return ms[std::min(ms.size() - 1u, static_cast<std::size_t>(q * static_cast<double>(ms.size())))]; };
    return concat("avg ", fixed(total / static_cast<double>(ms.size()), 2), " p50 ", fixed(at(0.5), 2), " p99 ",
                  fixed(at(0.99), 2), " low1 ", fixed(worstTotal / static_cast<double>(worst), 2), " n ", ms.size());
}

void GpuProfiler::beginFrame(VkCommandBuffer commandBuffer, std::uint32_t slot, std::uint32_t width,
                             std::uint32_t height)
{
    if (pool_ == VK_NULL_HANDLE || slot >= slots_) {
        recording_ = false;
        return;
    }
    slot_ = slot;
    Slot& data = slotData_[slot];
    data.marks = 0;
    data.recorded = false;
    data.width = width;
    data.height = height;
    slotCounters_[slot].clear(); // read() folded the last frame of this slot in already
    vkCmdResetQueryPool(commandBuffer, pool_, slot * kMaxMarks, kMaxMarks);
    recording_ = true;
    mark(commandBuffer, "start");
}

void GpuProfiler::mark(VkCommandBuffer commandBuffer, const char* label)
{
    if (!recording_) {
        return;
    }
    Slot& data = slotData_[slot_];
    if (data.marks >= kMaxMarks) {
        return;
    }
    vkCmdWriteTimestamp(commandBuffer, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, pool_, slot_ * kMaxMarks + data.marks);
    data.labels[data.marks++] = label;
    data.recorded = true;
}

void GpuProfiler::count(const char* label, double value)
{
    if (!recording_) {
        return;
    }
    // Counted while the frame records: read() folds them in with the frame's stamps.
    addTo(slotCounters_[slot_], label, value);
}

} // namespace ke
