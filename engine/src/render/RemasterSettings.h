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
    // --rt-full-workload (or KOTOR_RT_FULL_WORKLOAD=1): no canary ramp, the heavy features run their full workload
    // from a scene's first frame (captures on a shared GPU); the watchdog's per-pass and per-frame limits still hold.
    bool fullWorkload = false;
    std::string denoiser = "auto"; // remaster.rt_denoiser 0 auto 1 svgf 2 none 3 amd / --rt-denoiser
    int aoRays = 2;           // remaster.rt_ao_rays / --rt-ao-rays: rays per pixel per frame
    // Ray quality (lane perf, docs/remaster/raytracing.md "Ray quality"): the rays per pixel of GI, rough reflections
    // and AO. remaster.rt_quality / --rt-quality base|medium|high|ultra (0..3) pins a level; auto (-1, the default)
    // starts at base and steps up while the measured GPU frame stays within remaster.rt_budget_ms / --rt-budget-ms
    // (default 16.7: 60 fps), and back down past it. Runs with --fixed-dt (deterministic captures, tests) stay at base
    // unless a level is pinned.
    int quality = -1;
    float budgetMs = 16.7f;
    // GI ray pooling (lane perf, docs/remaster/raytracing.md "GI ray pooling"): from 4 GI rays a pixel up, each pixel
    // traces a quarter and shares its 2x2 block's. remaster.rt_gi_pool / --rt-gi-pool: -1 auto (the default: pooled
    // while the GI pass takes over 42 % of the GPU frame, back once it would take under 38 %), 0 off, 1 on.
    int giPool = -1;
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

    bool operator==(const RayTracingSettings&) const = default;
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
    // Tests and captures (not saved): from frame 60 on, the next fgRecordFrames presented frames (rendered
    // and generated) go to this folder with their present timestamps (fg_frames.csv).
    std::filesystem::path fgRecord;
    int fgRecordFrames = 24;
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

    // ---- surface materials (lane materials, docs/remaster/materials.md) ---------------------------
    // remaster.materials / --remaster-materials <file>: the user's per-texture overrides (JSON, kept outside
    // the install and the repository). The table itself is always built in the remaster frame.
    std::filesystem::path materials;
    // remaster.debug_materials / --remaster-debug-materials: colour the scene by surface class (tests).
    bool debugMaterials = false;

    // ---- ray tracing (rm-rt) -----------------------------------------------------------------------
    RayTracingSettings rayTracing;
    // ---- image quality (rm-post: S16-01, S16-03, S16-04; docs/evidence/s16) -----------------------
    // These three change the world pass itself, so they also work in the Classic frame (enabled off);
    // each is opt-in on its own. MSAA applies to the Classic frame only: the remaster frame's
    // anti-aliasing is its upscaler (FSR native AA at scale 1).
    int msaa = 1;                         // remaster.msaa: world-pass samples (1 = off), device maximum at most
    // remaster.anisotropy: scene texture filtering (1 = off). 0 = not set: kRemasterAnisotropy with the
    // remaster frame on, off in Classic (anisotropyLevel()).
    int anisotropy = 0;
    std::filesystem::path hiresTextures;  // remaster.hires_textures: replacement folder outside the install
    // remaster.pbr_dir / --remaster-pbr-dir: generated material maps (tools/pbr/pbr_gen.py, docs/remaster/pbr.md):
    // normal, height (parallax), roughness and AO per texture, used by the relit pass. Outside the install.
    std::filesystem::path pbrDir;
    // These run on the remaster frame's HDR scene target (enabled on), in linear light, before the output
    // stage; display mapping (SDR or HDR10/scRGB) stays the output stage's.
    bool ao = false;                      // remaster.ao: ground-truth ambient occlusion from the scene depth
    float aoRadius = 1.0f;                // remaster.ao_radius: world units (metres)
    float aoStrength = 1.0f;              // remaster.ao_strength: 0..2, exponent on the visibility
    // remaster.bloom: energy-conserving bloom (no light added). The light above the threshold is spread by the
    // blurred mip chain; with the threshold at 0 the whole scene is (a lerp with its blur, a veil over the blacks).
    bool bloom = false;
    float bloomIntensity = 0.2f;          // remaster.bloom_intensity: share spread (0..1)
    float bloomKnee = 0.8f;               // remaster.bloom_knee: the threshold, linear luma (0 = threshold-free)
    // remaster.tonemap: Khronos PBR Neutral into 0..1 for an SDR output (identity below ~0.76). An HDR
    // output stage maps the linear values to the display itself and leaves this off.
    bool tonemap = false;
    // Tests: behave as a device without these features ("msaa,anisotropy,ao,bloom,tonemap").
    std::string postFallback;

    // ---- per-scene lighting and atmosphere (lane atmos, docs/remaster/atmosphere.md) ------------------------
    // remaster.scene_light / --remaster-scene-light: a scene light file (kotor/SceneLight.h) for every module;
    // remaster.scene_light_dir / --remaster-scene-light-dir: <dir>/<module>.json, preferred when it exists.
    // Our own authored files, never game data. Applied only while the remaster frame runs.
    std::filesystem::path sceneLight;
    std::filesystem::path sceneLightDir;
    // remaster.volumetrics / --remaster-volumetrics: sun shafts and height haze (half-resolution raymarch through
    // the sun shadow map, temporal accumulation, composite before the tone map and the upscaler). A scene light
    // file can turn it on or off for its scene.
    bool volumetrics = false;
    // remaster.culling / --remaster-no-culling (lane perf): view culling of the remaster's raster views (render/Culling.h:
    // the main view, G-buffer and mirror layers, haze depth, relight cascades, sun shadow). On by default; it never
    // drops what could reach a pixel, so the frame is the same with it off (A/B timing).
    bool culling = true;
    bool atmosphereAsked() const { return volumetrics || !sceneLight.empty() || !sceneLightDir.empty(); }

    bool postFalls(const std::string& feature) const;
    bool postAny() const
    {
        return msaa > 1 || anisotropy > 1 || ao || bloom || !hiresTextures.empty();
    }

    // The anisotropy the world pass uses: the explicit setting, else 16x with the remaster on and off in Classic.
    static constexpr int kRemasterAnisotropy = 16;
    int anisotropyLevel() const { return anisotropy > 0 ? anisotropy : (enabled ? kRemasterAnisotropy : 1); }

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
// Mip LOD bias for world textures rendered at renderWidth and upscaled by a temporal upscaler to displayWidth.
// AMD's FSR rule, FidelityFX SDK 2.4.0 docs/techniques/super-resolution-upscaler.md (FSR 3.1) and
// super-resolution-ml.md (FSR 4), "Mipmap biasing": mipBias = log2(renderResolution/displayResolution) - 1.0.
// Native (render >= display) and an empty size give 0: nothing is upscaled, retail's mip choice stays.
float remasterMipLodBias(std::uint32_t renderWidth, std::uint32_t displayWidth);

} // namespace ke
