#pragma once

// Remaster sci-fi energy surfaces (docs/remaster/scifi.md): lightsaber blades, holograms, force fields and
// computer screens drawn with modern shaders. Opt-in per scene light file (its "scifi" block); Classic never
// reads it. This is the data side: the settings and which scene texture is which kind of energy surface, from
// retail evidence (TXI `blending additive` and the shipped texture / model names).

#include <cstdint>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace ke::kotor {

struct Scene;

enum class EnergyKind : std::uint8_t {
    None = 0,
    Saber = 1,      // a lightsaber blade: w_lsabre<colour>01 (TXI blending additive, decal 1)
    Hologram = 2,   // an additive hologram: c_holo* (Vandar, Dodonna, the Rakatan), plc_holoart*, plc_rakathol*,
                    // plc_starmap's projection, or any additive batch of a model named *holo*
    ForceField = 3, // an additive energy barrier: door_field / door_static (dor_lsi06), lun_door_*, dor_ukn01,
                    // plc_frcdist* (the force cage plc_fccage), or any additive batch of a *ffield* / *fccage* model
    Screen = 4,     // a computer screen: lane/emissive's screen class (its surface flag 128), *screen* / *scrn* /
                    // *monitor* names drawn opaque, or the scene file's list
};

std::string_view energyKindName(EnergyKind kind);

struct SciFiSettings {
    bool enabled = false; // the scene file has a "scifi" block (and did not turn it off)
    struct Saber {
        bool on = true;
        float core = 1.0f;    // the white-hot core's brightness (x the built-in HDR level)
        float glow = 1.0f;    // the coloured falloff's brightness
        float flicker = 1.0f; // the core flicker's depth (shared with the blade's light, render/SaberLights)
        float trail = 1.0f;   // the swing smear's length (in frames of motion; 0 = off)
    } saber;
    struct Hologram {
        bool on = true;
        float intensity = 1.0f;
        float scanlines = 1.0f;
        float jitter = 1.0f;  // the vertex jitter and the interference band's displacement
        float light = 1.0f;   // the light it casts into the scene
    } hologram;
    struct ForceField {
        bool on = true;
        float intensity = 1.0f;
        float edge = 1.0f;    // the fresnel rim and the glow where it meets geometry
    } forceField;
    struct Screen {
        bool on = true;
        float grid = 1.0f;    // the pixel grid at close range
        float flicker = 1.0f; // the refresh shimmer and the mild flicker
    } screen;
    // Texture resrefs (lower case) the file names as one kind, ahead of the built-in rules ("none" removes one).
    std::vector<std::pair<std::string, EnergyKind>> textures;

    bool kindOn(EnergyKind kind) const;
};

// Parses an energy kind word: saber, hologram, force_field, screen, none.
bool parseEnergyKind(std::string_view word, EnergyKind& out);

// What a texture is by the retail rules alone. `texture` and `model` are lower case; `additive` is true when some
// batch draws it additive (TXI blending additive); `screenFlag` when lane/emissive's classifier calls it a screen.
EnergyKind energyKindOf(std::string_view texture, std::string_view model, bool additive, bool screenFlag);

// The lane/emissive surface flag that marks a screen (kSurfaceEmitChroma in kotor/SurfaceMaterial.h there).
inline constexpr std::uint32_t kSciFiScreenSurfaceFlag = 128u;

// One entry per scene texture (Scene::textures order). `surfaceFlags` are the surface table's flags per texture
// (may be shorter or empty). Kinds the settings turn off come back None; everything is None when not enabled.
std::vector<EnergyKind> classifySceneEnergy(const Scene& scene, const SciFiSettings& settings,
                                            std::span<const std::uint32_t> surfaceFlags);

} // namespace ke::kotor
