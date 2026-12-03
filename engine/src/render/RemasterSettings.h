#pragma once

// Remaster options (Sprint 16/17 and the FSR lanes). Every field defaults to off: with the default
// struct the renderers take the Classic path unchanged, which stays the bit-identical oracle.
// Remaster features are Vulkan-only; GL and the null backend ignore these settings.
//
// Sources, later ones win: settings.ini (keys "remaster.*", read before the backend starts), then the
// command line (--remaster*). docs/remaster/frame.md describes how the frame uses them.

#include <cstdint>
#include <filesystem>
#include <string>

namespace ke {

// What turns the render-resolution scene into the output-resolution image.
// The only upscaler offered is FSR 4 ML; "off" keeps the render scale with a plain resample.
enum class RemasterUpscaler : std::uint8_t {
    Bilinear = 0, // "off": no temporal upscaler, a filtered resample (texel copy at scale 1)
    Fsr = 1,      // AMD FSR 4 ML through the FSR API (VulkanFsr; an internal FSR 3.1 fallback on GPUs without
                  // FSR 4, logged)
};

// FSR quality presets (FfxApiUpscaleQualityMode order). Custom uses renderScale.
enum class RemasterQuality : std::uint8_t {
    NativeAA = 0,
    Quality = 1,
    Balanced = 2,
    Performance = 3,
    UltraPerformance = 4,
    Custom = 5,
};

// HDR display output (docs/remaster/frame.md "HDR display output").
enum class RemasterHdr : std::uint8_t {
    Off = 0,   // SDR swapchain, as Classic
    Hdr10 = 1, // A2B10G10R10 + ST.2084 (PQ), Rec.2020 container
    ScRgb = 2, // R16G16B16A16 float, linear Rec.709, 1.0 = 80 nits
};

// What the remaster path shows instead of the composed frame (tests and tuning only).
enum class RemasterDebugView : std::uint8_t {
    None = 0,
    MotionVectors = 1, // |mv| * 64 in red/green, signs in blue
    Reactive = 2,
    Depth = 3,
};

struct RemasterSettings {
    // Master switch. Off: Classic, nothing below applies.
    bool enabled = false;

    // ---- frame foundation (rm-frame) ----------------------------------------------------------
    RemasterUpscaler upscaler = RemasterUpscaler::Fsr;
    RemasterQuality quality = RemasterQuality::Quality;
    float renderScale = 1.0f;  // Custom quality / Bilinear: render size = output size * scale (0.25..1)
    float sharpness = 0.0f;    // 0..1: RCAS after the upscale (FSR); 0 = none
    // Sub-pixel camera jitter. Auto: on whenever a temporal upscaler runs.
    bool jitter = true;
    // Motion vectors for every moving thing. Written whenever the remaster path runs (FSR, frame
    // generation and the later lanes read them); the flag exists to measure their cost.
    bool motionVectors = true;
    // Frame generation (FSR FG through the FSR swapchain); presentation only, never the simulation.
    bool frameGeneration = false;
    // ---- presentation (S16-02) -------------------------------------------------------------------
    // Presentation frame cap that replaces the Classic default (60) when > 0; 0 keeps the default.
    // The simulation clock is untouched: see docs/remaster/frame.md "HFR".
    int presentFps = 0;
    // Widescreen: the 3D view fills the window at its own aspect (Classic already does); with
    // pillarbox on, cutscene/dialogue cameras keep retail's 4:3 framing inside black side bars.
    bool cinematicPillarbox = false;

    // ---- HDR display output (rm-frame) --------------------------------------------------------------
    // Needs Windows HDR on for the monitor; without an HDR swapchain format the frame stays SDR.
    RemasterHdr hdr = RemasterHdr::Off;
    float hdrPaperWhite = 200.0f; // nits: UI, HUD, movies and the scene's SDR white (never the peak)
    float hdrPeak = 0.0f;         // nits: 0 = the peak the monitor reports (IDXGIOutput6::GetDesc1)
    float hdrBlack = 0.0f;        // nits: black floor; 0 = the panel's own black
    bool hdrWideGamut = false;    // Rec.709 values straight into Rec.2020 (more saturated) instead of mapped
    bool hdrCalibrate = false;    // the calibration pattern and its panel (peak, paper white, black floor)
    bool optionsPanel = false;    // the remaster options panel open at start (F10 toggles it; not saved)

    RemasterDebugView debugView = RemasterDebugView::None;

    bool operator==(const RemasterSettings&) const = default;

    // True when the frame must leave the Classic path (offscreen scene targets).
    bool frameActive() const { return enabled; }
};

// Reads the "remaster.*" keys of a settings.ini (key=value lines). Missing file or keys keep the
// defaults. Returns true when the file had any remaster key.
bool readRemasterSettings(const std::filesystem::path& path, RemasterSettings& out);
// One "remaster.<key>" value (without the prefix); false when the key is unknown.
bool applyRemasterKey(const std::string& key, float value, RemasterSettings& out);
// One --remaster* command-line option (value empty for the switches); false when unknown or malformed.
bool applyRemasterArg(const std::string& name, const std::string& value, RemasterSettings& out);
// Command-line spelling of the upscaler / quality (for --remaster-upscaler / --remaster-quality).
bool parseRemasterUpscaler(const std::string& text, RemasterUpscaler& out);
bool parseRemasterQuality(const std::string& text, RemasterQuality& out);
bool parseRemasterDebugView(const std::string& text, RemasterDebugView& out);
bool parseRemasterHdr(const std::string& text, RemasterHdr& out);
const char* remasterHdrName(RemasterHdr hdr);
// Rewrites the remaster.hdr_* lines of a settings.ini (the calibration panel's Save), keeping every other line.
bool writeRemasterHdrSettings(const std::filesystem::path& path, const RemasterSettings& settings);
const char* remasterUpscalerName(RemasterUpscaler upscaler);
const char* remasterQualityName(RemasterQuality quality);
// FSR's per-dimension ratio for a preset (Custom: 1 / renderScale).
float remasterUpscaleRatio(const RemasterSettings& settings);
std::string describeRemaster(const RemasterSettings& settings);

} // namespace ke
