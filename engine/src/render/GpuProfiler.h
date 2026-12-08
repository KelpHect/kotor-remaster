#pragma once

// Per-pass GPU timestamps for the remaster frame (--perf-log [frames]).
//
// The frame is cut into consecutive intervals: beginFrame writes the first stamp, and every mark(label) writes one
// more, naming the work recorded since the previous stamp. A label used twice in a frame adds up. Results are read
// from completed frames only (after the slot's fence), so measuring never stalls the GPU. Every `interval` frames
// one log line gives each label's average in ms, the frame total and the CPU counters noted meanwhile:
//   perf gpu ms (avg of 120 frames, 1920x1080): relight-cascades 0.41 | gbuffer 0.62 | ... | total 9.80 (max 11.2)
// Off (the default), every call returns at once and nothing is recorded: the Classic frame never sees it.

#include <volk.h>

#include <array>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace ke {

class GpuProfiler {
public:
    bool initialize(VkDevice device, VkPhysicalDevice physicalDevice, std::uint32_t slots, std::uint32_t interval);
    void shutdown();
    bool active() const { return pool_ != VK_NULL_HANDLE; }

    // After the slot's fence was waited on: folds its stamps into the running sums (and logs every interval).
    void read(std::uint32_t slot);
    // The start of a frame's command buffer (outside rendering).
    void beginFrame(VkCommandBuffer commandBuffer, std::uint32_t slot, std::uint32_t width, std::uint32_t height);
    // The work recorded since the previous stamp was `label` (a string literal: only the pointer is kept).
    void mark(VkCommandBuffer commandBuffer, const char* label);
    // A CPU-side counter for this frame (culled batches, instances...): averaged per frame in the log line.
    void count(const char* label, double value);
    // The frame's last stamp was written: marks outside a profiled frame are ignored.
    void endFrame() { recording_ = false; }
    bool recording() const { return recording_; }
    // The most recent summary (for tests and the exit line): label -> average ms, then "total".
    const std::vector<std::pair<std::string, double>>& lastSummary() const { return lastSummary_; }
    // A measured window (the input script's `perf start` / `perf stop <label>`): start drops what was summed so far,
    // stop logs the window's per-pass averages and its GPU frame percentiles (p99, 1% low = mean of the slowest 1%).
    void startWindow();
    void stopWindow(const std::string& label);
    // CPU sections of the frame inside a window: cpuFrameStart at the top of the main loop (the time since the last
    // mark counts as "loop-tail"), cpuMark(label) after each section. Logged with the window.
    void cpuFrameStart();
    void cpuMark(const char* label);

private:
    static constexpr std::uint32_t kMaxSlots = 4;
    static constexpr std::uint32_t kMaxMarks = 64;

    struct Slot {
        std::array<const char*, kMaxMarks> labels{};
        std::uint32_t marks = 0;
        bool recorded = false;
        std::uint32_t width = 0;
        std::uint32_t height = 0;
    };

    void flush();

    VkDevice device_ = VK_NULL_HANDLE;
    VkQueryPool pool_ = VK_NULL_HANDLE;
    double periodNs_ = 1.0;
    std::uint32_t slots_ = 0;
    std::uint32_t slot_ = 0;
    std::uint32_t interval_ = 120;
    bool recording_ = false;
    std::array<Slot, kMaxSlots> slotData_{};
    // Running sums since the last log line, in first-seen order.
    std::vector<std::pair<std::string, double>> sums_;
    std::vector<std::pair<std::string, double>> counters_;
    std::vector<std::vector<std::pair<std::string, double>>> slotCounters_;
    std::uint32_t frames_ = 0;
    double totalMs_ = 0.0;
    double maxMs_ = 0.0;
    std::uint32_t width_ = 0;
    std::uint32_t height_ = 0;
    std::vector<std::pair<std::string, double>> lastSummary_;
    std::vector<double> frameTotals_; // per-frame GPU totals since the last flush
    std::uint32_t spikesLogged_ = 0;
    bool window_ = false;
    std::int64_t cpuLastNs_ = 0;
    std::uint32_t cpuFrames_ = 0;
    std::vector<std::pair<std::string, double>> cpuSums_;
};

// Frame-time percentiles of a sample: "avg A p50 B p99 C low1 D" (low1 = mean of the slowest 1 %, at least one frame).
std::string frameTimeStats(std::vector<double> ms);

// The process-wide profiler (the backend initialises it for --perf-log; the passes mark through it).
GpuProfiler& gpuProfiler();

} // namespace ke
