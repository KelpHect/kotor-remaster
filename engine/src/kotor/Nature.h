#pragma once

// Remaster vegetation (lane nature, docs/remaster/nature.md): wind on foliage, dense area grass and the foliage
// light terms. Data only: the scene light file's "nature" block and the grass it builds from retail's own blades.
// The renderer (render/VulkanScene.cpp, shaders/nature_wind.glsl, nature_shade.glsl) animates and shades it.
// Remaster only, and only for a scene light file with the block: Classic never reads it.

#include "kotor/Formats.h"

#include <cstdint>
#include <map>
#include <optional>
#include <string>
#include <vector>

namespace ke::kotor {

// How a foliage texture moves (the vertex shader's class, nature_wind.glsl).
enum class NatureSway : std::uint8_t {
    None = 0,    // stays still
    Rooted = 1,  // held at its lowest point: canopies, palms, bushes, cards standing on the ground
    Hanging = 2, // held at its highest point: vines, hanging moss
    Grass = 3,   // the area grass blades built here (the renderer never picks it for other surfaces)
};
const char* natureSwayName(NatureSway sway);

// One texture's rule from the file's "textures" map (lower-case resref keys).
struct NatureTextureRule {
    NatureSway sway = NatureSway::Rooted;
    float flex = 1.0f; // amplitude scale (0.5 stiff, 2 very supple: palm fronds)
};

// The file's "nature": { ... } block. Every key is optional.
struct NatureSettings {
    // Wind. Azimuth on the area's compass like the sun's (0 = +Y, 90 = +X): where the wind blows TO. Without
    // a strength the area's WindPower (ARE, retail 00605260: 0, 1 or 2) gives it: 0.35, 0.7 or 1.05.
    float windAzimuth = 45.0f;       // retail's grass wind blows along (1, 1, 0)
    std::optional<float> windStrength; // 0 calm .. 1 a fresh breeze .. 2 a gale
    float gustiness = 0.6f;          // 0 a steady push .. 1 strong gusts rolling across the area
    float gustSpeed = 6.0f;          // m/s: how fast a gust front travels downwind
    // Amplitudes (scales of the built-in values).
    float trunk = 1.0f;              // the whole plant leaning and swinging (slow)
    float branch = 1.0f;             // branch flutter (medium)
    float leaf = 1.0f;               // leaf jitter (fast, tiny)
    float grassBend = 1.0f;          // grass blades
    // Foliage light (relight path, nature_shade.glsl).
    float translucency = 0.6f;       // sun through back-lit leaves and blades
    float sheen = 0.05f;             // soft specular sheen on leaves (blades: none)
    // Area grass (retail's blades, CAurTriangleBin): `density` x as many, drawn out to `distance`.
    bool grass = true;
    float grassDensity = 3.0f;       // blades per retail blade (1 .. 8)
    float grassDistance = 250.0f;    // metres, where the field ends (retail draws 30)
    float grassNear = 25.0f;         // metres of full density; past it fewer, wider blades (the distance LOD)
    float grassHeight = 1.0f;        // scales the blade height (Grass_QuadSize)
    float grassGroundBlend = 0.5f;   // how far up the blade the ground colour reaches (share of its height)
    float grassRootAo = 0.3f;        // darkening at the roots (0 .. 1)
    float grassCover = 0.0f;         // short ground-cover blades per retail blade (0 .. 6), under the tall tufts
    float grassCoverHeight = 0.3f;   // their height, a share of the retail blade's (0.1 .. 1)
    float grassFlowers = 0.0f;       // share of the dense blades that flower: their tips take the flower colour
    float grassFlowerHue = 270.0f;   // the flowers' hue in degrees (270: lavender, Dantooine's meadows)
    // Per texture: the sway class and flex, over the automatic pick (material table class foliage).
    std::map<std::string, NatureTextureRule> textures;
};

// The wind the frame uses: direction (unit, xy), strength. Falls back to the area's WindPower.
struct NatureWind {
    Vec2 direction{0.70710678f, 0.70710678f};
    float strength = 0.0f;
};
NatureWind natureWind(const NatureSettings& settings, const Scene& scene);

// The blade data the nature grass vertices carry (nature_wind.glsl reads it, then draws the blade with no tint:
// vTint = (0, 0, 0, alpha)): in SceneVertex::selfIllum x the height fraction (0 root, 1 tip), y the blade's random
// (0..1, which also gives its yaw), z the blade's height (m); in SceneVertex::normal xy the ground normal's (z is
// rebuilt) and z the corner's signed half width along the blade.
//
// Within each batch the blades are sorted by their random: the distance LOD keeps the blades whose random is under
// its share, so a far batch draws only the first ones (VulkanScene::natureGrassIndices). Each blade is two
// triangles each way round, drawn culled, so the blade always faces the eye and keeps the ground's normal.
//
// Builds the dense grass from retail's blades (Material.cpp addGrass): every retail blade stays and gains
// `grassDensity - 1` neighbours scattered around it on its ground plane, with its texture quarter and lightmap
// uv; the retail grass batches are emptied (index count 0) and its CPU sway stops (GrassField::bins cleared).
// The new batches draw alpha-tested and solid (they write depth and motion), out to `grassDistance`, every blade
// of a bin in one batch.
// Returns the number of blades built.
std::size_t buildNatureGrass(Scene& scene, const NatureSettings& settings);

// A blade's yaw (radians) from its random; nature_wind.glsl natureGrassShape computes the same.
float natureGrassTurn(float random);

// The distance LOD: the share of a bin's blades left at `distance` metres from the eye (all out to `nearDistance`,
// then nearDistance / distance); nature_wind.glsl natureGrassShape computes the same.
float natureGrassShare(float distance, float nearDistance);

// The automatic rule of a texture the material table calls foliage (name tokens: vines and moss hang, palm
// fronds are supple), before the file's own rules.
NatureTextureRule natureRuleOfName(const std::string& lowerName);

} // namespace ke::kotor
