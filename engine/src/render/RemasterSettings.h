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
enum class RemasterUpscaler : std::uint8_t {
    Bilinear = 0, // no temporal upscaler: a plain filtered resample (point copy at scale 1)
    Fsr = 1,      // AMD FSR through the FSR API: the newest version the device runs (4.x ML, else 3.1)
    Fsr3 = 2,     // AMD FSR 3.1 (analytic), even where FSR 4 would run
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

// What the remaster path shows instead of the composed frame (tests and tuning only).
enum class RemasterDebugView : std::uint8_t {
    None = 0,
    MotionVectors = 1, // |mv| * 64 in red/green, signs in blue
    Reactive = 2,
    Depth = 3,
};

// Ray tracing and its raster fallback (lane rm-rt, docs/remaster/raytracing.md). Every feature is off by
// default and runs only inside the remaster frame (enabled). A feature asked for on a device without
// ray queries falls back: shadows to shadow maps, the others to the Classic look.
struct RayTracingSettings {
    bool shadows = false;     // remaster.rt_shadows / --rt-shadows: shadows from the shadow-casting lights
    bool ao = false;          // remaster.rt_ao / --rt-ao: ambient occlusion
    bool reflections = false; // remaster.rt_reflections / --rt-reflections: mirror rays on environment-mapped surfaces
    bool gi = false;          // remaster.rt_gi / --rt-gi: one-bounce diffuse GI through the radiance cache
    bool shadowMaps = false;  // remaster.shadow_maps / --shadow-maps: the raster shadow path (S17-01)
    bool forceUnsupported = false; // --rt-unsupported: act as if the device had no ray queries (fallback tests)
    bool stats = false;       // --rt-stats: GPU timestamps of each pass, logged every 60 frames
    std::string denoiser = "auto"; // remaster.rt_denoiser 0 auto 1 svgf 2 none 3 amd / --rt-denoiser
    int aoRays = 2;           // remaster.rt_ao_rays / --rt-ao-rays: rays per pixel per frame
    float aoRadius = 1.2f;    // world units
    float giStrength = 0.6f;  // remaster.rt_gi_strength (percent)
    float shadowStrength = 0.85f; // remaster.rt_shadow_strength (percent): a blocked light's share a lightmap loses
    bool softShadows = false; // remaster.rt_soft_shadows / --rt-soft-shadows: shadows from the lights' real size
    int shadowRays = 2;       // remaster.rt_shadow_rays / --rt-shadow-rays: rays per light per pixel (soft shadows)
    float lightRadius = 0.1f; // remaster.rt_light_radius (cm): the source sphere of a light without fixture triangles
    bool emissive = false;    // remaster.rt_emissive / --rt-emissive: glowing surfaces light the scene (ReSTIR DI)
    float emissiveStrength = 1.0f; // remaster.rt_emissive_strength (percent)
    // remaster.rt_emissive_threshold (percent): the vertex self-illumination (strongest channel) from which a
    // surface glows. KotOR also uses small values as a light floor on walls; those do not cast light.
    float emissiveThreshold = 0.5f;

    // ---- path tracing and caustics (lane rm-pt, docs/remaster/pathtracing.md) ----------------------
    bool pathTracing = false;  // remaster.pt / --pt: the path tracer replaces the raster lighting of the 3D scene
    bool ptReference = false;  // remaster.pt_reference / --pt-reference: offline reference, accumulates while still
    bool caustics = false;     // remaster.rt_caustics / --rt-caustics: caustics through and off water and glass
    int ptBounces = 3;         // remaster.pt_bounces / --pt-bounces: indirect bounces (Russian roulette after 2)
    int ptSamples = 1;         // remaster.pt_spp / --pt-spp: indirect paths per pixel per frame
    bool ptRestir = true;      // remaster.pt_restir / --pt-no-restir: ReSTIR DI + GI reuse (off: plain NEE paths)
    bool ptSun = true;         // remaster.pt_sun / --pt-no-sun: the ARE sun as a light (retail's gidy_sun)
    float ptExposure = 1.0f;   // remaster.pt_exposure (percent) / --pt-exposure: scale before the display encode
    float causticStrength = 1.0f; // remaster.rt_caustic_strength (percent)
    int causticPhotons = 18;   // remaster.rt_caustic_photons (log2 per frame, 14..20)

    bool rayTracingAsked() const { return shadows || ao || reflections || gi || emissive || pathTracing || caustics; }
    bool anyAsked() const { return rayTracingAsked() || shadowMaps; }
};

struct RemasterSettings {
    // Master switch. Off: Classic, nothing below applies.
    bool enabled = false;

    // ---- frame foundation (rm-frame) ----------------------------------------------------------
    RemasterUpscaler upscaler = RemasterUpscaler::Bilinear;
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

    RemasterDebugView debugView = RemasterDebugView::None;

    // ---- ray tracing (rm-rt) -----------------------------------------------------------------------
    RayTracingSettings rayTracing;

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
const char* remasterUpscalerName(RemasterUpscaler upscaler);
const char* remasterQualityName(RemasterQuality quality);
// FSR's per-dimension ratio for a preset (Custom: 1 / renderScale).
float remasterUpscaleRatio(const RemasterSettings& settings);
std::string describeRemaster(const RemasterSettings& settings);

} // namespace ke
