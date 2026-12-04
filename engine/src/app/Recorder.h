#pragma once

// Capture tooling (--record, `record start|stop`): the presented frames of a fixed-step run piped to ffmpeg as
// raw video (H.264 High, yuv420p, CRF 16, preset slow), then the game's mix muxed in. Not a player feature.
//
// The renderer hands frames back asynchronously (IRenderBackend::takeRecordedFrames: a ring of staging
// buffers read once their frame's fence has signalled); a writer thread feeds ffmpeg's stdin so encoding never
// blocks the frame loop beyond a short bounded queue. The audio is the mixer's own capture
// (audio::Mixer::startCapture), pumped by the same fixed step as the frames, so N frames at F fps carry
// exactly N * 48000 / F samples.
//
// HDR10 recording (a 10-bit PQ / Rec.2020 encode of the HDR swapchain words) is not done yet: an HDR output
// refuses to record.

#include "render/Backend.h"

#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <deque>
#include <mutex>
#include <string>
#include <thread>

namespace ke {

class FrameRecorder {
public:
    FrameRecorder() = default;
    FrameRecorder(const FrameRecorder&) = delete;
    FrameRecorder& operator=(const FrameRecorder&) = delete;
    ~FrameRecorder();

    // Arms a recording to `output` (.mp4) at `fps`; ffmpeg starts with the first frame (its size).
    bool start(const std::string& output, int fps, std::string& error);
    bool recording() const { return armed_; }
    const std::string& output() const { return output_; }
    // The audio capture prefix for this recording (audio::Mixer::startCapture writes <prefix>_final.wav).
    std::string audioPrefix() const { return output_ + ".audio"; }
    // One presented frame; an empty one repeats the previous frame (the renderer skipped a present).
    void push(CapturedFrame&& frame);
    std::uint64_t frames() const { return frames_; }
    // Ends the video, muxes `audioWav` (if it exists) into the output and keeps it beside it as <output>.wav.
    bool finish(std::string& message);

private:
    void writer();

    bool armed_ = false;
    std::string output_;
    std::string videoPath_;
    int fps_ = 30;
    int width_ = 0;
    int height_ = 0;
    bool bgra_ = false;
    std::FILE* pipe_ = nullptr;
    std::uint64_t frames_ = 0;
    std::uint64_t repeated_ = 0;
    std::uint64_t dropped_ = 0;
    CapturedFrame last_;
    std::thread thread_;
    std::mutex mutex_;
    std::condition_variable changed_;
    std::deque<std::vector<std::uint8_t>> queue_;
    bool closing_ = false;
    bool writeFailed_ = false;
};

} // namespace ke
