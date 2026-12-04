#include "kotor/SurfaceMaterial.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <fstream>
#include <limits>
#include <sstream>
#include <unordered_map>

namespace ke::kotor {

namespace {

std::string lowerCopy(std::string text)
{
    for (char& ch : text) {
        ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
    }
    return text;
}

bool containsAny(const std::string& text, std::initializer_list<const char*> tokens)
{
    for (const char* token : tokens) {
        if (text.find(token) != std::string::npos) {
            return true;
        }
    }
    return false;
}

// The part of a resref that names the thing: area textures start with a three-letter set prefix and an
// underscore ("lda_flr11": Dantooine, "lhr_wall01": Endar Spire), which carries no material.
std::string nameStem(const std::string& name)
{
    const std::size_t underscore = name.find('_');
    return underscore != std::string::npos && underscore <= 3u ? name.substr(underscore + 1u) : name;
}

// Engine inference from the name (source Name). Ordered: the first family that matches wins.
// Creature and NPC textures (entities only; Name inference). KotOR's model names: P[MF]H* player heads,
// P[MF]B* player bodies (clothing, armour), N_<name>H* NPC heads, N_COMM* / COMM_* commoner clothing,
// C_DRD* droids, C_* other creatures.
SurfaceClass entityClassFromName(const std::string& name)
{
    const bool player = name.size() >= 3u && name[0] == 'p' && (name[1] == 'm' || name[1] == 'f');
    if (name.starts_with("c_drd") || name.starts_with("n_astro") || name.find("droid") != std::string::npos) {
        return SurfaceClass::Metal;
    }
    if (player && name[2] == 'h') {
        return SurfaceClass::Skin;
    }
    if (player && name[2] == 'b') {
        return SurfaceClass::Fabric;
    }
    if (name.starts_with("n_comm") || name.starts_with("comm_")) {
        return SurfaceClass::Fabric;
    }
    if (name.starts_with("twilek_") || name.find("head") != std::string::npos) {
        return SurfaceClass::Skin;
    }
    if (name.starts_with("n_") || name.starts_with("p_")) {
        // P_<name>H01: party member heads (p_carthh01), P_<name>B*: their bodies (p_carthbb01).
        // N_<name>H, N_<name>H01: a head; anything else an NPC body (clothing).
        std::size_t end = name.size();
        while (end > 2u && std::isdigit(static_cast<unsigned char>(name[end - 1u])) != 0) {
            --end;
        }
        return end > 2u && name[end - 1u] == 'h' ? SurfaceClass::Skin : SurfaceClass::Fabric;
    }
    if (name.starts_with("c_")) {
        return SurfaceClass::Skin; // creature hides
    }
    return SurfaceClass::Unknown;
}

SurfaceClass classFromName(const std::string& name)
{
    const std::string stem = nameStem(name);
    if (containsAny(stem, {"water", "ocean", "pool", "wave"})) {
        return SurfaceClass::Water;
    }
    if (containsAny(stem, {"sky", "cloud", "stars", "nebula", "planet"})) {
        return SurfaceClass::Sky;
    }
    if (containsAny(stem, {"glass", "window", "wndw"})) {
        return SurfaceClass::Glass;
    }
    if (containsAny(stem, {"leaf", "leav", "grass", "ivy", "fern", "tree", "bush", "plant", "moss", "vine", "palm",
                           "frond", "shrub", "flower", "weed", "foliage"})) {
        return SurfaceClass::Foliage;
    }
    if (containsAny(stem, {"wood", "bark", "plank", "log0", "branch", "trunk"})) {
        return SurfaceClass::Wood;
    }
    if (containsAny(stem, {"cloth", "rug", "carpet", "fabric", "backpack", "sack", "tapestry", "banner", "curtain", "flag",
                           "tent", "cushion", "pillow", "blanket", "robe"})) {
        return SurfaceClass::Fabric;
    }
    if (containsAny(stem, {"metal", "steel", "iron", "pipe", "grate", "panl", "panel", "tech", "hull", "vent",
                           "duct", "rail", "fighter", "hawk", "machine", "console", "comp", "pnl", "droid",
                           "door", "dor0", "locker", "lker", "datapad"})) {
        return SurfaceClass::Metal;
    }
    if (containsAny(stem, {"rock", "stone", "brick", "marble", "cliff", "cobble", "boulder", "dirt", "sand", "mud",
                           "gravel", "ground", "cave"})) {
        return SurfaceClass::Stone;
    }
    return SurfaceClass::Unknown;
}

// ---- a small JSON reader (objects, arrays, strings, numbers, true / false / null) -----------------------
struct JsonValue {
    enum class Kind { Null, Bool, Number, String, Array, Object } kind = Kind::Null;
    bool boolean = false;
    double number = 0.0;
    std::string text;
    std::vector<JsonValue> items;
    std::vector<std::pair<std::string, JsonValue>> members;
};

class JsonReader {
public:
    explicit JsonReader(const std::string& text) : text_(text) {}

    bool parse(JsonValue& out, std::string& error)
    {
        if (!value(out, 0)) {
            error = concatError();
            return false;
        }
        skip();
        if (at_ != text_.size()) {
            why_ = "text after the top-level value";
            error = concatError();
            return false;
        }
        return true;
    }

private:
    std::string concatError() const
    {
        std::size_t line = 1;
        for (std::size_t i = 0; i < std::min(at_, text_.size()); ++i) {
            line += text_[i] == '\n' ? 1u : 0u;
        }
        return "line " + std::to_string(line) + ": " + why_;
    }

    void skip()
    {
        while (at_ < text_.size() && std::isspace(static_cast<unsigned char>(text_[at_])) != 0) {
            ++at_;
        }
    }

    bool literal(const char* word)
    {
        const std::size_t length = std::char_traits<char>::length(word);
        if (text_.compare(at_, length, word) != 0) {
            why_ = std::string("expected ") + word;
            return false;
        }
        at_ += length;
        return true;
    }

    bool string(std::string& out)
    {
        if (at_ >= text_.size() || text_[at_] != '"') {
            why_ = "expected a string";
            return false;
        }
        ++at_;
        while (at_ < text_.size() && text_[at_] != '"') {
            char ch = text_[at_++];
            if (ch == '\\') {
                if (at_ >= text_.size()) {
                    break;
                }
                const char escaped = text_[at_++];
                switch (escaped) {
                case 'n': ch = '\n'; break;
                case 't': ch = '\t'; break;
                case 'r': ch = '\r'; break;
                case 'b': ch = '\b'; break;
                case 'f': ch = '\f'; break;
                case 'u':
                    // Resrefs and class names are ASCII: a \u escape keeps its low byte.
                    if (at_ + 4u > text_.size()) {
                        why_ = "short \\u escape";
                        return false;
                    }
                    ch = static_cast<char>(std::strtol(text_.substr(at_ + 2u, 2u).c_str(), nullptr, 16));
                    at_ += 4u;
                    break;
                default: ch = escaped; break;
                }
            }
            out += ch;
        }
        if (at_ >= text_.size()) {
            why_ = "unterminated string";
            return false;
        }
        ++at_;
        return true;
    }

    bool value(JsonValue& out, int depth)
    {
        if (depth > 32) {
            why_ = "nested too deep";
            return false;
        }
        skip();
        if (at_ >= text_.size()) {
            why_ = "unexpected end";
            return false;
        }
        const char ch = text_[at_];
        if (ch == '{') {
            out.kind = JsonValue::Kind::Object;
            ++at_;
            skip();
            if (at_ < text_.size() && text_[at_] == '}') {
                ++at_;
                return true;
            }
            for (;;) {
                skip();
                std::string key;
                if (!string(key)) {
                    return false;
                }
                skip();
                if (at_ >= text_.size() || text_[at_] != ':') {
                    why_ = "expected ':'";
                    return false;
                }
                ++at_;
                JsonValue member;
                if (!value(member, depth + 1)) {
                    return false;
                }
                out.members.emplace_back(std::move(key), std::move(member));
                skip();
                if (at_ < text_.size() && text_[at_] == ',') {
                    ++at_;
                    continue;
                }
                if (at_ < text_.size() && text_[at_] == '}') {
                    ++at_;
                    return true;
                }
                why_ = "expected ',' or '}'";
                return false;
            }
        }
        if (ch == '[') {
            out.kind = JsonValue::Kind::Array;
            ++at_;
            skip();
            if (at_ < text_.size() && text_[at_] == ']') {
                ++at_;
                return true;
            }
            for (;;) {
                JsonValue item;
                if (!value(item, depth + 1)) {
                    return false;
                }
                out.items.push_back(std::move(item));
                skip();
                if (at_ < text_.size() && text_[at_] == ',') {
                    ++at_;
                    continue;
                }
                if (at_ < text_.size() && text_[at_] == ']') {
                    ++at_;
                    return true;
                }
                why_ = "expected ',' or ']'";
                return false;
            }
        }
        if (ch == '"') {
            out.kind = JsonValue::Kind::String;
            return string(out.text);
        }
        if (ch == 't' || ch == 'f') {
            out.kind = JsonValue::Kind::Bool;
            out.boolean = ch == 't';
            return literal(ch == 't' ? "true" : "false");
        }
        if (ch == 'n') {
            return literal("null");
        }
        const char* begin = text_.c_str() + at_;
        char* end = nullptr;
        out.number = std::strtod(begin, &end);
        if (end == begin) {
            why_ = "expected a value";
            return false;
        }
        out.kind = JsonValue::Kind::Number;
        at_ += static_cast<std::size_t>(end - begin);
        return true;
    }

    const std::string& text_;
    std::size_t at_ = 0;
    std::string why_;
};

float clamp01(double value)
{
    return static_cast<float>(std::clamp(value, 0.0, 1.0));
}

} // namespace

const char* surfaceClassName(SurfaceClass surface)
{
    switch (surface) {
    case SurfaceClass::Metal: return "metal";
    case SurfaceClass::Water: return "water";
    case SurfaceClass::Glass: return "glass";
    case SurfaceClass::Polished: return "polished";
    case SurfaceClass::Stone: return "stone";
    case SurfaceClass::Wood: return "wood";
    case SurfaceClass::Fabric: return "fabric";
    case SurfaceClass::Skin: return "skin";
    case SurfaceClass::Foliage: return "foliage";
    case SurfaceClass::Emissive: return "emissive";
    case SurfaceClass::Sky: return "sky";
    default: return "unknown";
    }
}

std::optional<SurfaceClass> parseSurfaceClass(const std::string& name)
{
    const std::string wanted = lowerCopy(name);
    for (std::uint8_t i = 0; i < static_cast<std::uint8_t>(SurfaceClass::Count); ++i) {
        if (wanted == surfaceClassName(static_cast<SurfaceClass>(i))) {
            return static_cast<SurfaceClass>(i);
        }
    }
    return std::nullopt;
}

const char* surfaceSourceName(SurfaceSource source)
{
    switch (source) {
    case SurfaceSource::Override: return "override";
    case SurfaceSource::Txi: return "txi";
    case SurfaceSource::Model: return "model";
    case SurfaceSource::Walkmesh: return "walkmesh";
    case SurfaceSource::Name: return "name";
    case SurfaceSource::Area: return "area";
    default: return "default";
    }
}

SurfaceMaterial surfaceDefaults(SurfaceClass surface)
{
    // Measured dielectric F0 values (water 0.02, glass and stone 0.04, skin 0.028, fabric ~0.03); roughness
    // is the engine's choice per class. Metals take their F0 from the albedo (metalness 1).
    SurfaceMaterial m;
    m.surface = surface;
    switch (surface) {
    case SurfaceClass::Metal: m.roughness = 0.35f; m.metalness = 1.0f; m.f0 = 0.04f; break;
    case SurfaceClass::Water: m.roughness = 0.05f; m.f0 = 0.02f; break;
    case SurfaceClass::Glass: m.roughness = 0.05f; m.f0 = 0.04f; break;
    case SurfaceClass::Polished: m.roughness = 0.2f; m.f0 = 0.05f; break;
    case SurfaceClass::Stone: m.roughness = 0.85f; m.f0 = 0.04f; break;
    case SurfaceClass::Wood: m.roughness = 0.7f; m.f0 = 0.04f; break;
    case SurfaceClass::Fabric: m.roughness = 0.95f; m.f0 = 0.03f; break;
    case SurfaceClass::Skin: m.roughness = 0.55f; m.f0 = 0.028f; break;
    case SurfaceClass::Foliage: m.roughness = 0.6f; m.f0 = 0.03f; break;
    case SurfaceClass::Emissive: m.roughness = 0.5f; m.f0 = 0.04f; break;
    case SurfaceClass::Sky: m.roughness = 1.0f; m.f0 = 0.0f; break;
    default: m.roughness = 0.8f; m.f0 = 0.04f; break;
    }
    return m;
}

SurfaceClass surfacematClass(std::uint32_t row)
{
    // surfacemat.2da (2da.bif) labels: 0 NotDefined, 1 Dirt, 2 Obscuring, 3 Grass, 4 Stone, 5 Wood, 6 Water,
    // 7 Nonwalk, 8 Transparent, 9 Carpet, 10 Metal, 11 Puddles, 12 Swamp, 13 Mud, 14 Leaves, 15 Lava,
    // 16 BottomlessPit, 17 DeepWater, 18 Door, 19 NonWalkGrass, 30 Trigger. Dirt and mud are rough ground,
    // stone's lobe; the ones that name no surface (NotDefined, Obscuring, Nonwalk, Transparent, Door, pits,
    // triggers) vote for nothing.
    switch (row) {
    case 1: case 4: case 13: return SurfaceClass::Stone;
    case 3: case 14: case 19: return SurfaceClass::Foliage;
    case 5: return SurfaceClass::Wood;
    case 6: case 11: case 12: case 17: return SurfaceClass::Water;
    case 9: return SurfaceClass::Fabric;
    case 10: return SurfaceClass::Metal;
    case 15: return SurfaceClass::Emissive;
    default: return SurfaceClass::Unknown;
    }
}

SurfaceMaterial classifySurface(const SurfaceEvidence& e)
{
    const TxiInfo noTxi;
    const TxiInfo& txi = e.txi != nullptr ? *e.txi : noTxi;
    const auto make = [](SurfaceClass surface, SurfaceSource source, std::string why) {
        SurfaceMaterial m = surfaceDefaults(surface);
        m.source = source;
        m.evidence = std::move(why);
        return m;
    };
    // The walkmesh's dominant class and its share of the votes.
    SurfaceClass walkClass = SurfaceClass::Unknown;
    float walkShare = 0.0f;
    float walkTotal = 0.0f;
    {
        std::array<float, static_cast<std::size_t>(SurfaceClass::Count)> byClass{};
        for (const auto& [row, weight] : e.walkVotes) {
            const SurfaceClass surface = surfacematClass(row);
            if (surface != SurfaceClass::Unknown) {
                byClass[static_cast<std::size_t>(surface)] += weight;
                walkTotal += weight;
            }
        }
        for (std::size_t i = 0; i < byClass.size(); ++i) {
            if (walkTotal > 0.0f && byClass[i] / walkTotal > walkShare) {
                walkShare = byClass[i] / walkTotal;
                walkClass = static_cast<SurfaceClass>(i);
            }
        }
    }
    const bool walkDecides = walkClass != SurfaceClass::Unknown && walkShare >= 0.5f && walkTotal >= 0.25f;
    const std::string walkWhy = walkDecides
        ? std::string("walkmesh ") + surfaceClassName(walkClass) + " " + std::to_string(static_cast<int>(walkShare * 100.0f)) + "%"
        : std::string();

    const std::string envName = !e.envMapName.empty() ? e.envMapName
        : lowerCopy(!txi.envMap.empty() ? txi.envMap : txi.bumpyShiny);
    const bool envMapped = e.envMasked || !envName.empty();
    std::uint32_t flags = (e.envMasked ? kSurfaceEnvMasked : 0u) | (e.envOnlyAlpha >= 0.0f ? kSurfaceEnvOnly : 0u)
        | (txi.procedure == TxiInfo::Procedure::Water ? kSurfaceWaterProc : 0u)
        | (txi.blending == TxiInfo::Blend::Additive || e.additive ? kSurfaceAdditive : 0u)
        | (!txi.bumpMap.empty() || !txi.bumpyShiny.empty() ? kSurfaceBump : 0u);

    SurfaceClass named = classFromName(e.name);
    if (named == SurfaceClass::Unknown && !e.roomGeometry) {
        named = entityClassFromName(e.name);
    }
    SurfaceMaterial m;
    if (!e.drawn) {
        m = make(SurfaceClass::Unknown, SurfaceSource::Default, "not drawn as a surface (lightmap, env or bump map)");
    } else if (containsAny(envName, {"window", "glass"})) {
        // envmaptexture window: the shipped window panes (lts_win04, lsi_bact03), additive or not.
        m = make(SurfaceClass::Glass, SurfaceSource::Txi, "txi env " + envName);
    } else if (txi.procedure == TxiInfo::Procedure::Water || txi.waterAlpha >= 0.0f || e.envOnlyAlpha >= 0.0f) {
        // TXI proceduretype water, or wateralpha (retail 00470860 draws the env map alone at that alpha).
        m = make(SurfaceClass::Water, SurfaceSource::Txi,
                 txi.procedure == TxiInfo::Procedure::Water ? "txi proceduretype water" : "txi wateralpha");
    } else if ((flags & kSurfaceAdditive) != 0u) {
        // TXI blending additive (0047af70: SRC_ALPHA / ONE): light added to the frame, a glow.
        m = make(SurfaceClass::Emissive, SurfaceSource::Txi, "txi blending additive");
    } else if (e.noFog && e.roomGeometry) {
        // The model header's fog flag off on area geometry: KotOR's sky domes.
        m = make(SurfaceClass::Sky, SurfaceSource::Model, "mdl no fog (sky dome)");
    } else if (e.selfIllum >= 0.5f && containsAny(nameStem(e.name), {"lit", "lite", "light", "lamp", "glow", "sign", "screen", "neon"})) {
        // KotOR sets a white self-illumination on many meshes that only draw full bright (lhr_wall07, droids,
        // swords): it marks a light only together with a light's name (lhr_lit01, lma_light06, lma_msign01).
        m = make(SurfaceClass::Emissive, SurfaceSource::Model, "mdl self-illumination, light name");
    } else if (envMapped) {
        // envmaptexture / bumpyshinytexture: retail adds the map at 1 - texel alpha (0046ff70, combiner 0x13
        // of 0042e600). The map's own name, then the walkmesh, then the texture name say what reflects.
        const std::string why = "txi env " + (envName.empty() ? std::string("(model)") : envName);
        if (containsAny(envName, {"metal"})) {
            m = make(SurfaceClass::Metal, SurfaceSource::Txi, why);
        } else if (containsAny(envName, {"window", "glass"})) {
            m = make(SurfaceClass::Glass, SurfaceSource::Txi, why);
        } else if (named == SurfaceClass::Skin || named == SurfaceClass::Fabric) {
            m = make(named, SurfaceSource::Name, why + ", name"); // cm_specmap on heads: a skin sheen
        } else if (walkDecides && walkClass == SurfaceClass::Metal) {
            m = make(SurfaceClass::Metal, SurfaceSource::Walkmesh, why + ", " + walkWhy);
        } else if (walkDecides) {
            m = make(SurfaceClass::Polished, SurfaceSource::Walkmesh, why + ", " + walkWhy);
        } else if (e.roomGeometry && e.areaClass == SurfaceClass::Metal && named == SurfaceClass::Unknown) {
            m = make(SurfaceClass::Metal, SurfaceSource::Area, why + ", area walkmesh metal");
        } else if (named == SurfaceClass::Metal || named == SurfaceClass::Glass) {
            m = make(named, SurfaceSource::Name, why + ", name");
        } else {
            m = make(SurfaceClass::Polished, SurfaceSource::Txi, why);
        }
        // A retail-reflective surface is smoother than its class's default.
        m.roughness = std::min(m.roughness, m.surface == SurfaceClass::Metal ? 0.25f : 0.15f);
    } else if (named != SurfaceClass::Unknown) {
        // A name that says what the thing is (bark, rock, leaf, grate) beats the ground under it: tree trunks
        // stand on grass, rocks in it.
        m = make(named, SurfaceSource::Name, "name");
    } else if (walkDecides) {
        m = make(walkClass, SurfaceSource::Walkmesh, walkWhy);
    } else if ((e.roomGeometry || e.name.starts_with("plc_"))
               && (e.areaClass == SurfaceClass::Metal || e.areaClass == SurfaceClass::Stone
                   || e.areaClass == SurfaceClass::Wood)) {
        m = make(e.areaClass, SurfaceSource::Area, std::string("area walkmesh ") + surfaceClassName(e.areaClass));
    } else {
        m = make(SurfaceClass::Unknown, SurfaceSource::Default, "no evidence");
    }
    if (m.surface == SurfaceClass::Metal && !envMapped && (e.roomGeometry || e.name.starts_with("plc_"))) {
        // Metal by inference only (the walkmesh, the area, the name): retail gave it no environment map, so it is a
        // painted panel over metal (the Endar Spire's white walls and ceilings), not bare metal: a dielectric
        // lobe, satin. Bare metal is what retail made shiny (CM_baremetal, gunmetal).
        m.metalness = 0.0f;
        m.roughness = 0.5f;
        m.f0 = 0.04f;
        m.evidence += ", painted (no retail env map)";
    }
    m.reflectsEnv = envMapped || m.surface == SurfaceClass::Water;
    m.envWeight = e.envOnlyAlpha >= 0.0f ? e.envOnlyAlpha : txi.waterAlpha >= 0.0f ? txi.waterAlpha : 0.0f;
    m.flags = flags | (e.selfIllum >= 0.5f ? kSurfaceSelfLit : 0u);
    return m;
}

bool parseSurfaceOverrides(const std::string& json, SurfaceOverrides& out, std::string& error)
{
    JsonValue root;
    if (!JsonReader(json).parse(root, error)) {
        return false;
    }
    if (root.kind != JsonValue::Kind::Object) {
        error = "the top level is not an object";
        return false;
    }
    const JsonValue* textures = nullptr;
    for (const auto& [key, value] : root.members) {
        if (key == "textures") {
            textures = &value;
        }
    }
    if (textures == nullptr || textures->kind != JsonValue::Kind::Object) {
        error = "no \"textures\" object";
        return false;
    }
    for (const auto& [resref, entry] : textures->members) {
        if (entry.kind != JsonValue::Kind::Object) {
            error = "textures." + resref + " is not an object";
            return false;
        }
        SurfaceOverride override;
        for (const auto& [field, value] : entry.members) {
            const bool number = value.kind == JsonValue::Kind::Number;
            if (field == "class" && value.kind == JsonValue::Kind::String) {
                override.surface = parseSurfaceClass(value.text);
                if (!override.surface) {
                    error = "textures." + resref + ".class: unknown class \"" + value.text + "\"";
                    return false;
                }
            } else if (field == "roughness" && number) {
                override.roughness = clamp01(value.number);
            } else if ((field == "metalness" || field == "metal") && number) {
                override.metalness = clamp01(value.number);
            } else if (field == "f0" && number) {
                override.f0 = clamp01(value.number);
            } else if (field == "reflects_env" && value.kind == JsonValue::Kind::Bool) {
                override.reflectsEnv = value.boolean;
            } else if (field.empty() || field[0] != '_') { // "_comment" and other "_" keys are notes
                error = "textures." + resref + "." + field + ": unknown field or wrong type";
                return false;
            }
        }
        out[lowerCopy(resref)] = override;
    }
    return true;
}

bool loadSurfaceOverrides(const std::filesystem::path& path, SurfaceOverrides& out, std::string& error)
{
    std::ifstream file(path, std::ios::binary);
    if (!file) {
        error = "cannot open " + path.string();
        return false;
    }
    std::ostringstream text;
    text << file.rdbuf();
    if (!parseSurfaceOverrides(text.str(), out, error)) {
        error = path.string() + ": " + error;
        return false;
    }
    return true;
}

void applySurfaceOverride(const SurfaceOverride& override, SurfaceMaterial& material)
{
    if (override.surface) {
        const SurfaceMaterial base = surfaceDefaults(*override.surface);
        material.surface = base.surface;
        material.roughness = base.roughness;
        material.metalness = base.metalness;
        material.f0 = base.f0;
    }
    if (override.roughness) {
        material.roughness = *override.roughness;
    }
    if (override.metalness) {
        material.metalness = *override.metalness;
    }
    if (override.f0) {
        material.f0 = *override.f0;
    }
    if (override.reflectsEnv) {
        material.reflectsEnv = *override.reflectsEnv;
    }
    material.source = SurfaceSource::Override;
    material.flags |= kSurfaceOverride;
    material.evidence = "override (was " + material.evidence + ")";
}

std::vector<SurfaceMaterial> classifySceneSurfaces(const Scene& scene, const SurfaceOverrides* overrides)
{
    const std::size_t count = scene.textures.size();
    std::vector<SurfaceEvidence> evidence(count);
    std::vector<std::uint32_t> batches(count, 0u);
    std::vector<std::uint32_t> foglessBatches(count, 0u);
    for (std::size_t i = 0; i < count; ++i) {
        evidence[i].name = lowerCopy(scene.textures[i].name);
        evidence[i].txi = &scene.textures[i].txi;
        evidence[i].drawn = false;
    }

    // The walkmesh in a 2 m grid over x, y (each facet in every cell its bounds touch).
    constexpr float kCell = 2.0f;
    std::unordered_map<std::uint64_t, std::vector<std::uint32_t>> grid;
    const auto cellKey = [](int x, int y) {
        return (static_cast<std::uint64_t>(static_cast<std::uint32_t>(x)) << 32) | static_cast<std::uint32_t>(y);
    };
    std::map<SurfaceClass, float> areaVotes;
    for (std::uint32_t f = 0; f < scene.collision.size(); ++f) {
        const CollisionFacet& facet = scene.collision[f];
        if (facet.a >= scene.collisionVertices.size() || facet.b >= scene.collisionVertices.size()
            || facet.c >= scene.collisionVertices.size()) {
            continue;
        }
        const Vec3 a = scene.collisionVertices[facet.a];
        const Vec3 b = scene.collisionVertices[facet.b];
        const Vec3 c = scene.collisionVertices[facet.c];
        const int x0 = static_cast<int>(std::floor(std::min({a.x, b.x, c.x}) / kCell));
        const int x1 = static_cast<int>(std::floor(std::max({a.x, b.x, c.x}) / kCell));
        const int y0 = static_cast<int>(std::floor(std::min({a.y, b.y, c.y}) / kCell));
        const int y1 = static_cast<int>(std::floor(std::max({a.y, b.y, c.y}) / kCell));
        if (x1 - x0 > 64 || y1 - y0 > 64) {
            continue;
        }
        for (int x = x0; x <= x1; ++x) {
            for (int y = y0; y <= y1; ++y) {
                grid[cellKey(x, y)].push_back(f);
            }
        }
        const SurfaceClass surface = surfacematClass(facet.surface);
        if (surface != SurfaceClass::Unknown) {
            areaVotes[surface] += 0.5f * length(cross(b - a, c - a));
        }
    }
    SurfaceClass areaClass = SurfaceClass::Unknown;
    float best = 0.0f;
    for (const auto& [surface, weight] : areaVotes) {
        if (weight > best) {
            best = weight;
            areaClass = surface;
        }
    }
    // The surfacemat row of the walkmesh facet right under p (within `reach` of its plane), or none.
    const auto walkSurfaceAt = [&](Vec3 p, float reach) -> std::optional<std::uint32_t> {
        const auto found = grid.find(cellKey(static_cast<int>(std::floor(p.x / kCell)),
                                             static_cast<int>(std::floor(p.y / kCell))));
        if (found == grid.end()) {
            return std::nullopt;
        }
        std::optional<std::uint32_t> hit;
        float nearest = reach;
        for (const std::uint32_t f : found->second) {
            const CollisionFacet& facet = scene.collision[f];
            const Vec3 a = scene.collisionVertices[facet.a];
            const Vec3 b = scene.collisionVertices[facet.b];
            const Vec3 c = scene.collisionVertices[facet.c];
            const float d = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
            if (std::fabs(d) < 1e-8f) {
                continue;
            }
            const float u = ((p.x - a.x) * (c.y - a.y) - (c.x - a.x) * (p.y - a.y)) / d;
            const float v = ((b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y)) / d;
            if (u < -1e-4f || v < -1e-4f || u + v > 1.0001f) {
                continue;
            }
            const float z = a.z + u * (b.z - a.z) + v * (c.z - a.z);
            if (std::fabs(z - p.z) <= nearest) {
                nearest = std::fabs(z - p.z);
                hit = facet.surface;
            }
        }
        return hit;
    };

    const auto noteBatch = [&](const TextureBatch& batch, const std::vector<SceneVertex>& vertices,
                               const std::vector<std::uint32_t>& indices, bool room) {
        if (batch.texture >= count) {
            return;
        }
        SurfaceEvidence& e = evidence[batch.texture];
        ++batches[batch.texture];
        e.drawn = true;
        foglessBatches[batch.texture] += batch.noFog ? 1u : 0u;
        e.roomGeometry = e.roomGeometry || room;
        e.envMasked = e.envMasked || batch.envMask;
        e.additive = e.additive || batch.blend == BlendMode::Additive;
        if (batch.envOnlyAlpha >= 0.0f) {
            e.envOnlyAlpha = std::max(e.envOnlyAlpha, batch.envOnlyAlpha);
        }
        if (batch.envmap < count && e.envMapName.empty()) {
            e.envMapName = lowerCopy(scene.textures[batch.envmap].name);
        }
        const std::size_t end = std::min<std::size_t>(static_cast<std::size_t>(batch.firstIndex) + batch.indexCount,
                                                      indices.size());
        float selfLit = 0.0f;
        std::size_t sampled = 0;
        for (std::size_t i = batch.firstIndex; i + 2u < end; i += 3u) {
            const std::uint32_t ia = indices[i];
            const std::uint32_t ib = indices[i + 1u];
            const std::uint32_t ic = indices[i + 2u];
            if (ia >= vertices.size() || ib >= vertices.size() || ic >= vertices.size()) {
                continue;
            }
            const SceneVertex& va = vertices[ia];
            if (sampled < 64u && !batch.unlit) {
                selfLit += std::max({va.selfIllum.x, va.selfIllum.y, va.selfIllum.z});
                ++sampled;
            }
            if (!room || batch.blend == BlendMode::Additive) {
                continue;
            }
            const Vec3 n = cross(vertices[ib].position - va.position, vertices[ic].position - va.position);
            const float area2 = length(n);
            if (area2 < 1e-6f || n.z / area2 < 0.7f) {
                continue; // walls and ceilings stand on nothing
            }
            const Vec3 centre = (va.position + vertices[ib].position + vertices[ic].position) * (1.0f / 3.0f);
            if (const auto row = walkSurfaceAt(centre, 0.3f)) {
                e.walkVotes[*row] += 0.5f * area2;
            }
        }
        // The mean strongest channel at 0.5 (rm-rt's emissive threshold) glows; small values are light floors,
        // and a few lit vertices (a droid's lamp) do not make the whole texture glow.
        if (sampled > 0u) {
            e.selfIllum = std::max(e.selfIllum, selfLit / static_cast<float>(sampled));
        }
    };
    for (const TextureBatch& batch : scene.batches) {
        noteBatch(batch, scene.vertices, scene.indices, true);
    }
    for (const EntityMesh& mesh : scene.entityMeshes) {
        for (const TextureBatch& batch : mesh.batches) {
            noteBatch(batch, mesh.vertices, mesh.indices, false);
        }
    }

    std::vector<SurfaceMaterial> out(count);
    for (std::size_t i = 0; i < count; ++i) {
        SurfaceEvidence& e = evidence[i];
        e.noFog = batches[i] > 0u && foglessBatches[i] == batches[i];
        e.areaClass = areaClass;
        out[i] = classifySurface(e);
        if (overrides != nullptr) {
            if (const auto found = overrides->find(e.name); found != overrides->end()) {
                applySurfaceOverride(found->second, out[i]);
            }
        }
    }
    return out;
}

GpuSurfaceMaterial toGpu(const SurfaceMaterial& material)
{
    GpuSurfaceMaterial gpu;
    gpu.surface = static_cast<std::uint32_t>(material.surface);
    gpu.flags = material.flags;
    gpu.roughness = material.roughness;
    gpu.metalness = material.metalness;
    gpu.f0 = material.f0;
    gpu.envWeight = material.reflectsEnv ? std::max(material.envWeight, 0.0f) : 0.0f;
    gpu.source = static_cast<std::uint32_t>(material.source);
    if (!material.reflectsEnv) {
        gpu.flags &= ~(kSurfaceEnvMasked | kSurfaceEnvOnly);
    }
    return gpu;
}

std::array<float, 3> surfaceDebugColour(SurfaceClass surface)
{
    switch (surface) {
    case SurfaceClass::Metal: return {0.75f, 0.75f, 0.85f};    // steel grey-blue
    case SurfaceClass::Water: return {0.0f, 0.35f, 1.0f};      // blue
    case SurfaceClass::Glass: return {0.0f, 1.0f, 1.0f};       // cyan
    case SurfaceClass::Polished: return {1.0f, 0.0f, 1.0f};    // magenta
    case SurfaceClass::Stone: return {0.55f, 0.4f, 0.25f};     // brown-grey
    case SurfaceClass::Wood: return {0.9f, 0.5f, 0.0f};        // orange
    case SurfaceClass::Fabric: return {0.6f, 0.0f, 0.9f};      // purple
    case SurfaceClass::Skin: return {1.0f, 0.75f, 0.6f};       // peach
    case SurfaceClass::Foliage: return {0.0f, 0.8f, 0.0f};     // green
    case SurfaceClass::Emissive: return {1.0f, 1.0f, 0.0f};    // yellow
    case SurfaceClass::Sky: return {0.55f, 0.8f, 1.0f};        // light blue
    default: return {1.0f, 0.0f, 0.0f};                        // red: unknown
    }
}

} // namespace ke::kotor
