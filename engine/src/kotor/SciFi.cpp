// Remaster sci-fi energy surfaces: which scene texture is a saber blade, a hologram, a force field or a screen
// (see SciFi.h). Retail evidence, from the shipped TPC TXIs and models (swpc_tex_tpa.erf, models.bif):
//   w_lsabre{blue,red,gren,yelo,purp,gold,turq}01   blending additive, decal 1      the blades of w_lghtsbr_00n,
//                                                                                    w_dblsbr_00n, w_shortsbr_00n
//   c_holovandar, c_holododonna, c_holorakata (+ e/h) blending additive, cycle 2x2 the hologram creatures (the
//                                                                                    Ebon Hawk messages m12aa_c05/c06)
//   plc_holoart{1,2,3}b                              blending additive               plc_holoart1/2 (Taris tar_m03ad)
//   plc_rakathol1, plc_rakathol2                     blending additive               plc_rakathol (the Rakatan hologram)
//   plc_starmap14, plc_starmap15, plc_starmap_06     blending additive               plc_starmap (the Star Maps)
//   door_field, door_static                          blending additive, cycle, decal dor_lsi06 (force field door)
//   lun_door_field, lun_door_static, dor_ukn01       blending additive, cycle, decal the Unknown World's doors
//   plc_frcdist01 (water procedure), plc_frcdist02   blending additive               plc_fccage (force cages)
// Screens are lane/emissive's: its classifier flags a self-illuminated screen texture (surface flag 128), and only
// opaque textures named like a screen are added here (lts_screen01, lda_screen01, plc_swscreen, leh_scre0n).

#include "kotor/SciFi.h"

#include "kotor/Formats.h"

#include <algorithm>
#include <cctype>
#include <initializer_list>

namespace ke::kotor {

namespace {

std::string lowerCopy(std::string_view text)
{
    std::string out(text);
    std::transform(out.begin(), out.end(), out.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    return out;
}

bool startsWithAny(std::string_view text, std::initializer_list<std::string_view> prefixes)
{
    return std::any_of(prefixes.begin(), prefixes.end(), [&](std::string_view p) { return text.starts_with(p); });
}

bool containsAny(std::string_view text, std::initializer_list<std::string_view> words)
{
    return std::any_of(words.begin(), words.end(), [&](std::string_view w) { return text.find(w) != std::string_view::npos; });
}

} // namespace

std::string_view energyKindName(EnergyKind kind)
{
    switch (kind) {
    case EnergyKind::Saber: return "saber";
    case EnergyKind::Hologram: return "hologram";
    case EnergyKind::ForceField: return "force_field";
    case EnergyKind::Screen: return "screen";
    default: return "none";
    }
}

bool parseEnergyKind(std::string_view word, EnergyKind& out)
{
    for (const EnergyKind kind : {EnergyKind::None, EnergyKind::Saber, EnergyKind::Hologram, EnergyKind::ForceField,
                                  EnergyKind::Screen}) {
        if (word == energyKindName(kind)) {
            out = kind;
            return true;
        }
    }
    return false;
}

bool SciFiSettings::kindOn(EnergyKind kind) const
{
    switch (kind) {
    case EnergyKind::Saber: return saber.on;
    case EnergyKind::Hologram: return hologram.on;
    case EnergyKind::ForceField: return forceField.on;
    case EnergyKind::Screen: return screen.on;
    default: return false;
    }
}

EnergyKind energyKindOf(std::string_view texture, std::string_view model, bool additive, bool screenFlag)
{
    if (additive) {
        if (texture.starts_with("w_lsabre")) {
            return EnergyKind::Saber;
        }
        if (startsWithAny(texture, {"c_holo", "plc_holoart", "plc_rakathol", "plc_starmap"})
            || containsAny(model, {"holo"})) {
            return EnergyKind::Hologram;
        }
        if (startsWithAny(texture, {"door_field", "door_static", "lun_door_field", "lun_door_static", "dor_ukn01",
                                    "plc_frcdist"})
            || containsAny(model, {"ffield", "fccage", "forcefield"})) {
            return EnergyKind::ForceField;
        }
        return EnergyKind::None;
    }
    if (screenFlag || containsAny(texture, {"screen", "scrn", "monitor"}) || texture.starts_with("leh_scre")) {
        return EnergyKind::Screen;
    }
    return EnergyKind::None;
}

std::vector<EnergyKind> classifySceneEnergy(const Scene& scene, const SciFiSettings& settings,
                                            std::span<const std::uint32_t> surfaceFlags)
{
    const std::size_t count = scene.textures.size();
    std::vector<EnergyKind> out(count, EnergyKind::None);
    if (!settings.enabled) {
        return out;
    }
    // What draws each texture: additive or not, and the first model that does (entities only; rooms have none).
    std::vector<std::uint8_t> additive(count, 0u);
    std::vector<std::uint8_t> opaque(count, 0u);
    std::vector<std::string> model(count);
    const auto note = [&](const TextureBatch& batch, const Mdl* owner) {
        if (batch.texture >= count) {
            return;
        }
        (batch.blend == BlendMode::Additive ? additive : opaque)[batch.texture] = 1u;
        if (owner != nullptr && model[batch.texture].empty()) {
            model[batch.texture] = lowerCopy(owner->name());
        }
    };
    for (const TextureBatch& batch : scene.batches) {
        note(batch, nullptr);
    }
    for (const EntityMesh& mesh : scene.entityMeshes) {
        const Mdl* owner = mesh.attachModel ? mesh.attachModel.get() : mesh.model.get();
        for (const TextureBatch& batch : mesh.batches) {
            note(batch, owner);
        }
    }
    for (std::size_t i = 0; i < count; ++i) {
        const std::string name = lowerCopy(scene.textures[i].name);
        EnergyKind kind = EnergyKind::None;
        const auto listed = std::find_if(settings.textures.begin(), settings.textures.end(),
                                         [&](const auto& entry) { return entry.first == name; });
        if (listed != settings.textures.end()) {
            kind = listed->second;
        } else if (additive[i] != 0u || opaque[i] != 0u) {
            // A texture drawn both ways keeps the additive reading only when no batch draws it opaque.
            const bool onlyAdditive = additive[i] != 0u && opaque[i] == 0u;
            const bool screenFlag = i < surfaceFlags.size() && (surfaceFlags[i] & kSciFiScreenSurfaceFlag) != 0u;
            kind = energyKindOf(name, model[i], onlyAdditive, screenFlag);
        }
        out[i] = settings.kindOn(kind) ? kind : EnergyKind::None;
    }
    return out;
}

} // namespace ke::kotor
