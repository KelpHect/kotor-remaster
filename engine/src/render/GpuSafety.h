#pragma once

// GPU safety layer (runtime side). The remaster's risky GPU features can take a machine down: on some drivers a
// lost device leaves the screen black until a hard reset, even when the engine catches it and exits. These
// guards keep a crash from ever repeating on its own and keep bad data and unverified shaders away from the
// driver. Everything here is CPU-only and testable without a GPU; VulkanGuards.h holds the Vulkan side.
//
//  - Feature groups (GpuFeature): the units the sentinel, the watchdog and the blocklist turn off.
//  - Crash sentinel (GpuSentinel): before risky features run, a marker naming them is written under the user's
//    settings directory; it is removed once the first frames complete and on a clean exit. A marker left by a
//    run that never finished (device lost, hang, hard reset, power loss) starts the next run in SAFE MODE:
//    Classic rendering, and every feature in the marker quarantined until the user re-enables it
//    (--remaster-reset-safe-mode). A watchdog trip or a fatal GPU error quarantines its features the same way.
//  - Driver blocklist: (vendor, driver version, feature) combinations known bad, refused with a log line.
//  - Shader manifest check: SHA-256 of a SPIR-V blob against the build-time manifest.
//  - Geometry and light sanitising: NaN/Inf, degenerate and out-of-range data never reaches a BLAS build.

#include "render/RemasterSettings.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <mutex>
#include <span>
#include <string>
#include <vector>

namespace ke {

// An environment variable ("" when unset); the debug hooks and test overrides read theirs through it.
std::string gpuSafetyEnv(const char* name);

// ---- feature groups ------------------------------------------------------------------------------------
enum GpuFeature : std::uint32_t {
    kGpuRemasterFrame = 1u << 0, // remaster.enabled: the remaster frame itself (offscreen HDR scene targets)
    kGpuRtShadows = 1u << 1,     // rt_shadows (+ rt_soft_shadows)
    kGpuRtAo = 1u << 2,          // rt_ao
    kGpuRtGi = 1u << 3,          // rt_gi
    kGpuRtReflections = 1u << 4, // rt_reflections
    kGpuRtEmissive = 1u << 5,    // rt_emissive
    kGpuPathTracing = 1u << 6,   // pt (+ pt_reference)
    kGpuCaustics = 1u << 7,      // rt_caustics
    kGpuShadowMaps = 1u << 8,    // shadow_maps
    kGpuPostAo = 1u << 9,        // ao (screen-space, rm-post)
    kGpuBloom = 1u << 10,        // bloom and tonemap (rm-post)
    kGpuFrameGen = 1u << 11,     // frame_generation
    kGpuFsr = 1u << 12,          // upscaler=fsr
    kGpuHdr = 1u << 13,          // hdr output
    kGpuHiresTextures = 1u << 14 // hires_textures
};
constexpr std::uint32_t kGpuFeatureCount = 15;
constexpr std::uint32_t kGpuRayTracingFeatures = kGpuRtShadows | kGpuRtAo | kGpuRtGi | kGpuRtReflections
    | kGpuRtEmissive | kGpuPathTracing | kGpuCaustics | kGpuShadowMaps;
// Features that get the gradual ramp-up (canary) at enable and at every module load.
constexpr std::uint32_t kGpuHeavyFeatures = kGpuRayTracingFeatures | kGpuFrameGen;

// The settings-key spelling of one feature ("rt_shadows", "pt", "fsr", ...), and back.
const char* gpuFeatureName(GpuFeature feature);
bool parseGpuFeature(const std::string& name, GpuFeature& out);
// "rt_shadows,rt_ao" (empty for 0).
std::string gpuFeatureList(std::uint32_t features);
std::uint32_t parseGpuFeatureList(const std::string& text);

// What the settings ask the GPU to run. The Classic frame (enabled off) runs none of them: hires textures alone
// is the only one that also applies to Classic.
std::uint32_t gpuFeaturesOf(const RemasterSettings& settings);
// Turns `features` off in `settings` (whatever else they ask for stays). Off for kGpuRemasterFrame means
// Classic: the frame and everything that needs it.
void disableGpuFeatures(RemasterSettings& settings, std::uint32_t features);

// ---- crash sentinel and safe mode -------------------------------------------------------------------------
struct GpuSafetyStartup {
    bool safeMode = false;           // this run is Classic because the last one never finished
    std::uint32_t quarantined = 0;   // features off until the user re-enables them
    std::uint32_t refused = 0;       // the subset the settings asked for this run (turned off)
    std::string notice;              // the on-screen notice (empty: nothing to say)
};

class GpuSentinel {
public:
    // Frames that must complete after an arm before the marker goes (the canary and the first uploads).
    static constexpr std::uint32_t kClearAfterFrames = 120;

    // `directory`: the user's settings directory (never the game folder). Empty: the sentinel is off.
    void setDirectory(const std::filesystem::path& directory);
    const std::filesystem::path& directory() const { return directory_; }
    std::filesystem::path markerPath() const;
    std::filesystem::path quarantinePath() const;

    // Start of a run, before the backend exists: reads a marker left by an unfinished run (-> safe mode and
    // quarantine), applies the quarantine to `settings` and returns what the run must show and log. With
    // `reset` (--remaster-reset-safe-mode) the quarantine and any marker are removed first.
    GpuSafetyStartup startup(RemasterSettings& settings, bool reset);

    // Before risky features run: the marker names them (`phase` says why: "startup", "module <name>",
    // "settings"). No features: any marker goes (nothing risky runs). The file is flushed to disk before this
    // returns, so a hard reset right after still finds it.
    void arm(std::uint32_t features, const std::string& phase);
    // A frame's fence completed; after kClearAfterFrames of them the marker goes.
    void frameCompleted();
    // Clean exit (the device idled fine): the marker goes.
    void clear();
    // A feature must not run again until the user re-enables it (watchdog trip, fatal GPU error). Written to
    // the quarantine file at once, flushed.
    void quarantine(std::uint32_t features, const std::string& reason);
    // A fatal GPU error (exit 70/71): the armed features are quarantined. Safe from any thread; never throws.
    void fatal(const std::string& reason);

    std::uint32_t armed() const { return armed_; }
    std::uint32_t quarantined() const { return quarantined_; }
    bool markerPresent() const { return markerWritten_; }

private:
    void writeMarker();
    void removeMarker();
    void writeQuarantine();
    bool readQuarantine();

    mutable std::recursive_mutex mutex_;
    std::filesystem::path directory_;
    std::uint32_t armed_ = 0;
    std::uint32_t quarantined_ = 0;
    std::vector<std::string> reasons_;
    std::string phase_;
    std::uint32_t framesSinceArm_ = 0;
    bool markerWritten_ = false;
};
GpuSentinel& gpuSentinel();

// ---- driver blocklist -----------------------------------------------------------------------------------
struct GpuBlockEntry {
    std::uint32_t vendorId = 0;        // VkPhysicalDeviceProperties::vendorID (0x1002 AMD, 0x10DE NVIDIA, ...)
    std::uint32_t deviceId = 0;        // 0: any device of the vendor
    std::uint32_t driverId = 0;        // VkDriverId (0: any driver of the vendor)
    std::uint32_t minDriverVersion = 0; // VkPhysicalDeviceProperties::driverVersion range, inclusive
    std::uint32_t maxDriverVersion = 0xFFFFFFFFu;
    std::uint32_t features = 0;        // what is refused
    const char* reason = "";
};
struct GpuDeviceIdentity {
    std::uint32_t vendorId = 0;
    std::uint32_t deviceId = 0;
    std::uint32_t driverId = 0;
    std::uint32_t driverVersion = 0;
    std::string deviceName;
    std::string driverInfo; // VkPhysicalDeviceDriverProperties::driverInfo (e.g. "32.0.32029.2010")
};
// The features the blocklist refuses on this device, with one line per matching entry in `log`. The table
// (GpuSafety.cpp kGpuBlocklist) starts empty; KOTOR_GPU_BLOCKLIST_TEST="<vendor hex>:<feature>[,<feature>]"
// adds an entry for tests.
std::uint32_t gpuBlockedFeatures(const GpuDeviceIdentity& device, std::vector<std::string>& log);
std::uint32_t gpuBlockedFeatures(const GpuDeviceIdentity& device, std::span<const GpuBlockEntry> table,
                                 std::vector<std::string>& log);

// ---- shader manifest --------------------------------------------------------------------------------------
using Sha256 = std::array<std::uint8_t, 32>;
Sha256 sha256(const void* data, std::size_t bytes);
std::string sha256Hex(const Sha256& digest);

struct ShaderManifestEntry {
    const char* name;   // the shader's name (file or embedded array)
    std::uint32_t bytes;
    const char* sha256; // lowercase hex
};
// The build-time manifest of every shader the engine may hand to the driver (VulkanGuards.cpp links it).
std::span<const ShaderManifestEntry> shaderManifest();
// The manifest entry with this digest and size, or nullptr.
const ShaderManifestEntry* findShaderManifestEntry(std::span<const ShaderManifestEntry> manifest, const Sha256& digest,
                                                   std::size_t bytes);

// ---- geometry and light sanitising ------------------------------------------------------------------------
// Positions beyond this (world units, metres) are not KotOR geometry: a BVH builder's precision breaks down.
constexpr float kGeometryExtentLimit = 1.0e5f;

struct GeometryCheck {
    std::uint32_t triangles = 0;    // checked
    std::uint32_t badIndex = 0;     // an index past the vertices
    std::uint32_t nonFinite = 0;    // a NaN/Inf position
    std::uint32_t outOfRange = 0;   // a position beyond kGeometryExtentLimit
    std::uint32_t degenerate = 0;   // zero area (repeated index or collinear points): harmless, counted
    bool rejected() const { return badIndex + nonFinite + outOfRange > 0; }
    void add(const GeometryCheck& other);
    std::string describe() const;
};
// Checks the triangles [firstIndex, firstIndex + indexCount) of an indexed mesh. `positions` points at the first
// vertex's position, `stride` bytes apart (x, y, z floats).
GeometryCheck checkTriangles(const float* positions, std::size_t stride, std::uint32_t vertexCount,
                             const std::uint32_t* indices, std::uint32_t firstIndex, std::uint32_t indexCount);
// A column-major 4x4 transform with only finite values and an affine last row.
bool finiteTransform(const float* matrix16);
// Finite and within kGeometryExtentLimit.
bool saneValue(float value);
bool saneVec3(float x, float y, float z);

// Per-module counts of what the sanitising refused (logged at a module change and at exit).
struct SanitizeTally {
    GeometryCheck geometry;
    std::uint32_t meshesRejected = 0;
    std::uint32_t partsRejected = 0;
    std::uint32_t instancesRejected = 0; // bad transform
    std::uint32_t lightsRejected = 0;
    std::uint32_t emissiveRejected = 0;
    std::uint32_t texturesClamped = 0;
    // Ray tracing geometry: triangles left out of the BLAS inputs (raster drawing keeps them). Expected in
    // KotOR models, so not "refused" (any() ignores them).
    std::uint32_t rtTriangles = 0;          // triangles the BLAS inputs were built from
    std::uint32_t rtDroppedDuplicate = 0;   // a repeated index
    std::uint32_t rtDroppedArea = 0;        // zero or near-zero area (see VulkanRemaster kDegenerateRelative)
    bool any() const;
    std::string describe() const;
};

} // namespace ke
