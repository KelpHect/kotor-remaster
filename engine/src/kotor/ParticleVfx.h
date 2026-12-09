#pragma once

// Remaster effects (lane vfx, docs/remaster/vfx.md): heat haze and the modern rendering of retail's particle
// emitters. Retail's emitters keep their data, spawn rules and timing (kotor/Particles.cpp); this only says how the
// remaster frame draws them and what else they give the frame (short-range lights, density in the haze, heat that
// distorts the air above them). Opt-in per scene through the scene light file's "heat_haze" and "particles" blocks
// (kotor/SceneLight.h); Classic never reads either.

#include "kotor/Formats.h"

#include <cstdint>
#include <optional>
#include <string_view>
#include <vector>

namespace ke::kotor {

// A local heat source: the air above it shimmers (a fire, an engine exhaust).
struct HeatSource {
    Vec3 position;          // the base of the hot column (world)
    float radius = 1.0f;    // metres across the column
    float height = 3.0f;    // metres the column rises
    float strength = 1.0f;  // x the haze's strength
};

// "heat_haze": a screen-space refraction pass on the HDR scene before the upscaler (render/VulkanHeatHaze.h).
struct HeatHazeSettings {
    bool enabled = true;     // a block turns it on unless it says "enabled": false
    float strength = 1.0f;   // the largest shift, in pixels at 1080p (scaled with the render height)
    float height = 4.0f;     // metres: the hot air layer above the ground; the shimmer fades over it
    float distance = 60.0f;  // metres of low path through the layer for full strength (toward the horizon)
    float speed = 1.0f;      // how fast the air rises and boils
    float nearDistance = 6.0f; // metres: no shimmer nearer the eye than this (the player stays crisp)
    std::optional<float> baseHeight; // world z of the hot ground; default the volumetrics' base, else the entry
    bool fires = true;       // fire emitters are heat sources too (with "particles")
    // Lane worlds: the inferior mirage: hot ground far off and seen at a grazing angle mirrors the sky above the
    // horizon as a shimmering, watery band (0 = off .. 1).
    float mirage = 0.0f;
    float mirageAngle = 1.2f;   // degrees below the horizon the band reaches
    float mirageStart = 120.0f; // metres: no mirage nearer (the characters and the near crawler stay crisp)
    // Lane worlds: metres past which the shimmer no longer fades with the seen point's height above the hot ground
    // (the painted backdrop's far ground lies at its own height); 0 = always fades (as before).
    float farDistance = 0.0f;
    std::vector<HeatSource> sources;
};

// One ambient effect of a "particles" block. Deterministic in scene time (recordings repeat exactly).
struct AmbientEffect {
    enum class Type : std::uint8_t {
        Motes,     // dust motes floating in the air, sparkling toward the sun (light shafts)
        Streaks,   // blowing sand or dust: thin streaks low over the ground, along the wind
        Embers,    // glowing embers rising from fire emitters
        Fireflies, // glowing insects wandering near the ground, pulsing, at night
        Devils,    // dust devils: a few slow whirls of sand
        Spores,    // sparse soft motes / spores drifting slowly, seen only where the key light or a lamp reaches them
                   // (the relight shadow cascades: light shafts, moonlight); dark elsewhere
    };
    Type type = Type::Motes;
    float density = 1.0f;          // x the type's typical count
    Vec3 colour{1.0f, 1.0f, 1.0f}; // display colour (each type has its own default)
    bool colourSet = false;
    float size = 0.0f;             // metres; 0 = the type's default
    float radius = 0.0f;           // metres around the eye they fill; 0 = the type's default
    float heightMin = 0.0f;        // metres above the base height (ground)
    float heightMax = 0.0f;        // 0 = the type's default
    float speed = 1.0f;            // x the type's typical speed
    Vec3 wind{1.0f, 0.35f, 0.0f};  // direction (world, horizontal) streaks, motes and devils drift with
    float opacity = 1.0f;
    float night = -1.0f;           // fireflies: full from this night level (Relight.h SkyState::night), -1 = always
    std::optional<float> baseHeight; // world z of the ground; default the heat haze's, the haze's, else the entry
};

// "particles": how the remaster frame draws retail's emitters (render/VulkanScene.cpp, shaders/vfx_particle.frag).
struct ParticleVfxSettings {
    bool enabled = true;
    float soft = 0.6f;       // metres: the depth fade where a sprite meets geometry (0 = hard, retail)
    float lit = 1.0f;        // 0 retail's flat unlit smoke .. 1 lit by the sun, sky and ambient
    float backlight = 1.0f;  // smoke glowing at its thin edges when the sun is behind it
    std::optional<float> sun; // the sun's share on smoke; default 1 with a time of day or a file sun, else 0 (indoors)
    float emissive = 1.6f;   // fire and sparks: HDR gain into bloom (1 = retail)
    float motion = 1.0f;     // curl-noise billowing of smoke inside each sprite (0 = off)
    float sparkBlur = 1.0f / 30.0f; // seconds of shutter: camera-facing sparks stretch along their motion (0 = off)
    // Retail's fireflies (kVfxRetailFirefly): x the emitter's own count, the extras wandering near the originals.
    // Read even with "enabled": false (fireflyDensity), so a scene can thicken its fireflies alone.
    float fireflyDensity = 1.0f;
    // Moths flitting around the file's lamps while they are lit: this many per lamp (0 = none). Read even with
    // "enabled": false, like firefly_density.
    float moths = 0.0f;
    bool lights = true;      // fire and sparks light the scene (short-range lights, the RT light list)
    float lightIntensity = 1.0f;
    float lightRadius = 4.0f; // metres
    float volumetric = 1.0f; // large smoke and steam emitters add density to the haze (0 = off)
    // Ambient effects retail has no emitter for (kotor/ParticleVfx.cpp appendAmbientParticles), drawn by the same
    // particle pipelines: "ambient": [{"type": ...}, ...].
    std::vector<AmbientEffect> ambient;
    // Not a file key: set on the defaults particleVfxForDraw gives a scene without a block, where only retail's
    // fireflies and water spray take the particle pipelines and every other sprite draws as before.
    bool firefliesOnly = false;
};

// What kind of effect an emitter is, from its texture name and blend (retail has no such flag).
enum class ParticleKind : std::uint8_t {
    Other = 0, // drawn as before, soft only
    Smoke = 1, // smoke, dust, steam, mist: lit, billowing, volumetric when large
    Fire = 2,  // fire, flames, embers, plasma: emissive HDR, gives light and heat
    Spark = 3, // sparks: emissive HDR, short light
    Glow = 4,  // other additive sprites (force powers, glows): emissive, no light
};

struct ParticleLook {
    ParticleKind kind = ParticleKind::Other;
    bool lit = false;      // shaded by the scene's light
    bool emissive = false; // HDR gain
    bool billow = false;   // curl-noise UV motion
};

ParticleLook particleLook(std::string_view textureName, BlendMode blend);
// The emitter's blend name as the batch takes it (Particles.cpp makeEmitterBatch).
BlendMode emitterBlend(const std::string& blend);

// Per frame, from the live emitters (world space).
struct ParticleLight {
    Vec3 position;
    Vec3 colour;          // linear-ish display colour x intensity x flicker
    float radius = 4.0f;  // metres
};
struct ParticleVolume {
    Vec3 centre;
    float radius = 1.0f;  // metres
    float density = 0.0f; // extinction per metre at the centre
    Vec3 albedo{1.0f, 1.0f, 1.0f};
};
struct ParticleEmitterSummary {
    ParticleKind kind = ParticleKind::Other;
    Vec3 centre;           // mean particle position
    float extent = 0.0f;   // metres: the spread of the particles plus the sprite size
    Vec3 colour;           // mean start colour
    std::size_t count = 0; // live particles
    float size = 0.0f;     // the start size controller (metres)
};
struct ParticleVfxFrame {
    std::vector<ParticleLight> lights;
    std::vector<ParticleVolume> volumes;
    std::vector<HeatSource> heat;
};

inline constexpr std::size_t kMaxParticleLights = 8;
inline constexpr std::size_t kMaxParticleVolumes = 16;
inline constexpr std::size_t kMaxHeatSources = 16;

// One summary per live sprite emitter (no lightning, no chunks), for the tests and gatherParticleVfx.
std::vector<ParticleEmitterSummary> summariseEmitters(const Scene& scene);
// The lights, haze volumes and heat sources of this frame, nearest the eye first, capped to the limits above.
// Empty unless the scene's light file has a "particles" block (the heat sources: "heat_haze" with "fires").
ParticleVfxFrame gatherParticleVfx(const Scene& scene, Vec3 eye);

// Remaster only: appends the "ambient" effects to Scene::particleMesh (after buildParticleMesh), camera-facing
// quads on the untextured white texture, shaped by vfx_particle.frag (TextureBatch::vfxKind). Does nothing
// without a "particles" block with "ambient" entries.
void appendAmbientParticles(Scene& scene, Vec3 eye, Vec3 forward, Vec3 up);

// Remaster only, after buildParticleMesh: retail's camera-facing spark sprites become streaks along their motion
// across the view (the path of the last `sparkBlur` seconds, head at the particle). Does nothing without a
// "particles" block.
void stretchSparks(Scene& scene, Vec3 eye);

// Retail's bug / firefly emitters (node named bug* or firefl*, e.g. kas_m23aa bugs09, bugs11): Particles.cpp tags
// their sprite batches TextureBatch::vfxKind = kVfxRetailFirefly (Classic never reads it); the remaster particle
// shader draws them as tiny warm glowing points with a slow blink instead of retail's white flare discs.
inline constexpr std::uint8_t kVfxRetailFirefly = 11;
bool isRetailFireflyEmitter(const EmitterInstance& emitter);
// Retail's falling-water spray and splash sprites (texture name with waves, spray, splash, waterfall or foam; manm26ac
// lma_waves02 along the channel partitions): tagged kVfxRetailSpray, drawn as soft round white mist on the remaster
// particle pipelines (no hard sprite edge where they cut the water).
inline constexpr std::uint8_t kVfxRetailSpray = 12;
bool isWaterSprayTexture(std::string_view textureName);
// What the remaster particle pass draws with: the scene file's "particles" block, else (a scene with retail
// fireflies or water spray) defaults that restyle only those (firefliesOnly); null when neither.
const ParticleVfxSettings* particleVfxForDraw(const Scene& scene);
// The file's "firefly_density" (its "particles" block, enabled or not), else 1.
float fireflyDensity(const Scene& scene);
// Remaster only, after buildParticleMesh. Retail's bug emitters are fountains that throw their flares straight out
// at 2 m/s for 3 s (kas_m23aa bugs*: velocity 2, spread 360, lifeExp 3), which reads as fast spinning bursts. Here
// they only anchor a swarm: their own sprites are not drawn, and each emitter gets birthrate x lifeExp x
// fireflyDensity fireflies of ours, each on a smooth wander (about 0.2-0.5 m/s) around its own home within a few
// metres of the emitter, flashing on its own rhythm (a 0.5-2 s glow-up and fade, then a long dark gap; some
// cycles stay dark). Deterministic in Scene::clock. The sprites are at least `minPixels` across at 1080 lines (room
// for the shader's core and halo; fovYDegrees the camera's). Also the file's "moths": small pale insects flitting
// around each lit lamp, lit by it. Classic never calls it.
void shapeRetailFireflies(Scene& scene, Vec3 eye, Vec3 forward, Vec3 up, float fovYDegrees, float minPixels = 24.0f);
// The file's "moths" (its "particles" block, enabled or not), else 0.
float mothsPerLamp(const Scene& scene);

// The settings of the scene's file, or null.
const HeatHazeSettings* sceneHeatHaze(const Scene& scene);
const ParticleVfxSettings* sceneParticleVfx(const Scene& scene);

} // namespace ke::kotor
