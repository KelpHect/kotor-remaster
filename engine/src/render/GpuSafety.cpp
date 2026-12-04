#include "render/GpuSafety.h"

#include "core/Log.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <system_error>

#ifdef _WIN32
#include <io.h>
#include <process.h>
#else
#include <unistd.h>
#endif

namespace ke {

// getenv without the MSVC deprecation (the engine builds with warnings as errors).
std::string gpuSafetyEnv(const char* name)
{
#ifdef _WIN32
    char* value = nullptr;
    std::size_t length = 0;
    if (_dupenv_s(&value, &length, name) != 0 || value == nullptr) {
        return {};
    }
    std::string out(value);
    std::free(value);
    return out;
#else
    const char* value = std::getenv(name);
    return value != nullptr ? std::string(value) : std::string();
#endif
}

// ---- feature groups ------------------------------------------------------------------------------------

namespace {

constexpr std::array<const char*, kGpuFeatureCount> kFeatureNames = {
    "remaster", "rt_shadows", "rt_ao", "rt_gi", "rt_reflections", "rt_emissive", "pt", "rt_caustics",
    "shadow_maps", "ao", "bloom", "frame_generation", "fsr", "hdr", "hires_textures"};

} // namespace

const char* gpuFeatureName(GpuFeature feature)
{
    for (std::uint32_t i = 0; i < kGpuFeatureCount; ++i) {
        if (feature == (1u << i)) {
            return kFeatureNames[i];
        }
    }
    return "unknown";
}

bool parseGpuFeature(const std::string& name, GpuFeature& out)
{
    for (std::uint32_t i = 0; i < kGpuFeatureCount; ++i) {
        if (name == kFeatureNames[i]) {
            out = static_cast<GpuFeature>(1u << i);
            return true;
        }
    }
    return false;
}

std::string gpuFeatureList(std::uint32_t features)
{
    std::string out;
    for (std::uint32_t i = 0; i < kGpuFeatureCount; ++i) {
        if ((features & (1u << i)) != 0) {
            if (!out.empty()) {
                out += ',';
            }
            out += kFeatureNames[i];
        }
    }
    return out;
}

std::uint32_t parseGpuFeatureList(const std::string& text)
{
    std::uint32_t features = 0;
    std::size_t start = 0;
    while (start <= text.size()) {
        std::size_t end = text.find(',', start);
        if (end == std::string::npos) {
            end = text.size();
        }
        std::string name = text.substr(start, end - start);
        while (!name.empty() && (name.back() == ' ' || name.back() == '\r')) {
            name.pop_back();
        }
        while (!name.empty() && name.front() == ' ') {
            name.erase(name.begin());
        }
        GpuFeature feature{};
        if (parseGpuFeature(name, feature)) {
            features |= feature;
        }
        start = end + 1;
    }
    return features;
}

std::uint32_t gpuFeaturesOf(const RemasterSettings& settings)
{
    std::uint32_t features = settings.hiresTextures.empty() ? 0u : static_cast<std::uint32_t>(kGpuHiresTextures);
    if (!settings.enabled) {
        return features;
    }
    const RayTracingSettings& rt = settings.rayTracing;
    features |= kGpuRemasterFrame;
    features |= rt.shadows ? kGpuRtShadows : 0u;
    features |= rt.ao ? kGpuRtAo : 0u;
    features |= rt.gi ? kGpuRtGi : 0u;
    features |= rt.reflections ? kGpuRtReflections : 0u;
    features |= rt.emissive ? kGpuRtEmissive : 0u;
    features |= rt.pathTracing ? kGpuPathTracing : 0u;
    features |= rt.caustics ? kGpuCaustics : 0u;
    features |= rt.shadowMaps ? kGpuShadowMaps : 0u;
    features |= settings.ao ? kGpuPostAo : 0u;
    features |= settings.bloom || settings.tonemap ? kGpuBloom : 0u;
    features |= settings.frameGeneration ? kGpuFrameGen : 0u;
    features |= settings.upscaler == RemasterUpscaler::Fsr ? kGpuFsr : 0u;
    features |= settings.hdr != RemasterHdr::Off ? kGpuHdr : 0u;
    return features;
}

void disableGpuFeatures(RemasterSettings& settings, std::uint32_t features)
{
    RayTracingSettings& rt = settings.rayTracing;
    if ((features & kGpuRemasterFrame) != 0) {
        settings.enabled = false;
        // Nothing that needs the frame stays asked for (the Classic frame ignores them, but the log and the
        // options panel must not show them as on).
        features |= kGpuRayTracingFeatures | kGpuPostAo | kGpuBloom | kGpuFrameGen | kGpuFsr | kGpuHdr;
    }
    if ((features & kGpuRtShadows) != 0) {
        rt.shadows = false;
        rt.softShadows = false;
    }
    if ((features & kGpuRtAo) != 0) {
        rt.ao = false;
    }
    if ((features & kGpuRtGi) != 0) {
        rt.gi = false;
    }
    if ((features & kGpuRtReflections) != 0) {
        rt.reflections = false;
    }
    if ((features & kGpuRtEmissive) != 0) {
        rt.emissive = false;
    }
    if ((features & kGpuPathTracing) != 0) {
        rt.pathTracing = false;
        rt.ptReference = false;
    }
    if ((features & kGpuCaustics) != 0) {
        rt.caustics = false;
    }
    if ((features & kGpuShadowMaps) != 0) {
        rt.shadowMaps = false;
    }
    if ((features & kGpuPostAo) != 0) {
        settings.ao = false;
    }
    if ((features & kGpuBloom) != 0) {
        settings.bloom = false;
        settings.tonemap = false;
    }
    if ((features & kGpuFrameGen) != 0) {
        settings.frameGeneration = false;
    }
    if ((features & kGpuFsr) != 0) {
        settings.upscaler = RemasterUpscaler::Bilinear;
    }
    if ((features & kGpuHdr) != 0) {
        settings.hdr = RemasterHdr::Off;
        settings.hdrCalibrate = false;
    }
    if ((features & kGpuHiresTextures) != 0) {
        settings.hiresTextures.clear();
    }
}

// ---- crash sentinel ----------------------------------------------------------------------------------------

namespace {

constexpr const char* kMarkerName = "gpu_session.marker";
constexpr const char* kQuarantineName = "gpu_safe_mode.ini";

int currentPid()
{
#ifdef _WIN32
    return _getpid();
#else
    return static_cast<int>(getpid());
#endif
}

// Writes `text` to `path` and pushes it to the disk before returning (a hard reset or a power loss right after
// still leaves the file): the marker exists for exactly that case.
bool writeDurable(const std::filesystem::path& path, const std::string& text)
{
#ifdef _WIN32
    std::FILE* file = nullptr;
    if (_wfopen_s(&file, path.c_str(), L"wb") != 0) {
        file = nullptr;
    }
#else
    std::FILE* file = std::fopen(path.c_str(), "wb");
#endif
    if (file == nullptr) {
        return false;
    }
    const bool written = std::fwrite(text.data(), 1, text.size(), file) == text.size();
    bool flushed = std::fflush(file) == 0;
#ifdef _WIN32
    flushed = flushed && _commit(_fileno(file)) == 0;
#else
    flushed = flushed && fsync(fileno(file)) == 0;
#endif
    const bool closed = std::fclose(file) == 0;
    return written && flushed && closed;
}

bool readLines(const std::filesystem::path& path, std::vector<std::string>& lines)
{
    std::ifstream file(path, std::ios::binary);
    if (!file) {
        return false;
    }
    std::string line;
    while (std::getline(file, line)) {
        while (!line.empty() && (line.back() == '\r' || line.back() == '\n')) {
            line.pop_back();
        }
        lines.push_back(line);
    }
    return true;
}

std::string valueOf(const std::vector<std::string>& lines, const char* key)
{
    const std::size_t length = std::strlen(key);
    for (const std::string& line : lines) {
        if (line.size() > length && line.compare(0, length, key) == 0 && line[length] == '=') {
            return line.substr(length + 1);
        }
    }
    return {};
}

bool sentinelDisabled()
{
    const std::string text = gpuSafetyEnv("KOTOR_GPU_SENTINEL");
    return !text.empty() && text[0] == '0';
}

} // namespace

GpuSentinel& gpuSentinel()
{
    static GpuSentinel sentinel;
    return sentinel;
}

void GpuSentinel::setDirectory(const std::filesystem::path& directory)
{
    std::lock_guard lock(mutex_);
    directory_ = sentinelDisabled() ? std::filesystem::path() : directory;
}

std::filesystem::path GpuSentinel::markerPath() const
{
    std::lock_guard lock(mutex_);
    return directory_.empty() ? std::filesystem::path() : directory_ / kMarkerName;
}

std::filesystem::path GpuSentinel::quarantinePath() const
{
    std::lock_guard lock(mutex_);
    return directory_.empty() ? std::filesystem::path() : directory_ / kQuarantineName;
}

bool GpuSentinel::readQuarantine()
{
    std::vector<std::string> lines;
    if (directory_.empty() || !readLines(directory_ / kQuarantineName, lines)) {
        return false;
    }
    quarantined_ = parseGpuFeatureList(valueOf(lines, "disabled"));
    reasons_.clear();
    for (const std::string& line : lines) {
        if (line.rfind("reason=", 0) == 0) {
            reasons_.push_back(line.substr(7));
        }
    }
    return true;
}

void GpuSentinel::writeQuarantine()
{
    if (directory_.empty()) {
        return;
    }
    const std::filesystem::path path = directory_ / kQuarantineName;
    if (quarantined_ == 0) {
        std::error_code ignored;
        std::filesystem::remove(path, ignored);
        return;
    }
    std::ostringstream text;
    text << "# KotOR remaster safe mode: these GPU features stay off after a GPU failure until you re-enable them.\n"
         << "# Re-enable: start the game once with --remaster-reset-safe-mode (or delete this file).\n"
         << "disabled=" << gpuFeatureList(quarantined_) << "\n";
    // The newest reasons (a long history helps nobody).
    const std::size_t first = reasons_.size() > 16 ? reasons_.size() - 16 : 0;
    for (std::size_t i = first; i < reasons_.size(); ++i) {
        text << "reason=" << reasons_[i] << "\n";
    }
    std::error_code ignored;
    std::filesystem::create_directories(directory_, ignored);
    if (!writeDurable(path, text.str())) {
        logError(concat("GPU safety: could not write ", path.string()));
    }
}

void GpuSentinel::writeMarker()
{
    std::ostringstream text;
    text << "# KotOR remaster: GPU features running now. This file is left behind only when a run did not finish;\n"
         << "# the next start then runs in safe mode with these features off.\n"
         << "pid=" << currentPid() << "\n"
         << "phase=" << phase_ << "\n"
         << "features=" << gpuFeatureList(armed_) << "\n";
    std::error_code ignored;
    std::filesystem::create_directories(directory_, ignored);
    const std::filesystem::path path = directory_ / kMarkerName;
    if (writeDurable(path, text.str())) {
        markerWritten_ = true;
    } else {
        logError(concat("GPU safety: could not write the crash marker ", path.string()));
    }
}

void GpuSentinel::removeMarker()
{
    if (!markerWritten_ || directory_.empty()) {
        markerWritten_ = false;
        return;
    }
    std::error_code ignored;
    std::filesystem::remove(directory_ / kMarkerName, ignored);
    markerWritten_ = false;
}

GpuSafetyStartup GpuSentinel::startup(RemasterSettings& settings, bool reset)
{
    std::lock_guard lock(mutex_);
    GpuSafetyStartup result;
    if (directory_.empty()) {
        return result;
    }
    const std::filesystem::path marker = directory_ / kMarkerName;
    readQuarantine();
    if (reset) {
        std::error_code ignored;
        std::filesystem::remove(marker, ignored);
        std::filesystem::remove(directory_ / kQuarantineName, ignored);
        if (quarantined_ != 0) {
            logInfo(concat("GPU safety: safe mode reset (--remaster-reset-safe-mode); re-enabled: ",
                           gpuFeatureList(quarantined_)));
        } else {
            logInfo("GPU safety: safe mode reset (--remaster-reset-safe-mode); nothing was disabled");
        }
        quarantined_ = 0;
        reasons_.clear();
    }

    std::vector<std::string> lines;
    std::error_code exists;
    if (std::filesystem::exists(marker, exists) && readLines(marker, lines)) {
        // A run that never finished: the device was lost, the GPU hung, the machine was reset or lost power.
        std::uint32_t crashed = parseGpuFeatureList(valueOf(lines, "features"));
        if (crashed == 0) {
            crashed = gpuFeaturesOf(settings) | kGpuRemasterFrame; // unreadable marker: assume what is asked
        }
        const std::string phase = valueOf(lines, "phase");
        const std::string pid = valueOf(lines, "pid");
        quarantined_ |= crashed;
        reasons_.push_back(concat("the run (pid ", pid.empty() ? std::string("?") : pid, ") did not finish while ",
                                  gpuFeatureList(crashed), " ran (", phase.empty() ? std::string("unknown") : phase,
                                  ")"));
        writeQuarantine();
        std::error_code ignored;
        std::filesystem::remove(marker, ignored);
        result.safeMode = true;
        logError(concat("GPU safety: SAFE MODE. The last run did not finish while these GPU features were on: ",
                        gpuFeatureList(crashed), " (", phase, "). This run is Classic; they stay off until "
                        "re-enabled with --remaster-reset-safe-mode"));
    }

    const std::uint32_t asked = gpuFeaturesOf(settings);
    result.quarantined = quarantined_;
    if (result.safeMode) {
        result.refused = asked;
        disableGpuFeatures(settings, asked | kGpuRemasterFrame);
        result.notice = concat("Safe mode: the last run stopped while these GPU features were on: ",
                               gpuFeatureList(quarantined_), ". This run uses Classic rendering and they stay off. "
                               "To re-enable them, start once with --remaster-reset-safe-mode.");
    } else if ((asked & quarantined_) != 0) {
        result.refused = asked & quarantined_;
        disableGpuFeatures(settings, result.refused);
        result.notice = concat("GPU features off after an earlier GPU failure: ", gpuFeatureList(result.refused),
                               ". Start once with --remaster-reset-safe-mode to re-enable them.");
        logWarn(concat("GPU safety: quarantined features refused: ", gpuFeatureList(result.refused),
                       " (", quarantinePath().string(), "; --remaster-reset-safe-mode re-enables them)"));
        for (const std::string& reason : reasons_) {
            logInfo(concat("GPU safety: quarantine reason: ", reason));
        }
    } else if (quarantined_ != 0) {
        logInfo(concat("GPU safety: quarantined (not asked for this run): ", gpuFeatureList(quarantined_)));
    }
    return result;
}

void GpuSentinel::arm(std::uint32_t features, const std::string& phase)
{
    std::lock_guard lock(mutex_);
    armed_ = features;
    phase_ = phase;
    framesSinceArm_ = 0;
    if (directory_.empty()) {
        return;
    }
    if (features == 0) {
        removeMarker();
        return;
    }
    writeMarker();
    logInfo(concat("GPU safety: crash marker armed (", phase, "): ", gpuFeatureList(features)));
}

void GpuSentinel::frameCompleted()
{
    std::lock_guard lock(mutex_);
    if (!markerWritten_) {
        return;
    }
    if (++framesSinceArm_ >= kClearAfterFrames) {
        removeMarker();
        logInfo(concat("GPU safety: ", kClearAfterFrames, " frames completed (", phase_, "); crash marker cleared"));
    }
}

void GpuSentinel::clear()
{
    std::lock_guard lock(mutex_);
    removeMarker();
    armed_ = 0;
}

void GpuSentinel::quarantine(std::uint32_t features, const std::string& reason)
{
    std::lock_guard lock(mutex_);
    if (features == 0) {
        return;
    }
    quarantined_ |= features;
    armed_ &= ~features;
    reasons_.push_back(reason);
    writeQuarantine();
    if (markerWritten_) {
        writeMarker(); // the marker names only what still runs
    }
    logWarn(concat("GPU safety: quarantined ", gpuFeatureList(features), ": ", reason,
                   " (--remaster-reset-safe-mode re-enables)"));
}

void GpuSentinel::fatal(const std::string& reason)
{
    // Called on the way out of a fatal GPU error, maybe from a thread that already holds the lock (then the
    // recursive mutex lets it in) or while another thread does (then it goes on without: the process ends).
    std::unique_lock lock(mutex_, std::try_to_lock);
    try {
        if (armed_ == 0 || directory_.empty()) {
            return;
        }
        quarantined_ |= armed_;
        reasons_.push_back(concat("fatal GPU error while ", gpuFeatureList(armed_), " ran: ", reason));
        writeQuarantine();
        // The marker stays: it is the record of the run that did not finish.
    } catch (...) {
    }
}

// ---- driver blocklist -------------------------------------------------------------------------------------

namespace {

// Known-bad (vendor, driver, feature) combinations. Empty until a driver bug is proven; each entry names the
// evidence in its reason.
constexpr std::array<GpuBlockEntry, 0> kGpuBlocklist{};

} // namespace

std::uint32_t gpuBlockedFeatures(const GpuDeviceIdentity& device, std::span<const GpuBlockEntry> table,
                                 std::vector<std::string>& log)
{
    std::uint32_t blocked = 0;
    for (const GpuBlockEntry& entry : table) {
        if (entry.vendorId != device.vendorId || (entry.deviceId != 0 && entry.deviceId != device.deviceId)
            || (entry.driverId != 0 && entry.driverId != device.driverId)
            || device.driverVersion < entry.minDriverVersion || device.driverVersion > entry.maxDriverVersion) {
            continue;
        }
        blocked |= entry.features;
        log.push_back(concat("GPU blocklist: ", gpuFeatureList(entry.features), " refused on ", device.deviceName,
                             " (vendor 0x", std::hex, device.vendorId, std::dec, ", driver ", device.driverInfo,
                             " / ", device.driverVersion, "): ", entry.reason));
    }
    return blocked;
}

std::uint32_t gpuBlockedFeatures(const GpuDeviceIdentity& device, std::vector<std::string>& log)
{
    std::vector<GpuBlockEntry> table(kGpuBlocklist.begin(), kGpuBlocklist.end());
    // Tests: KOTOR_GPU_BLOCKLIST_TEST="<vendor hex>:<feature>[,<feature>...]" blocks those features on any driver
    // of that vendor.
    if (const std::string text = gpuSafetyEnv("KOTOR_GPU_BLOCKLIST_TEST"); !text.empty()) {
        const std::size_t colon = text.find(':');
        if (colon != std::string::npos) {
            GpuBlockEntry entry;
            entry.vendorId = static_cast<std::uint32_t>(std::strtoul(text.substr(0, colon).c_str(), nullptr, 16));
            entry.features = parseGpuFeatureList(text.substr(colon + 1));
            entry.reason = "test entry (KOTOR_GPU_BLOCKLIST_TEST)";
            table.push_back(entry);
        }
    }
    return gpuBlockedFeatures(device, table, log);
}

// ---- SHA-256 (FIPS 180-4) -------------------------------------------------------------------------------

namespace {

constexpr std::array<std::uint32_t, 64> kSha256K = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};

inline std::uint32_t rotr(std::uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }

void sha256Block(std::array<std::uint32_t, 8>& h, const std::uint8_t* block)
{
    std::uint32_t w[64];
    for (int i = 0; i < 16; ++i) {
        w[i] = (static_cast<std::uint32_t>(block[i * 4]) << 24) | (static_cast<std::uint32_t>(block[i * 4 + 1]) << 16)
            | (static_cast<std::uint32_t>(block[i * 4 + 2]) << 8) | static_cast<std::uint32_t>(block[i * 4 + 3]);
    }
    for (int i = 16; i < 64; ++i) {
        const std::uint32_t s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
        const std::uint32_t s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    std::uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
    for (int i = 0; i < 64; ++i) {
        const std::uint32_t s1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
        const std::uint32_t ch = (e & f) ^ (~e & g);
        const std::uint32_t t1 = hh + s1 + ch + kSha256K[static_cast<std::size_t>(i)] + w[i];
        const std::uint32_t s0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
        const std::uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        const std::uint32_t t2 = s0 + maj;
        hh = g;
        g = f;
        f = e;
        e = d + t1;
        d = c;
        c = b;
        b = a;
        a = t1 + t2;
    }
    h[0] += a;
    h[1] += b;
    h[2] += c;
    h[3] += d;
    h[4] += e;
    h[5] += f;
    h[6] += g;
    h[7] += hh;
}

} // namespace

Sha256 sha256(const void* data, std::size_t bytes)
{
    std::array<std::uint32_t, 8> h = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                      0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    const auto* in = static_cast<const std::uint8_t*>(data);
    std::size_t full = bytes / 64;
    for (std::size_t i = 0; i < full; ++i) {
        sha256Block(h, in + i * 64);
    }
    std::uint8_t tail[128]{};
    const std::size_t rest = bytes - full * 64;
    if (rest > 0) {
        std::memcpy(tail, in + full * 64, rest);
    }
    tail[rest] = 0x80;
    const std::size_t tailBlocks = rest + 1 + 8 <= 64 ? 1 : 2;
    const std::uint64_t bits = static_cast<std::uint64_t>(bytes) * 8u;
    for (int i = 0; i < 8; ++i) {
        tail[tailBlocks * 64 - 1 - static_cast<std::size_t>(i)] = static_cast<std::uint8_t>(bits >> (i * 8));
    }
    for (std::size_t i = 0; i < tailBlocks; ++i) {
        sha256Block(h, tail + i * 64);
    }
    Sha256 digest{};
    for (std::size_t i = 0; i < 8; ++i) {
        digest[i * 4] = static_cast<std::uint8_t>(h[i] >> 24);
        digest[i * 4 + 1] = static_cast<std::uint8_t>(h[i] >> 16);
        digest[i * 4 + 2] = static_cast<std::uint8_t>(h[i] >> 8);
        digest[i * 4 + 3] = static_cast<std::uint8_t>(h[i]);
    }
    return digest;
}

std::string sha256Hex(const Sha256& digest)
{
    static constexpr char kHex[] = "0123456789abcdef";
    std::string out;
    out.reserve(64);
    for (const std::uint8_t byte : digest) {
        out += kHex[byte >> 4];
        out += kHex[byte & 15];
    }
    return out;
}

const ShaderManifestEntry* findShaderManifestEntry(std::span<const ShaderManifestEntry> manifest, const Sha256& digest,
                                                   std::size_t bytes)
{
    const std::string hex = sha256Hex(digest);
    for (const ShaderManifestEntry& entry : manifest) {
        if (entry.bytes == bytes && entry.sha256 != nullptr && hex == entry.sha256) {
            return &entry;
        }
    }
    return nullptr;
}

// ---- geometry and light sanitising ------------------------------------------------------------------------

bool saneValue(float value)
{
    return std::isfinite(value) && std::fabs(value) <= kGeometryExtentLimit;
}

bool saneVec3(float x, float y, float z)
{
    return saneValue(x) && saneValue(y) && saneValue(z);
}

void GeometryCheck::add(const GeometryCheck& other)
{
    triangles += other.triangles;
    badIndex += other.badIndex;
    nonFinite += other.nonFinite;
    outOfRange += other.outOfRange;
    degenerate += other.degenerate;
}

std::string GeometryCheck::describe() const
{
    return concat(triangles, " triangles: ", badIndex, " bad index, ", nonFinite, " NaN/Inf, ", outOfRange,
                  " out of range, ", degenerate, " degenerate");
}

GeometryCheck checkTriangles(const float* positions, std::size_t stride, std::uint32_t vertexCount,
                             const std::uint32_t* indices, std::uint32_t firstIndex, std::uint32_t indexCount)
{
    GeometryCheck check;
    const auto* base = reinterpret_cast<const std::uint8_t*>(positions);
    const auto at = [&](std::uint32_t index) { return reinterpret_cast<const float*>(base + stride * index); };
    for (std::uint32_t i = 0; i + 3 <= indexCount; i += 3) {
        ++check.triangles;
        const std::uint32_t a = indices[firstIndex + i];
        const std::uint32_t b = indices[firstIndex + i + 1];
        const std::uint32_t c = indices[firstIndex + i + 2];
        if (a >= vertexCount || b >= vertexCount || c >= vertexCount) {
            ++check.badIndex;
            continue;
        }
        const float* p[3] = {at(a), at(b), at(c)};
        bool finite = true;
        bool inRange = true;
        for (const float* v : p) {
            for (int k = 0; k < 3; ++k) {
                if (!std::isfinite(v[k])) {
                    finite = false;
                } else if (std::fabs(v[k]) > kGeometryExtentLimit) {
                    inRange = false;
                }
            }
        }
        if (!finite) {
            ++check.nonFinite;
            continue;
        }
        if (!inRange) {
            ++check.outOfRange;
            continue;
        }
        if (a == b || b == c || a == c) {
            ++check.degenerate;
            continue;
        }
        const float e1[3] = {p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]};
        const float e2[3] = {p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]};
        const float cx = e1[1] * e2[2] - e1[2] * e2[1];
        const float cy = e1[2] * e2[0] - e1[0] * e2[2];
        const float cz = e1[0] * e2[1] - e1[1] * e2[0];
        if (cx * cx + cy * cy + cz * cz == 0.0f) {
            ++check.degenerate;
        }
    }
    return check;
}

bool finiteTransform(const float* m)
{
    for (int i = 0; i < 16; ++i) {
        if (!std::isfinite(m[i])) {
            return false;
        }
    }
    // Column major: the translation must be within the world, the last row affine (0, 0, 0, 1).
    if (!saneVec3(m[12], m[13], m[14])) {
        return false;
    }
    return std::fabs(m[3]) < 1e-3f && std::fabs(m[7]) < 1e-3f && std::fabs(m[11]) < 1e-3f
        && std::fabs(m[15] - 1.0f) < 1e-3f;
}

bool SanitizeTally::any() const
{
    return geometry.rejected() || meshesRejected + partsRejected + instancesRejected + lightsRejected + emissiveRejected
        + texturesClamped > 0;
}

std::string SanitizeTally::describe() const
{
    return concat("meshes rejected ", meshesRejected, ", parts rejected ", partsRejected, ", instances rejected ",
                  instancesRejected, " (bad transform), lights rejected ", lightsRejected, ", emissive triangles rejected ",
                  emissiveRejected, ", texture indices clamped ", texturesClamped, "; geometry ", geometry.describe(),
                  "; ray tracing triangles ", rtTriangles, ", dropped from the BLAS inputs ",
                  rtDroppedDuplicate + rtDroppedArea, " (", rtDroppedDuplicate, " repeated index, ", rtDroppedArea,
                  " zero or near-zero area)");
}

} // namespace ke
