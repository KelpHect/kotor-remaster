#pragma once

// Remaster water (docs/remaster/water.md): a scene light file's "water" block replaces retail's water and its surf
// planes with the renderer's own surface (render/VulkanWater.h). This half is data only: the file's settings, which
// scene textures are hidden, and the water bodies (a height and a top-down mask each) the renderer draws. Classic
// never reads it: the file applies only in the remaster frame.

#include "kotor/Formats.h"
#include "kotor/SurfaceMaterial.h"

#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace ke::kotor {

struct WaterSettings {
    bool enabled = true;
    // Hidden: every texture the material table classes as Water (unless hide_water_class is false), and the
    // file's names (case-insensitive; a trailing * matches a prefix).
    bool hideWaterClass = true;
    std::vector<std::string> hide;
    std::vector<std::string> keep; // never hidden (a Water-class waterfall the surface should not replace)
    // Bodies: one per height of the hidden Water-class surfaces (auto_bodies), plus the file's own.
    struct Body {
        float height = 0.0f;
        float minX = 0.0f;
        float minY = 0.0f;
        float maxX = 0.0f;
        float maxY = 0.0f;
        bool infinite = false; // the open sea out to the horizon (no rectangle)
        float waves = -1.0f;   // the waves' share on this body, 0 (still) .. 1; below 0: by its size (calm_area)
    };
    bool autoBodies = true;
    std::vector<Body> bodies;
    float margin = 4.0f;     // metres an automatic body's mask grows past the hidden mesh (under the shore)
    // Small and sheltered water is nearly still: an automatic body smaller than this (square metres) keeps only
    // area / calm_area of the waves (at least 5 %), and the ripples fade toward a third. The open sea keeps them all.
    float calmArea = 5000.0f;
    // Metres of water depth the shoreline wanders by (noise, slowly lapping), so the waterline never follows the
    // ground mesh's straight edges.
    float shoreJitter = 0.05f;
    // Optics (colours display-referred like the file's other colours).
    Vec3 shallowColour{0.30f, 0.90f, 0.85f}; // the in-scattered colour where the water is thin
    Vec3 deepColour{0.02f, 0.16f, 0.30f};    // and where it is deep
    Vec3 absorption{0.45f, 0.09f, 0.06f};    // per metre (red goes first: turquoise, then blue)
    float scattering = 1.0f;                 // scales the in-scattered light
    float refraction = 1.0f;                 // screen-space refraction offset
    float reflection = 1.0f;                 // scales the reflected light
    float roughness = 0.03f;                 // the sun glint's lobe
    float subsurface = 1.0f;                 // light through the wave crests toward the sun
    float turbidity = 0.6f;                  // per metre: how fast the floor fades into the water's own colour
    float reflectionBlur = 1.0f;             // blurs the reflection with the ripples (0: a sharp mirror)
    // Waves: a Gerstner sum around the wind, and fine ripples.
    float windDirection = 270.0f;            // degrees on the area's compass the waves travel toward (0 = +Y)
    float windSpeed = 5.0f;                  // m/s: the ripples' speed and the spread of directions
    float waveHeight = 0.18f;                // metres, the largest wave's amplitude
    float wavelength = 9.0f;                 // metres, the longest wave
    float choppiness = 0.7f;                 // 0..1 Gerstner steepness
    float detail = 1.0f;                     // ripple normal strength
    float detailScale = 1.0f;                // ripple size (larger = bigger ripples)
    float speed = 1.0f;                      // time scale
    // Foam.
    float foam = 1.0f;                       // overall
    float shoreFoamWidth = 1.2f;             // metres of water depth the shore foam fades over
    float crestFoam = 0.4f;                  // on the highest crests
    // The beach: the swash runs up the ground this far above the rest level (a thin sheet with lace foam), and the
    // ground stays darker (wet) up to wet_sand above it.
    float swash = 0.0f;                      // metres of run-up (0: none)
    float wetSand = 0.0f;                    // metres above the rest level the ground reads wet (0: none)
};

struct WaterBody {
    float height = 0.0f;
    float minX = 0.0f;
    float minY = 0.0f;
    float maxX = 0.0f;
    float maxY = 0.0f;
    bool infinite = false;
    int mask = -1;           // layer in WaterLayout::masks, or -1: the whole rectangle
    float area = 0.0f;       // square metres of hidden mesh (automatic bodies)
    float waves = 1.0f;      // the waves' share on this body (WaterSettings::calmArea)
};

inline constexpr std::uint32_t kWaterMaskSize = 256;
inline constexpr std::size_t kMaxWaterBodies = 4;

struct WaterLayout {
    std::vector<std::uint8_t> hiddenTextures; // per scene texture: 1 = not drawn
    std::vector<WaterBody> bodies;            // at most kMaxWaterBodies
    std::vector<std::uint8_t> masks;          // kWaterMaskSize^2 bytes per masked body, 255 = water
    std::uint32_t materialTexture = UINT32_MAX; // a hidden Water-class texture: its material record
    std::vector<std::string> hiddenNames;     // for the log
};

// `name` against a hide pattern (case-insensitive; "foo*" matches a prefix).
bool waterNameMatches(std::string_view name, std::string_view pattern);
// Per scene texture: the share of its triangles' area (room and entity meshes) steeper than 45 degrees, 0 without any.
std::vector<float> standingShare(const Scene& scene);
// Per scene texture: 1 for a translucent wash that lies flat (every batch alpha blended, showing what is behind it,
// without a cutout test, at most a fifth of its area steeper than 45 degrees, room geometry only, and most of it within
// 60 cm above another flat room surface: a shade cloth over a street is matter), such as unk_m41aa's lun_sand02
// painted over the beach about 11 cm above the sand. It is paint, not matter: it casts no sun shadow and stops
// no ray (a wash floating over the ground would shadow and occlude the whole shore in the relit frame).
std::vector<std::uint8_t> translucentWashTextures(const Scene& scene);
// The textures not drawn while the water runs: the file's names, and the Water class where it mostly lies flat
// (standing water, falls and fountain sheets, stays). `materials` is the material table (classifySceneSurfaces),
// one per scene texture.
std::vector<std::uint8_t> hiddenWaterTextures(const Scene& scene, const WaterSettings& water,
                                              const std::vector<SurfaceMaterial>& materials);
// The water bodies: the file's, then the hidden Water-class room surfaces grouped by height (flat triangles only),
// largest first, each with a top-down mask grown by the margin.
WaterLayout buildWaterLayout(const Scene& scene, const WaterSettings& water,
                             const std::vector<SurfaceMaterial>& materials);

} // namespace ke::kotor
