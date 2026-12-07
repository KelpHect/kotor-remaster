#pragma once

// Remaster surface materials (lane materials, docs/remaster/materials.md): what each scene texture is
// (metal, water, glass, polished floor, stone, wood, fabric, skin, foliage, emissive, sky) and the
// roughness / metalness / F0 a physically based lobe needs, without touching any texture image.
//
// Sources, strongest first:
//   1. the user's override file (--remaster-materials, remaster.materials): ours, never game data;
//   2. retail TXI directives: proceduretype water / wateralpha (water), blending additive (emissive),
//      envmaptexture / bumpyshinytexture (a reflective surface; the env map's own name says metal or glass);
//   3. retail MDL data: the trimesh's self-illumination colour (emissive) and the model header's fog flag
//      (sky domes draw without fog);
//   4. retail walkmesh: the surfacemat.2da row of the walkmesh face under an upward-facing render triangle
//      (render trimesh faces carry a material field too, but on shipped rooms it holds 3ds Max material ids,
//      not surfacemat rows: m13aa's sky domes read "Wood", its rocks "Dirt");
//   5. the texture name's tokens (engine inference, marked as such);
//   6. the area's dominant walkmesh surface for room textures still unknown (engine inference).
// The remaster frame only: Classic never reads the table.

#include "kotor/Formats.h"

#include <array>
#include <cstdint>
#include <filesystem>
#include <map>
#include <optional>
#include <string>
#include <vector>

namespace ke::kotor {

enum class SurfaceClass : std::uint8_t {
    Unknown = 0,
    Metal,
    Water,
    Glass,
    Polished,
    Stone,
    Wood,
    Fabric,
    Skin,
    Foliage,
    Emissive,
    Sky,
    Count,
};

const char* surfaceClassName(SurfaceClass surface);
std::optional<SurfaceClass> parseSurfaceClass(const std::string& name);

// Where a texture's class came from (SurfaceMaterial::source).
enum class SurfaceSource : std::uint8_t {
    Default = 0,  // nothing known: the Unknown defaults
    Override,     // the user's override file
    Txi,          // a TXI directive
    Model,        // MDL data (self-illumination, the fog flag)
    Walkmesh,     // surfacemat.2da of the walkmesh face under it
    Name,         // the texture name (inference)
    Area,         // the area's dominant walkmesh surface (inference)
};
const char* surfaceSourceName(SurfaceSource source);

// SurfaceMaterial::flags.
inline constexpr std::uint32_t kSurfaceEnvMasked = 1u;  // retail env map, weight 1 - texel alpha (0046ff70 / 0042e600 0x13)
inline constexpr std::uint32_t kSurfaceEnvOnly = 2u;    // retail env map alone at wateralpha (00470860)
inline constexpr std::uint32_t kSurfaceWaterProc = 4u;  // TXI proceduretype water (animated surface)
inline constexpr std::uint32_t kSurfaceAdditive = 8u;   // TXI blending additive
inline constexpr std::uint32_t kSurfaceBump = 16u;      // TXI bumpmaptexture / bumpyshinytexture
inline constexpr std::uint32_t kSurfaceOverride = 32u;  // some field came from the override file
inline constexpr std::uint32_t kSurfaceSelfLit = 64u;   // MDL self-illumination at 0.5 or more (drawn full bright)
inline constexpr std::uint32_t kSurfaceEmitChroma = 128u; // emission also needs a saturated texel (screens)

// Remaster emission strengths per emitter kind (linear radiance per unit of linear texel colour).
inline constexpr float kEmissiveLightStrength = 6.0f;
inline constexpr float kEmissiveSignStrength = 4.0f;
inline constexpr float kEmissiveScreenStrength = 4.0f;

struct SurfaceMaterial {
    SurfaceClass surface = SurfaceClass::Unknown;
    SurfaceSource source = SurfaceSource::Default;
    float roughness = 0.8f;
    float metalness = 0.0f;
    float f0 = 0.04f;           // dielectric reflectance at normal incidence (metals take the albedo)
    bool reflectsEnv = false;   // retail draws an environment map on it
    float envWeight = 0.0f;     // kSurfaceEnvOnly: wateralpha; else 0 (the per-texel weight is 1 - alpha)
    std::uint32_t flags = 0;
    // Remaster emission (docs/remaster/materials.md "Emission"): the texel's linear colour x strength where its
    // luminance passes the threshold (a soft step), added in HDR and given to the ray traced emissive pass.
    // Strength 0: the surface emits nothing of its own.
    float emissiveStrength = 0.0f;
    float emissiveThreshold = 0.0f;
    std::string evidence;       // what decided it, for the log
};

// The class's base values (roughness, metalness, F0).
SurfaceMaterial surfaceDefaults(SurfaceClass surface);

// What is known about one texture when it is classified.
struct SurfaceEvidence {
    std::string name;            // lower-case resref
    const TxiInfo* txi = nullptr;
    std::string envMapName;      // the env map a batch binds (TXI or the area's default), lower case
    bool envMasked = false;      // some batch draws it with TextureBatch::envMask
    float envOnlyAlpha = -1.0f;  // some batch draws only the env map (water)
    bool additive = false;       // some batch draws it additive
    bool noFog = false;          // every batch of it has the model's fog flag off (sky domes)
    float selfIllum = 0.0f;      // the highest per-batch mean of its vertices' strongest self-illumination channel
    float authoredSelfIllum = 0.0f; // the strongest channel of the MDL self-illumination colour of any batch,
                                    // lightmapped ones too (TextureBatch::selfIllumColour)
    bool lightmapped = false;    // some batch draws it with a lightmap
    bool roomGeometry = false;   // drawn by the area's rooms (not an entity)
    bool drawn = true;           // some batch draws it as its texture (false: only a lightmap / env / bump map)
    // Area-weighted surfacemat.2da votes of the walkmesh under its upward faces (row -> weight).
    std::map<std::uint32_t, float> walkVotes;
    float roomArea = 0.0f;       // the area of its room triangles, every facing (walkVotes' share of it: a floor)
    SurfaceClass areaClass = SurfaceClass::Unknown; // the area's dominant walkmesh class
};

SurfaceMaterial classifySurface(const SurfaceEvidence& evidence);

// The class surfacemat.2da row `row` names (labels of the shipped table), Unknown when it names none.
SurfaceClass surfacematClass(std::uint32_t row);

// User overrides: a JSON object {"textures": {"<resref>": {"class": "metal", "roughness": 0.3,
// "metalness": 1, "f0": 0.04, "reflects_env": true, "emissive_strength": 4, "emissive_threshold": 0.7,
// "emissive_chroma": false}, ...}}. Every field is optional.
struct SurfaceOverride {
    std::optional<SurfaceClass> surface;
    std::optional<float> roughness;
    std::optional<float> metalness;
    std::optional<float> f0;
    std::optional<bool> reflectsEnv;
    std::optional<float> emissiveStrength;  // "emissive_strength" (0 turns emission off)
    std::optional<float> emissiveThreshold; // "emissive_threshold" (texel luminance, 0..1)
    std::optional<bool> emissiveChroma;     // "emissive_chroma": only saturated texels glow (screens)
};
using SurfaceOverrides = std::map<std::string, SurfaceOverride>;
bool parseSurfaceOverrides(const std::string& json, SurfaceOverrides& out, std::string& error);
bool loadSurfaceOverrides(const std::filesystem::path& path, SurfaceOverrides& out, std::string& error);
void applySurfaceOverride(const SurfaceOverride& override, SurfaceMaterial& material);

// One entry per scene texture (Scene::textures order). `evidenceOut`, when given, receives what each was
// classified from (same order; its txi pointers point into `scene`).
std::vector<SurfaceMaterial> classifySceneSurfaces(const Scene& scene, const SurfaceOverrides* overrides,
                                                   std::vector<SurfaceEvidence>* evidenceOut = nullptr);

// The GPU record (shaders/surface_material.glsl SurfaceMaterial, std430, 32 bytes).
struct GpuSurfaceMaterial {
    std::uint32_t surface = 0;  // SurfaceClass
    std::uint32_t flags = 0;    // kSurface*
    float roughness = 0.8f;
    float metalness = 0.0f;
    float f0 = 0.04f;
    float envWeight = 0.0f;
    std::uint32_t source = 0;   // SurfaceSource
    std::uint32_t emission = 0; // half floats: low the emissive strength, high the threshold
};
static_assert(sizeof(GpuSurfaceMaterial) == 32, "GpuSurfaceMaterial must match shaders/surface_material.glsl");
GpuSurfaceMaterial toGpu(const SurfaceMaterial& material);
// A batch's emission this frame where it differs from its texture's record (a lamp's geometry, switched with the
// time of day: docs/remaster/relight.md "Lamps"). Strength 0: dark.
struct EmitterOverride {
    float strength = 0.0f;
    float threshold = 0.0f;
    bool chroma = false;
};

// GpuSurfaceMaterial::emission back to {strength, threshold}.
std::array<float, 2> unpackEmission(std::uint32_t emission);

// The debug view's colour per class (linear RGB), shared by the shader table and the docs.
std::array<float, 3> surfaceDebugColour(SurfaceClass surface);

} // namespace ke::kotor
