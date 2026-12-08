#pragma once

// Remaster per-scene lighting override (docs/remaster/atmosphere.md). A JSON file we author for a module
// (never game data): the sun, the ambient, the fog, extra point and spot lights, exposure, a colour grade
// and the volumetric haze. Only the remaster frame applies it; Classic never reads one.
//
// Colours are in the space KotOR stores its light colours in (the ARE and MDL colours, display-referred);
// the renderer decodes them where it works in linear light. Every field is optional: what a file leaves out
// keeps the area's own value.

#include "kotor/Formats.h"
#include "kotor/Relight.h"
#include "kotor/AtmosSky.h"
#include "kotor/ParticleVfx.h"
#include "kotor/SciFi.h"
#include "kotor/Water.h"
#include "kotor/Nature.h"

#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace ke::kotor {

// Remaster ray-traced GI on lightmapped surfaces in a retail (not relit) frame: the share of the traced bounce added
// on top of the lightmap, which already holds the baked light (docs/remaster/raytracing.md "GI"). The scene light
// file's "gi_strength" replaces it; 0 leaves the lightmaps as they are.
inline constexpr float kDefaultGiStrength = 0.35f;

struct SceneLight {
    struct Sun {
        // Degrees. Azimuth on the compass of the area: 0 = +Y (north), 90 = +X (east). Elevation above the
        // horizon. Both or neither: a file that sets only one keeps the area's direction.
        std::optional<float> azimuth;
        std::optional<float> elevation;
        std::optional<Vec3> colour;      // the ARE sun diffuse it replaces
        float intensity = 1.0f;          // multiplies the colour (the area's when no colour is given)
    };
    struct Ambient {
        std::optional<Vec3> colour;      // replaces the ARE SunAmbient
        float intensity = 1.0f;          // multiplies SunAmbient and DynAmbient
    };
    struct Fog {
        std::optional<bool> enabled;
        std::optional<Vec3> colour;
        std::optional<float> nearDistance; // metres
        std::optional<float> farDistance;
        float density = 1.0f;            // > 1 thicker: near and far are divided by it
    };
    struct Grade {
        Vec3 lift{0.0f, 0.0f, 0.0f};
        Vec3 gamma{1.0f, 1.0f, 1.0f};
        Vec3 gain{1.0f, 1.0f, 1.0f};
        float temperature = 0.0f;        // -1 cool .. +1 warm
        float tint = 0.0f;               // -1 green .. +1 magenta
        float saturation = 1.0f;
        float contrast = 1.0f;           // around mid grey, in log space
        bool neutral() const;
    };
    struct Light {
        bool spot = false;
        Vec3 position;
        Vec3 colour{1.0f, 1.0f, 1.0f};
        float radius = 5.0f;             // metres: the light's reach
        float intensity = 1.0f;
        bool castsShadow = false;        // the area light's shadow flag (ray-traced shadows, shadow maps)
        Vec3 direction{0.0f, 0.0f, -1.0f}; // spot: where it points
        float coneDegrees = 30.0f;       // spot: half angle of the full beam
        float softness = 0.25f;          // spot: the fraction of the cone that fades out
        bool volumetric = true;          // scatters in the haze
        bool relight = false;            // also lights the visible surfaces in screen space (lightmapped rooms)
        bool onAtNight = false;          // lane relight: a lamp, lit as the time of day's night falls (kotor/Relight.h)
        // Lamp switching (kotor/Relight.h lampLevel; docs/remaster/relight.md "Lamps"). on_at: the sun elevation
        // (degrees) below which the lamp is on; spread: a random offset per lamp (degrees, +-), so lamps come on one
        // by one; warmup: how it comes on over warmup_span degrees of the sun's travel (a ramp, or a fluorescent
        // flicker). Deterministic: a function of the time of day and the lamp's index.
        std::optional<float> onAt;
        float spread = 0.0f;
        enum class Warmup : std::uint8_t { Ramp, Flicker } warmup = Warmup::Ramp;
        float warmupSpan = 0.75f;
        // A steady flame flicker on top (lanterns, torches, braziers): the light, its glow and its haze waver by up
        // to +-flicker/2 of the level, flicker_speed x a candle's rate. Deterministic in scene time. 0 = steady.
        float flicker = 0.0f;
        float flickerSpeed = 1.0f;
        // The lamp's own geometry: these textures glow with it (resrefs, lower case), or, without a list, the
        // material table's emitters within emissive_radius metres of it (-1: 2 m for a switching lamp).
        std::vector<std::string> emissiveTextures;
        float emissiveRadius = -1.0f;
        float emissiveStrength = 0.0f;   // 0: the table's strength, else 4 (docs/remaster/materials.md "Emission")
        float emissiveThreshold = -1.0f; // < 0: the table's threshold, else 0.3
        bool emissiveChroma = false;     // only saturated texels glow
        // Lane headlights (docs/remaster/relight.md "Lamp sources"): the lamp's visible source, drawn by the atmosphere
        // composite at the lamp's switched level, so the light comes from something: an emissive lens (a rounded
        // rectangle width x height metres on the plane facing `direction`, `offset` in front of the position; a point
        // light's lens is a disc facing the eye), a glare around it and an optional horizontal streak. A spot's lens,
        // glare and streak are brightest looking down the beam and fade to `side` past `facing` degrees off it.
        struct Source {
            float width = 0.1f;          // metres
            float height = 0.1f;         // metres
            float luminance = 20.0f;     // the lens's linear radiance at full on, x the light's colour
            float glare = 1.0f;          // the glare's strength (x the lens radiance at its centre)
            float glareSize = 1.0f;      // degrees: the glare's half width at half strength
            float streak = 0.0f;         // the streak's strength (0 = none)
            float streakLength = 0.2f;   // its reach either side, a share of the screen width
            float facing = -1.0f;        // degrees off the beam where the glare is gone (-1: the cone + 25)
            float side = 0.15f;          // the lens's level seen from the side (off the beam)
            float offset = 0.02f;        // metres along `direction` (out of the housing)
        };
        std::optional<Source> source;
        float haze = 1.0f;               // x the light's strength in the haze only (its visible beam)
    };
    struct Volumetrics {
        std::optional<bool> enabled;     // overrides --remaster-volumetrics for this scene
        float density = 0.012f;          // extinction per metre at the base height
        float heightFalloff = 0.06f;     // per metre above the base height
        std::optional<float> baseHeight; // world z; default: the area's entry point
        float anisotropy = 0.6f;         // Henyey-Greenstein g
        float intensity = 1.0f;          // scales the light the haze scatters
        Vec3 colour{1.0f, 1.0f, 1.0f};   // scattering albedo tint
        float maxDistance = 90.0f;       // metres from the eye
        float ambient = 1.0f;            // share of the ambient the haze scatters
        float sunShafts = 1.0f;          // share of the sun (0 = haze lit by ambient and lights only)
        float clearDistance = 0.0f;      // metres: no haze nearer than this, full density from twice it
        float skyVeil = 1.0f;            // share of the haze in front of the sky (0 = clear sky)
        // Lane worlds: light-shaft control. The sun's phase peak is capped (looking into a low sun stays a glow,
        // not a white wall), and the scattered light is soft-limited to this many times the scene's measured
        // mean luminance, after the exposure (0 = off; then the haze is not scaled by the exposure, as before).
        float shaftLimit = 0.0f;
        float shaftPhaseMax = 0.0f;      // cap of the Henyey-Greenstein peak (isotropic = 1; 0 = none)
        float forwardDistance = 0.0f;    // m: the phase's forward peak fades in from a quarter of it to it (0 = off)
        // Lane worlds: point and spot lights in the haze (a lantern's halo in the mist). light_scatter scales them (the
        // file's lamps at their switched level, and with a relight block the area's own lights too); light_glow_limit
        // soft-limits their scattered light to this share of the brightest light's linear luminance, so a halo
        // never blooms into a white blob.
        float lightScatter = 1.0f;
        float lightGlowLimit = 0.3f;
        // Lane worlds: a low ground-hugging dust layer, textured by wind-advected noise ("ground_dust").
        struct GroundDust {
            bool enabled = false;
            float density = 0.02f;       // extinction per metre at the ground, where the noise is thickest
            float height = 1.5f;         // metres: e-folding height above the base height
            Vec3 colour{1.0f, 0.85f, 0.65f}; // scattering albedo
            float scale = 6.0f;          // metres: size of the drifting wisps
            float contrast = 1.0f;       // 0 = uniform layer .. 2 = sparse wisps
            float windSpeed = 3.0f;      // metres per game second
            float windDirection = 60.0f; // compass degrees the wind blows toward
            float reach = 0.0f;          // metres: thinner beyond this (0 = the haze's max distance)
            float gusts = 0.0f;          // 0..2: gust fronts rolling through with the wind, thicker and lifted higher (0 = none)
        } groundDust;
    };

    std::string source;                  // the file, for the log
    std::string module;                  // optional "module": a file for another module is refused
    Sun sun;
    Ambient ambient;
    Fog fog;
    float exposure = 0.0f;               // stops
    float giStrength = kDefaultGiStrength; // "gi_strength": RT GI on lightmapped surfaces of a retail frame (0..4)
    Grade grade;
    std::vector<Light> lights;
    Volumetrics volumetrics;
    // Lane relight (kotor/Relight.h): "relight" lights the world live instead of the lightmaps; "time_of_day"
    // moves the sun with the hours (then "sun" may not give a direction).
    std::optional<RelightSettings> relight;
    std::optional<TimeOfDaySettings> timeOfDay;
    SkyParams sky;
    HorizonParams horizon;               // lane worlds: the painted backdrop matched, the far terrain
    // Lane vfx (kotor/ParticleVfx.h): the heat haze pass and the modern particle rendering; absent = off.
    std::optional<HeatHazeSettings> heatHaze;
    std::optional<ParticleVfxSettings> particles;
    // Lane holo (kotor/SciFi.h, docs/remaster/scifi.md): the modern energy surfaces, on with a "scifi" block.
    SciFiSettings scifi;
    // Lane water (kotor/Water.h): our own water surface in place of retail's water and surf planes.
    std::optional<WaterSettings> water;
    // Lane nature (kotor/Nature.h): wind on foliage, the dense grass, the foliage light terms.
    std::optional<NatureSettings> nature;
    // Lane pbr (docs/remaster/pbr.md): "pbr": {"enabled", "dir", "normal", "parallax", "ao"}: the generated
    // material maps for this scene (dir replaces --remaster-pbr-dir; the scales multiply the maps' strengths).
    struct Pbr {
        bool enabled = true;
        std::string dir;
        float normal = 1.0f;
        float parallax = 1.0f;
        float ao = 1.0f;
    };
    std::optional<Pbr> pbr;
    bool hasSun = false;
    bool hasAmbient = false;
    bool hasFog = false;
    bool hasGrade = false;

    // The direction toward the sun the file asks for, if it sets one.
    std::optional<Vec3> sunDirection() const;
    // True when the renderer's composite pass has something to do (exposure, grade or relit lights).
    bool needsComposite() const;
    // No "module" key, or the same module name (any case).
    bool appliesTo(const std::string& sceneModule) const;
};

// Parses a scene light file's text. False and a message on any syntax error, unknown key or bad value.
bool parseSceneLight(std::string_view json, SceneLight& out, std::string& error);
bool loadSceneLight(const std::filesystem::path& path, SceneLight& out, std::string& error);
// Applies the data-level part (sun, ambient, fog, extra lights) to the scene and keeps the file on it
// (Scene::sceneLight). Returns one line per change for the log. Lights are appended after the area's own,
// so their indices stay valid.
std::vector<std::string> applySceneLight(const std::shared_ptr<const SceneLight>& light, Scene& scene);
// The file for a module: <dir>/<module>.json when it exists, else `file` (either may be empty).
std::filesystem::path resolveSceneLight(const std::filesystem::path& file, const std::filesystem::path& dir,
                                        const std::string& module);

// Lamps (docs/remaster/relight.md "Lamps"): whether a file light switches with the time of day (on_at or
// on_at_night), and how far on it is (0..1). With on_at the lamp comes on as the sun sinks below on_at (+- spread,
// a fixed random per lamp `index`) over warmup_span degrees, as a smooth ramp or a fluorescent flicker, and goes
// off the same way at dawn; on_at_night alone follows the sky's night. Deterministic in the time of day.
// A lamp with "flicker" counts as switching too (its level moves). `seconds`: scene time for the flicker (Scene::clock).
bool lampSwitches(const SceneLight::Light& lamp);
float lampLevel(const SceneLight::Light& lamp, std::size_t index, const SkyState& sky, float seconds = 0.0f);
// The flicker factor alone (1 for a steady lamp), around 1.
float lampFlicker(const SceneLight::Light& lamp, std::size_t index, float seconds);

// How a batch glows in the remaster (an emitter of the material table, or a lamp's own geometry). `lamps`: the
// file lights it follows (indices into SceneLight::lights), empty when it always glows.
struct LampGlow {
    float strength = 0.0f;
    float threshold = 0.0f;
    bool chroma = false;
    std::vector<std::uint32_t> lamps;
};
// `texture`: the batch's texture resref (lower case); `centre`: where it is (world); `table*`: its material table
// emission (strength 0: none). Empty when the batch does not glow.
std::optional<LampGlow> lampGlowFor(const SceneLight* file, const std::string& texture, Vec3 centre, float tableStrength,
                                    float tableThreshold, bool tableChroma);
// The glow's strength this moment: strength x the brightest of its lamps (x 1 without lamps).
float lampGlowStrength(const LampGlow& glow, const SceneLight* file, const SkyState& sky, float seconds = 0.0f);
// Without a sky (no time of day): strength x the brightest flicker of its lamps.
float lampGlowFlicker(const LampGlow& glow, const SceneLight* file, float seconds);

} // namespace ke::kotor
