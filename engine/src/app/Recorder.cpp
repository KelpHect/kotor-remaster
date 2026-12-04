#include "app/Recorder.h"

#include "core/Log.h"

#include <cstdlib>
#include <filesystem>
#include <sstream>
#include <system_error>

namespace ke {

namespace {

constexpr std::size_t kQueueFrames = 8; // bounded: the frame loop waits rather than growing RAM

std::string ffmpegExe()
{
#ifdef _WIN32
    char* custom = nullptr;
    std::size_t size = 0;
    std::string found;
    if (_dupenv_s(&custom, &size, "KOTOR_FFMPEG") == 0 && custom != nullptr) {
        found = custom;
    }
    std::free(custom);
#else
    const char* custom = std::getenv("KOTOR_FFMPEG");
    const std::string found = custom != nullptr ? custom : "";
#endif
    return found.empty() ? std::string("ffmpeg") : found;
}

std::string quoted(const std::string& path) { return "\"" + path + "\""; }

std::FILE* openPipe(const std::string& command)
{
#ifdef _WIN32
    // cmd.exe /c strips one pair of outer quotes: the whole line is wrapped once more.
    return _popen(("\"" + command + "\"").c_str(), "wb");
#else
    return popen(command.c_str(), "w");
#endif
}

int closePipe(std::FILE* pipe)
{
#ifdef _WIN32
    return _pclose(pipe);
#else
    return pclose(pipe);
#endif
}

int runCommand(const std::string& command)
{
#ifdef _WIN32
    return std::system(("\"" + command + "\"").c_str());
#else
    return std::system(command.c_str());
#endif
}

} // namespace

FrameRecorder::~FrameRecorder()
{
    if (armed_) {
        std::string message;
        finish(message);
    }
}

bool FrameRecorder::start(const std::string& output, int fps, std::string& error)
{
    if (armed_) {
        error = "a recording is already running (" + output_ + ")";
        return false;
    }
    if (output.empty() || fps <= 0) {
        error = "record needs an output file and a frame rate";
        return false;
    }
    std::error_code ec;
    const std::filesystem::path parent = std::filesystem::path(output).parent_path();
    if (!parent.empty()) {
        std::filesystem::create_directories(parent, ec);
    }
    output_ = output;
    videoPath_ = output + ".video.mp4";
    fps_ = fps;
    width_ = 0;
    height_ = 0;
    frames_ = 0;
    repeated_ = 0;
    dropped_ = 0;
    last_ = {};
    closing_ = false;
    writeFailed_ = false;
    armed_ = true;
    return true;
}

void FrameRecorder::push(CapturedFrame&& frame)
{
    if (!armed_ || writeFailed_) {
        return;
    }
    if (frame.rgba.empty() || (pipe_ != nullptr && (frame.width != width_ || frame.height != height_))) {
        // A skipped present, or a frame of another size (a resize mid-shot): the shot keeps its length.
        if (last_.rgba.empty()) {
            ++dropped_;
            return;
        }
        ++repeated_;
        frame = last_;
    }
    if (pipe_ == nullptr) {
        width_ = frame.width;
        height_ = frame.height;
        bgra_ = frame.bgra;
        // Even sizes for 4:2:0; BT.709 matrix and tags (sRGB-like transfer is what the swapchain holds).
        std::ostringstream line;
        line << quoted(ffmpegExe()) << " -hide_banner -loglevel error -y -f rawvideo -pix_fmt " << (bgra_ ? "bgra" : "rgba")
             << " -s " << width_ << "x" << height_ << " -framerate " << fps_ << " -i -"
             << " -vf \"crop=trunc(iw/2)*2:trunc(ih/2)*2,scale=out_color_matrix=bt709:flags=accurate_rnd+full_chroma_int\""
             << " -an -c:v libx264 -profile:v high -preset slow -crf 16 -pix_fmt yuv420p"
             << " -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv"
             << " -r " << fps_ << " " << quoted(videoPath_);
        const std::string command = line.str();
        pipe_ = openPipe(command);
        if (pipe_ == nullptr) {
            logError(concat("record: cannot start ffmpeg: ", command));
            writeFailed_ = true;
            return;
        }
        logInfo(concat("record: ", output_, " ", width_, "x", height_, " at ", fps_, " fps"));
        thread_ = std::thread([this]() { writer(); });
    }
    last_.width = frame.width;
    last_.height = frame.height;
    last_.bgra = frame.bgra;
    last_.rgba = frame.rgba;
    std::unique_lock lock(mutex_);
    changed_.wait(lock, [&]() { return queue_.size() < kQueueFrames || writeFailed_; });
    queue_.push_back(std::move(frame.rgba));
    ++frames_;
    changed_.notify_all();
}

void FrameRecorder::writer()
{
    for (;;) {
        std::vector<std::uint8_t> pixels;
        {
            std::unique_lock lock(mutex_);
            changed_.wait(lock, [&]() { return !queue_.empty() || closing_; });
            if (queue_.empty()) {
                return;
            }
            pixels = std::move(queue_.front());
            queue_.pop_front();
            changed_.notify_all();
        }
        if (!writeFailed_ && std::fwrite(pixels.data(), 1, pixels.size(), pipe_) != pixels.size()) {
            std::lock_guard lock(mutex_);
            writeFailed_ = true;
            changed_.notify_all();
        }
    }
}

bool FrameRecorder::finish(std::string& message)
{
    if (!armed_) {
        message = "no recording";
        return false;
    }
    armed_ = false;
    {
        std::lock_guard lock(mutex_);
        closing_ = true;
        changed_.notify_all();
    }
    if (thread_.joinable()) {
        thread_.join();
    }
    int encoded = -1;
    if (pipe_ != nullptr) {
        encoded = closePipe(pipe_);
        pipe_ = nullptr;
    }
    queue_.clear();
    last_ = {};
    std::error_code ec;
    if (encoded != 0 || writeFailed_ || !std::filesystem::exists(videoPath_, ec)) {
        message = concat("record: encoding failed for ", output_, " (ffmpeg exit ", encoded, ", ", frames_, " frames)");
        return false;
    }
    // The mixer's capture streams: keep the final mix as <output>.wav, drop the per-bus ones.
    const std::string prefix = audioPrefix();
    const std::string wav = output_ + ".wav";
    bool audio = false;
    for (const char* bus : {"music", "ambient", "effects", "voice", "movie", "reverb", "final"}) {
        const std::string file = prefix + "_" + bus + ".wav";
        if (std::string(bus) == "final" && std::filesystem::exists(file, ec)) {
            std::filesystem::remove(wav, ec);
            std::filesystem::rename(file, wav, ec);
            audio = !ec;
        } else {
            std::filesystem::remove(file, ec);
        }
    }
    std::filesystem::remove(output_, ec);
    int muxed = 0;
    if (audio) {
        std::ostringstream line;
        line << quoted(ffmpegExe()) << " -hide_banner -loglevel error -y -i " << quoted(videoPath_) << " -i " << quoted(wav)
             << " -map 0:v:0 -map 1:a:0 -c:v copy -c:a aac -b:a 256k -movflags +faststart " << quoted(output_);
        muxed = runCommand(line.str());
        if (muxed == 0) {
            std::filesystem::remove(videoPath_, ec); // kept for a retry when the mux failed
        }
    } else {
        std::filesystem::rename(videoPath_, output_, ec);
        muxed = ec ? 1 : 0;
    }
    message = concat("record: ", output_, " ", frames_, " frames at ", fps_, " fps (", repeated_, " repeated, ",
                     dropped_, " dropped before the first), audio ", audio ? wav : std::string("none"),
                     muxed == 0 ? "" : " (MUX FAILED)");
    return muxed == 0;
}

} // namespace ke
