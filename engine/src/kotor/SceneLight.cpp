// Remaster per-scene lighting override: the JSON reader and the data-level apply (see SceneLight.h).

#include "kotor/SceneLight.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>
#include <fstream>
#include <map>
#include <memory>
#include <sstream>
#include <system_error>
#include <variant>

namespace ke::kotor {

namespace {

// ---- a small JSON reader: objects, arrays, numbers, strings, booleans, null --------------------------------

struct JsonValue;
using JsonObject = std::vector<std::pair<std::string, JsonValue>>;
using JsonArray = std::vector<JsonValue>;

struct JsonValue {
    std::variant<std::nullptr_t, bool, double, std::string, std::shared_ptr<JsonArray>, std::shared_ptr<JsonObject>> value;
    bool isNull() const { return std::holds_alternative<std::nullptr_t>(value); }
    const double* number() const { return std::get_if<double>(&value); }
    const bool* boolean() const { return std::get_if<bool>(&value); }
    const std::string* string() const { return std::get_if<std::string>(&value); }
    const JsonArray* array() const
    {
        const auto* p = std::get_if<std::shared_ptr<JsonArray>>(&value);
        return p != nullptr ? p->get() : nullptr;
    }
    const JsonObject* object() const
    {
        const auto* p = std::get_if<std::shared_ptr<JsonObject>>(&value);
        return p != nullptr ? p->get() : nullptr;
    }
};

class JsonReader {
public:
    explicit JsonReader(std::string_view text) : text_(text) {}

    bool parse(JsonValue& out, std::string& error)
    {
        if (!value(out, 0)) {
            error = error_;
            return false;
        }
        skip();
        if (at_ != text_.size()) {
            error = where("text after the end of the document");
            return false;
        }
        return true;
    }

private:
    std::string where(const std::string& what) const
    {
        std::size_t line = 1;
        std::size_t column = 1;
        for (std::size_t i = 0; i < at_ && i < text_.size(); ++i) {
            if (text_[i] == '\n') {
                ++line;
                column = 1;
            } else {
                ++column;
            }
        }
        std::ostringstream out;
        out << "line " << line << " column " << column << ": " << what;
        return out.str();
    }
    bool fail(const std::string& what)
    {
        if (error_.empty()) {
            error_ = where(what);
        }
        return false;
    }
    void skip()
    {
        while (at_ < text_.size()) {
            const char c = text_[at_];
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') {
                ++at_;
            } else if (c == '/' && at_ + 1 < text_.size() && text_[at_ + 1] == '/') {
                // Line comments: our own authored files carry notes.
                while (at_ < text_.size() && text_[at_] != '\n') {
                    ++at_;
                }
            } else {
                break;
            }
        }
    }
    bool literal(std::string_view word)
    {
        if (text_.substr(at_, word.size()) != word) {
            return false;
        }
        at_ += word.size();
        return true;
    }
    bool string(std::string& out)
    {
        ++at_; // opening quote
        while (at_ < text_.size()) {
            const char c = text_[at_++];
            if (c == '"') {
                return true;
            }
            if (c == '\\') {
                if (at_ >= text_.size()) {
                    break;
                }
                const char e = text_[at_++];
                switch (e) {
                case '"': out.push_back('"'); break;
                case '\\': out.push_back('\\'); break;
                case '/': out.push_back('/'); break;
                case 'n': out.push_back('\n'); break;
                case 't': out.push_back('\t'); break;
                case 'r': out.push_back('\r'); break;
                case 'b': out.push_back('\b'); break;
                case 'f': out.push_back('\f'); break;
                default: return fail("unsupported escape in a string");
                }
                continue;
            }
            out.push_back(c);
        }
        return fail("unterminated string");
    }
    bool value(JsonValue& out, int depth)
    {
        if (depth > 32) {
            return fail("nested too deep");
        }
        skip();
        if (at_ >= text_.size()) {
            return fail("unexpected end of the document");
        }
        const char c = text_[at_];
        if (c == '{') {
            ++at_;
            auto object = std::make_shared<JsonObject>();
            skip();
            if (at_ < text_.size() && text_[at_] == '}') {
                ++at_;
                out.value = object;
                return true;
            }
            while (true) {
                skip();
                if (at_ >= text_.size() || text_[at_] != '"') {
                    return fail("expected a key in quotes");
                }
                std::string key;
                if (!string(key)) {
                    return false;
                }
                skip();
                if (at_ >= text_.size() || text_[at_] != ':') {
                    return fail("expected ':' after a key");
                }
                ++at_;
                JsonValue item;
                if (!value(item, depth + 1)) {
                    return false;
                }
                for (const auto& [existing, ignored] : *object) {
                    if (existing == key) {
                        return fail("key \"" + key + "\" given twice");
                    }
                }
                object->emplace_back(std::move(key), std::move(item));
                skip();
                if (at_ < text_.size() && text_[at_] == ',') {
                    ++at_;
                    continue;
                }
                if (at_ < text_.size() && text_[at_] == '}') {
                    ++at_;
                    out.value = object;
                    return true;
                }
                return fail("expected ',' or '}'");
            }
        }
        if (c == '[') {
            ++at_;
            auto array = std::make_shared<JsonArray>();
            skip();
            if (at_ < text_.size() && text_[at_] == ']') {
                ++at_;
                out.value = array;
                return true;
            }
            while (true) {
                JsonValue item;
                if (!value(item, depth + 1)) {
                    return false;
                }
                array->push_back(std::move(item));
                skip();
                if (at_ < text_.size() && text_[at_] == ',') {
                    ++at_;
                    continue;
                }
                if (at_ < text_.size() && text_[at_] == ']') {
                    ++at_;
                    out.value = array;
                    return true;
                }
                return fail("expected ',' or ']'");
            }
        }
        if (c == '"') {
            std::string text;
            if (!string(text)) {
                return false;
            }
            out.value = std::move(text);
            return true;
        }
        if (literal("true")) {
            out.value = true;
            return true;
        }
        if (literal("false")) {
            out.value = false;
            return true;
        }
        if (literal("null")) {
            out.value = nullptr;
            return true;
        }
        if (c == '-' || c == '+' || c == '.' || std::isdigit(static_cast<unsigned char>(c)) != 0) {
            const std::string token(text_.substr(at_, std::min<std::size_t>(64, text_.size() - at_)));
            char* end = nullptr;
            const double number = std::strtod(token.c_str(), &end);
            if (end == token.c_str() || !std::isfinite(number)) {
                return fail("not a finite number");
            }
            at_ += static_cast<std::size_t>(end - token.c_str());
            out.value = number;
            return true;
        }
        return fail("unexpected character");
    }

    std::string_view text_;
    std::size_t at_ = 0;
    std::string error_;
};

// ---- the schema --------------------------------------------------------------------------------------------

class Schema {
public:
    explicit Schema(std::string& error) : error_(error) {}

    bool fail(const std::string& path, const std::string& what)
    {
        if (error_.empty()) {
            error_ = path + ": " + what;
        }
        return false;
    }
    bool number(const JsonValue& v, const std::string& path, float lo, float hi, float& out)
    {
        const double* n = v.number();
        if (n == nullptr) {
            return fail(path, "expected a number");
        }
        if (*n < lo || *n > hi) {
            std::ostringstream range;
            range << "out of range " << lo << " .. " << hi;
            return fail(path, range.str());
        }
        out = static_cast<float>(*n);
        return true;
    }
    bool optionalNumber(const JsonValue& v, const std::string& path, float lo, float hi, std::optional<float>& out)
    {
        if (v.isNull()) {
            out.reset();
            return true;
        }
        float value = 0.0f;
        if (!number(v, path, lo, hi, value)) {
            return false;
        }
        out = value;
        return true;
    }
    bool boolean(const JsonValue& v, const std::string& path, bool& out)
    {
        const bool* b = v.boolean();
        if (b == nullptr) {
            return fail(path, "expected true or false");
        }
        out = *b;
        return true;
    }
    bool vec3(const JsonValue& v, const std::string& path, float lo, float hi, Vec3& out)
    {
        const JsonArray* a = v.array();
        if (a == nullptr || a->size() != 3) {
            return fail(path, "expected [x, y, z]");
        }
        float c[3]{};
        for (std::size_t i = 0; i < 3; ++i) {
            if (!number((*a)[i], path + "[" + std::to_string(i) + "]", lo, hi, c[i])) {
                return false;
            }
        }
        out = {c[0], c[1], c[2]};
        return true;
    }
    // Calls `field` for each key; unknown keys fail. `colour` and `color` are the same key.
    template <typename Field>
    bool object(const JsonValue& v, const std::string& path, Field&& field)
    {
        const JsonObject* o = v.object();
        if (o == nullptr) {
            return fail(path, "expected an object");
        }
        for (const auto& [rawKey, item] : *o) {
            const std::string key = rawKey == "color" ? std::string("colour") : rawKey;
            if (key.starts_with("_") || key == "comment") {
                continue; // notes for the author
            }
            bool known = true;
            if (!field(key, item, path + "." + key, known)) {
                return false;
            }
            if (!known) {
                return fail(path + "." + rawKey, "unknown key");
            }
        }
        return true;
    }

private:
    std::string& error_;
};

constexpr float kBig = 1.0e6f;
constexpr float kColourMax = 64.0f;

} // namespace

bool SceneLight::Grade::neutral() const
{
    const auto same = [](Vec3 a, float b) { return a.x == b && a.y == b && a.z == b; };
    return same(lift, 0.0f) && same(gamma, 1.0f) && same(gain, 1.0f) && temperature == 0.0f && tint == 0.0f
        && saturation == 1.0f && contrast == 1.0f;
}

std::optional<Vec3> SceneLight::sunDirection() const
{
    if (!sun.azimuth || !sun.elevation) {
        return std::nullopt;
    }
    constexpr float kRadians = 3.14159265358979323846f / 180.0f;
    const float azimuth = *sun.azimuth * kRadians;
    const float elevation = *sun.elevation * kRadians;
    return Vec3{std::sin(azimuth) * std::cos(elevation), std::cos(azimuth) * std::cos(elevation), std::sin(elevation)};
}

bool SceneLight::needsComposite() const
{
    if (exposure != 0.0f || !grade.neutral() || sky.enabled || horizon.enabled || !sky.suns.empty() || sky.clouds.enabled) {
        return true;
    }
    return std::any_of(lights.begin(), lights.end(), [](const Light& light) { return light.relight; });
}

bool SceneLight::appliesTo(const std::string& sceneModule) const
{
    return module.empty()
        || std::equal(module.begin(), module.end(), sceneModule.begin(), sceneModule.end(), [](char a, char b) {
               return std::tolower(static_cast<unsigned char>(a)) == std::tolower(static_cast<unsigned char>(b));
           });
}

bool parseSceneLight(std::string_view json, SceneLight& out, std::string& error)
{
    error.clear();
    JsonValue root;
    if (!JsonReader(json).parse(root, error)) {
        return false;
    }
    SceneLight light;
    Schema s(error);
    const bool ok = s.object(root, "$", [&](const std::string& key, const JsonValue& v, const std::string& path, bool& known) {
        if (key == "version") {
            float version = 0.0f;
            return s.number(v, path, 1.0f, 1.0f, version);
        }
        if (key == "module") {
            if (v.string() == nullptr) {
                return s.fail(path, "expected a string");
            }
            light.module = *v.string();
            return true;
        }
        if (key == "exposure") {
            return s.number(v, path, -8.0f, 8.0f, light.exposure);
        }
        if (key == "gi_strength") {
            return s.number(v, path, 0.0f, 4.0f, light.giStrength);
        }
        if (key == "sun") {
            light.hasSun = true;
            const bool sunOk = s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                SceneLight::Sun& sun = light.sun;
                if (k == "azimuth") {
                    return s.optionalNumber(f, p, -360.0f, 360.0f, sun.azimuth);
                }
                if (k == "elevation") {
                    return s.optionalNumber(f, p, -10.0f, 90.0f, sun.elevation);
                }
                if (k == "colour") {
                    Vec3 c;
                    if (!s.vec3(f, p, 0.0f, kColourMax, c)) {
                        return false;
                    }
                    sun.colour = c;
                    return true;
                }
                if (k == "intensity") {
                    return s.number(f, p, 0.0f, kColourMax, sun.intensity);
                }
                kn = false;
                return true;
            });
            if (sunOk && light.sun.azimuth.has_value() != light.sun.elevation.has_value()) {
                return s.fail(path, "azimuth and elevation go together");
            }
            return sunOk;
        }
        if (key == "ambient") {
            light.hasAmbient = true;
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "colour") {
                    Vec3 c;
                    if (!s.vec3(f, p, 0.0f, kColourMax, c)) {
                        return false;
                    }
                    light.ambient.colour = c;
                    return true;
                }
                if (k == "intensity") {
                    return s.number(f, p, 0.0f, kColourMax, light.ambient.intensity);
                }
                kn = false;
                return true;
            });
        }
        if (key == "fog") {
            light.hasFog = true;
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                SceneLight::Fog& fog = light.fog;
                if (k == "enabled") {
                    bool on = false;
                    if (!s.boolean(f, p, on)) {
                        return false;
                    }
                    fog.enabled = on;
                    return true;
                }
                if (k == "colour") {
                    Vec3 c;
                    if (!s.vec3(f, p, 0.0f, 1.0f, c)) {
                        return false;
                    }
                    fog.colour = c;
                    return true;
                }
                if (k == "near") {
                    return s.optionalNumber(f, p, 0.0f, kBig, fog.nearDistance);
                }
                if (k == "far") {
                    return s.optionalNumber(f, p, 0.01f, kBig, fog.farDistance);
                }
                if (k == "density") {
                    return s.number(f, p, 0.01f, 100.0f, fog.density);
                }
                kn = false;
                return true;
            });
        }
        if (key == "grade") {
            light.hasGrade = true;
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                SceneLight::Grade& g = light.grade;
                if (k == "lift") {
                    return s.vec3(f, p, -1.0f, 1.0f, g.lift);
                }
                if (k == "gamma") {
                    return s.vec3(f, p, 0.1f, 10.0f, g.gamma);
                }
                if (k == "gain") {
                    return s.vec3(f, p, 0.0f, 10.0f, g.gain);
                }
                if (k == "temperature") {
                    return s.number(f, p, -1.0f, 1.0f, g.temperature);
                }
                if (k == "tint") {
                    return s.number(f, p, -1.0f, 1.0f, g.tint);
                }
                if (k == "saturation") {
                    return s.number(f, p, 0.0f, 4.0f, g.saturation);
                }
                if (k == "contrast") {
                    return s.number(f, p, 0.25f, 4.0f, g.contrast);
                }
                kn = false;
                return true;
            });
        }
        if (key == "lights") {
            const JsonArray* list = v.array();
            if (list == nullptr) {
                return s.fail(path, "expected an array of lights");
            }
            if (list->size() > 64) {
                return s.fail(path, "at most 64 lights");
            }
            for (std::size_t i = 0; i < list->size(); ++i) {
                SceneLight::Light one;
                bool hasPosition = false;
                const std::string at = path + "[" + std::to_string(i) + "]";
                const bool lightOk = s.object((*list)[i], at, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                    if (k == "type") {
                        const std::string* type = f.string();
                        if (type == nullptr || (*type != "point" && *type != "spot")) {
                            return s.fail(p, "expected \"point\" or \"spot\"");
                        }
                        one.spot = *type == "spot";
                        return true;
                    }
                    if (k == "position") {
                        hasPosition = true;
                        return s.vec3(f, p, -kBig, kBig, one.position);
                    }
                    if (k == "colour") {
                        return s.vec3(f, p, 0.0f, kColourMax, one.colour);
                    }
                    if (k == "radius") {
                        return s.number(f, p, 0.05f, 1000.0f, one.radius);
                    }
                    if (k == "intensity") {
                        return s.number(f, p, 0.0f, kColourMax, one.intensity);
                    }
                    if (k == "casts_shadow") {
                        return s.boolean(f, p, one.castsShadow);
                    }
                    if (k == "direction") {
                        if (!s.vec3(f, p, -kBig, kBig, one.direction)) {
                            return false;
                        }
                        if (length(one.direction) < 1e-6f) {
                            return s.fail(p, "a zero direction");
                        }
                        one.direction = normalize(one.direction);
                        return true;
                    }
                    if (k == "cone") {
                        return s.number(f, p, 1.0f, 89.0f, one.coneDegrees);
                    }
                    if (k == "softness") {
                        return s.number(f, p, 0.0f, 1.0f, one.softness);
                    }
                    if (k == "volumetric") {
                        return s.boolean(f, p, one.volumetric);
                    }
                    if (k == "relight") {
                        return s.boolean(f, p, one.relight);
                    }
                    if (k == "on_at_night") {
                        return s.boolean(f, p, one.onAtNight);
                    }
                    if (k == "on_at") {
                        return s.optionalNumber(f, p, -90.0f, 90.0f, one.onAt);
                    }
                    if (k == "spread") {
                        return s.number(f, p, 0.0f, 30.0f, one.spread);
                    }
                    if (k == "warmup") {
                        const std::string* kind = f.string();
                        if (kind == nullptr || (*kind != "ramp" && *kind != "flicker")) {
                            return s.fail(p, "expected \"ramp\" or \"flicker\"");
                        }
                        one.warmup = *kind == "flicker" ? SceneLight::Light::Warmup::Flicker : SceneLight::Light::Warmup::Ramp;
                        return true;
                    }
                    if (k == "warmup_span") {
                        return s.number(f, p, 0.01f, 30.0f, one.warmupSpan);
                    }
                    if (k == "flicker") {
                        return s.number(f, p, 0.0f, 1.0f, one.flicker);
                    }
                    if (k == "flicker_speed") {
                        return s.number(f, p, 0.05f, 10.0f, one.flickerSpeed);
                    }
                    if (k == "emissive_textures") {
                        const JsonArray* list = f.array();
                        if (list == nullptr) {
                            return s.fail(p, "expected a list of texture names");
                        }
                        for (std::size_t i = 0; i < list->size(); ++i) {
                            const std::string* name = (*list)[i].string();
                            if (name == nullptr || name->empty()) {
                                return s.fail(p + "[" + std::to_string(i) + "]", "expected a texture name");
                            }
                            std::string lower = *name;
                            for (char& ch : lower) {
                                ch = static_cast<char>(std::tolower(static_cast<unsigned char>(ch)));
                            }
                            one.emissiveTextures.push_back(lower);
                        }
                        return true;
                    }
                    if (k == "emissive_radius") {
                        return s.number(f, p, 0.0f, 50.0f, one.emissiveRadius);
                    }
                    if (k == "emissive_strength") {
                        return s.number(f, p, 0.0f, 64.0f, one.emissiveStrength);
                    }
                    if (k == "emissive_threshold") {
                        return s.number(f, p, 0.0f, 1.0f, one.emissiveThreshold);
                    }
                    if (k == "emissive_chroma") {
                        return s.boolean(f, p, one.emissiveChroma);
                    }
                    if (k == "haze") {
                        return s.number(f, p, 0.0f, 16.0f, one.haze);
                    }
                    if (k == "source") {
                        SceneLight::Light::Source& src = one.source.emplace();
                        return s.object(f, p, [&](const std::string& sk, const JsonValue& sf, const std::string& sp, bool& skn) {
                            if (sk == "size") {
                                const JsonArray* pair = sf.array();
                                if (pair == nullptr || pair->size() != 2) {
                                    return s.fail(sp, "expected [width, height] in metres");
                                }
                                return s.number((*pair)[0], sp + "[0]", 0.005f, 4.0f, src.width)
                                    && s.number((*pair)[1], sp + "[1]", 0.005f, 4.0f, src.height);
                            }
                            if (sk == "luminance") {
                                return s.number(sf, sp, 0.0f, 1000.0f, src.luminance);
                            }
                            if (sk == "glare") {
                                return s.number(sf, sp, 0.0f, 16.0f, src.glare);
                            }
                            if (sk == "glare_size") {
                                return s.number(sf, sp, 0.05f, 20.0f, src.glareSize);
                            }
                            if (sk == "streak") {
                                return s.number(sf, sp, 0.0f, 16.0f, src.streak);
                            }
                            if (sk == "streak_length") {
                                return s.number(sf, sp, 0.0f, 1.0f, src.streakLength);
                            }
                            if (sk == "facing") {
                                return s.number(sf, sp, 1.0f, 180.0f, src.facing);
                            }
                            if (sk == "side") {
                                return s.number(sf, sp, 0.0f, 1.0f, src.side);
                            }
                            if (sk == "offset") {
                                return s.number(sf, sp, -1.0f, 1.0f, src.offset);
                            }
                            skn = false;
                            return true;
                        });
                    }
                    kn = false;
                    return true;
                });
                if (!lightOk) {
                    return false;
                }
                if (!hasPosition) {
                    return s.fail(at, "a light needs a position");
                }
                light.lights.push_back(one);
            }
            return true;
        }
        if (key == "volumetrics") {
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                SceneLight::Volumetrics& vol = light.volumetrics;
                if (k == "enabled") {
                    bool on = false;
                    if (!s.boolean(f, p, on)) {
                        return false;
                    }
                    vol.enabled = on;
                    return true;
                }
                if (k == "density") {
                    return s.number(f, p, 0.0f, 1.0f, vol.density);
                }
                if (k == "height_falloff") {
                    return s.number(f, p, 0.0f, 10.0f, vol.heightFalloff);
                }
                if (k == "base_height") {
                    return s.optionalNumber(f, p, -kBig, kBig, vol.baseHeight);
                }
                if (k == "anisotropy") {
                    return s.number(f, p, -0.95f, 0.95f, vol.anisotropy);
                }
                if (k == "intensity") {
                    return s.number(f, p, 0.0f, kColourMax, vol.intensity);
                }
                if (k == "colour") {
                    return s.vec3(f, p, 0.0f, 4.0f, vol.colour);
                }
                if (k == "max_distance") {
                    return s.number(f, p, 1.0f, 1000.0f, vol.maxDistance);
                }
                if (k == "ambient") {
                    return s.number(f, p, 0.0f, kColourMax, vol.ambient);
                }
                if (k == "sun_shafts") {
                    return s.number(f, p, 0.0f, kColourMax, vol.sunShafts);
                }
                if (k == "clear_distance") {
                    return s.number(f, p, 0.0f, 1000.0f, vol.clearDistance);
                }
                if (k == "sky_veil") {
                    return s.number(f, p, 0.0f, 1.0f, vol.skyVeil);
                }
                if (k == "shaft_limit") {
                    return s.number(f, p, 0.0f, 100.0f, vol.shaftLimit);
                }
                if (k == "shaft_phase_max") {
                    return s.number(f, p, 0.0f, 1000.0f, vol.shaftPhaseMax);
                }
                if (k == "forward_distance") {
                    return s.number(f, p, 0.0f, 1000.0f, vol.forwardDistance);
                }
                if (k == "light_scatter") {
                    return s.number(f, p, 0.0f, 256.0f, vol.lightScatter);
                }
                if (k == "light_glow_limit") {
                    return s.number(f, p, 0.0f, 16.0f, vol.lightGlowLimit);
                }
                if (k == "ground_dust") {
                    SceneLight::Volumetrics::GroundDust& dust = vol.groundDust;
                    dust.enabled = true;
                    return s.object(f, p, [&](const std::string& dk, const JsonValue& df, const std::string& dp, bool& dkn) {
                        if (dk == "enabled") {
                            return s.boolean(df, dp, dust.enabled);
                        }
                        if (dk == "density") {
                            return s.number(df, dp, 0.0f, 1.0f, dust.density);
                        }
                        if (dk == "height") {
                            return s.number(df, dp, 0.05f, 100.0f, dust.height);
                        }
                        if (dk == "colour") {
                            return s.vec3(df, dp, 0.0f, 4.0f, dust.colour);
                        }
                        if (dk == "scale") {
                            return s.number(df, dp, 0.1f, 1000.0f, dust.scale);
                        }
                        if (dk == "contrast") {
                            return s.number(df, dp, 0.0f, 2.0f, dust.contrast);
                        }
                        if (dk == "wind_speed") {
                            return s.number(df, dp, 0.0f, 100.0f, dust.windSpeed);
                        }
                        if (dk == "wind_direction") {
                            return s.number(df, dp, -360.0f, 360.0f, dust.windDirection);
                        }
                        if (dk == "reach") {
                            return s.number(df, dp, 0.0f, 1000.0f, dust.reach);
                        }
                        if (dk == "gusts") {
                            return s.number(df, dp, 0.0f, 2.0f, dust.gusts);
                        }
                        dkn = false;
                        return true;
                    });
                }
                kn = false;
                return true;
            });
        }
        if (key == "relight") {
            // Lane relight (kotor/Relight.h).
            RelightSettings& r = light.relight.emplace();
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "lightmap_ao") {
                    return s.number(f, p, 0.0f, 1.0f, r.lightmapAo);
                }
                if (k == "sun_intensity") {
                    return s.number(f, p, 0.0f, kColourMax, r.sunIntensity);
                }
                if (k == "sky_intensity") {
                    return s.number(f, p, 0.0f, kColourMax, r.skyIntensity);
                }
                if (k == "gi_fill") {
                    return s.number(f, p, 0.0f, 8.0f, r.giFill);
                }
                if (k == "lightmap_tint") {
                    return s.number(f, p, 0.0f, 1.0f, r.lightmapTint);
                }
                if (k == "sky_colour" || k == "ground_colour") {
                    Vec3 c;
                    if (!s.vec3(f, p, 0.0f, kColourMax, c)) {
                        return false;
                    }
                    (k == "sky_colour" ? r.skyColour : r.groundColour) = c;
                    return true;
                }
                if (k == "sun_colour") {
                    Vec3 c;
                    if (!s.vec3(f, p, 0.0f, kColourMax, c)) {
                        return false;
                    }
                    r.sunColour = c;
                    return true;
                }
                if (k == "retail_lights") {
                    return s.number(f, p, 0.0f, kColourMax, r.retailLights);
                }
                if (k == "retail_light_radius") {
                    return s.number(f, p, 0.0f, 1000.0f, r.retailLightRadius);
                }
                if (k == "roughness") {
                    return s.number(f, p, 0.02f, 1.0f, r.roughness);
                }
                if (k == "metalness") {
                    return s.number(f, p, 0.0f, 1.0f, r.metalness);
                }
                if (k == "specular") {
                    return s.number(f, p, 0.0f, 4.0f, r.specular);
                }
                if (k == "shadow_distance") {
                    return s.number(f, p, 5.0f, 500.0f, r.shadowDistance);
                }
                if (k == "shadow_softness") {
                    return s.number(f, p, 0.0f, 8.0f, r.shadowSoftness);
                }
                if (k == "creatures") {
                    return s.boolean(f, p, r.creatures);
                }
                if (k == "second_sun") {
                    return s.number(f, p, 0.0f, 2.0f, r.secondSun);
                }
                if (k == "sand") {
                    RelightSettings::Sand& sand = r.sand.emplace();
                    return s.object(f, p, [&](const std::string& sk, const JsonValue& sf, const std::string& sp, bool& skn) {
                        if (sk == "textures") {
                            const JsonArray* list = sf.array();
                            if (list == nullptr || list->size() > 32) {
                                return s.fail(sp, "expected an array of at most 32 texture names");
                            }
                            for (std::size_t i = 0; i < list->size(); ++i) {
                                const std::string* name = (*list)[i].string();
                                if (name == nullptr || name->empty()) {
                                    return s.fail(sp + "[" + std::to_string(i) + "]", "expected a texture name");
                                }
                                std::string lower = *name;
                                std::transform(lower.begin(), lower.end(), lower.begin(),
                                               [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
                                sand.textures.push_back(std::move(lower));
                            }
                            return true;
                        }
                        if (sk == "retro") {
                            return s.number(sf, sp, 0.0f, 2.0f, sand.retro);
                        }
                        if (sk == "glint") {
                            return s.number(sf, sp, 0.0f, 8.0f, sand.glint);
                        }
                        if (sk == "glint_density") {
                            return s.number(sf, sp, 0.0f, 4.0f, sand.glintDensity);
                        }
                        skn = false;
                        return true;
                    });
                }
                kn = false;
                return true;
            });
        }
        if (key == "pbr") {
            SceneLight::Pbr& b = light.pbr.emplace();
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, b.enabled);
                }
                if (k == "dir") {
                    const auto* text = std::get_if<std::string>(&f.value);
                    if (text == nullptr) {
                        return s.fail(p, "expected a string");
                    }
                    b.dir = *text;
                    return true;
                }
                if (k == "normal") {
                    return s.number(f, p, 0.0f, 3.0f, b.normal);
                }
                if (k == "parallax") {
                    return s.number(f, p, 0.0f, 3.0f, b.parallax);
                }
                if (k == "ao") {
                    return s.number(f, p, 0.0f, 2.0f, b.ao);
                }
                kn = false;
                return true;
            });
        }
        if (key == "time_of_day") {
            TimeOfDaySettings& t = light.timeOfDay.emplace();
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "hours") {
                    return s.number(f, p, 0.0f, 24.0f, t.hours);
                }
                if (k == "latitude") {
                    return s.number(f, p, -89.0f, 89.0f, t.latitude);
                }
                if (k == "north_azimuth") {
                    return s.number(f, p, -360.0f, 360.0f, t.northAzimuth);
                }
                if (k == "day_of_year") {
                    return s.number(f, p, 1.0f, 366.0f, t.dayOfYear);
                }
                if (k == "day_hours") {
                    return s.number(f, p, 1.0f, 1000.0f, t.dayHours);
                }
                if (k == "moon_colour") {
                    return s.vec3(f, p, 0.0f, 4.0f, t.moonColour);
                }
                if (k == "moon_intensity") {
                    return s.number(f, p, 0.0f, kColourMax, t.moonIntensity);
                }
                if (k == "moon_key") {
                    const std::string* mode = f.string();
                    if (mode == nullptr || (*mode != "sky" && *mode != "path")) {
                        return s.fail(p, "expected \"sky\" (the brightest sky.moons disc) or \"path\" (the lunar path)");
                    }
                    t.moonKeyFromSky = *mode == "sky";
                    return true;
                }
                if (k == "night") {
                    TimeOfDaySettings::Night& n = t.night.emplace();
                    return s.object(f, p, [&](const std::string& nk, const JsonValue& nf, const std::string& np, bool& nkn) {
                        if (nk == "exposure") {
                            return s.number(nf, np, -8.0f, 8.0f, n.exposure);
                        }
                        if (nk == "saturation") {
                            return s.number(nf, np, 0.0f, 4.0f, n.saturation);
                        }
                        if (nk == "temperature") {
                            return s.number(nf, np, -1.0f, 1.0f, n.temperature);
                        }
                        if (nk == "contrast") {
                            return s.number(nf, np, 0.25f, 4.0f, n.contrast);
                        }
                        if (nk == "fill") {
                            return s.number(nf, np, 0.0f, 4.0f, n.fill);
                        }
                        if (nk == "sky_gain") {
                            return s.number(nf, np, 0.0f, 2.5f, n.skyGain);
                        }
                        if (nk == "haze") {
                            return s.number(nf, np, 0.0f, 4.0f, n.haze);
                        }
                        if (nk == "objects") {
                            return s.boolean(nf, np, n.objects);
                        }
                        if (nk == "object_floor") {
                            return s.number(nf, np, 0.0f, 1.0f, n.objectFloor);
                        }
                        nkn = false;
                        return true;
                    });
                }
                kn = false;
                return true;
            });
        }
        if (key == "heat_haze") {
            // Lane vfx (kotor/ParticleVfx.h, docs/remaster/vfx.md).
            HeatHazeSettings& h = light.heatHaze.emplace();
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, h.enabled);
                }
                if (k == "strength") {
                    return s.number(f, p, 0.0f, 16.0f, h.strength);
                }
                if (k == "height") {
                    return s.number(f, p, 0.1f, 200.0f, h.height);
                }
                if (k == "distance") {
                    return s.number(f, p, 1.0f, 5000.0f, h.distance);
                }
                if (k == "speed") {
                    return s.number(f, p, 0.0f, 10.0f, h.speed);
                }
                if (k == "near") {
                    return s.number(f, p, 0.0f, 1000.0f, h.nearDistance);
                }
                if (k == "base_height") {
                    return s.optionalNumber(f, p, -kBig, kBig, h.baseHeight);
                }
                if (k == "fires") {
                    return s.boolean(f, p, h.fires);
                }
                if (k == "mirage") {
                    return s.number(f, p, 0.0f, 1.0f, h.mirage);
                }
                if (k == "mirage_angle") {
                    return s.number(f, p, 0.05f, 10.0f, h.mirageAngle);
                }
                if (k == "mirage_start") {
                    return s.number(f, p, 0.0f, 5000.0f, h.mirageStart);
                }
                if (k == "far") {
                    return s.number(f, p, 0.0f, 10000.0f, h.farDistance);
                }
                if (k == "sources") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > kMaxHeatSources) {
                        return s.fail(p, "expected an array of at most 16 sources");
                    }
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        const std::string at = p + "[" + std::to_string(i) + "]";
                        HeatSource one;
                        bool hasPosition = false;
                        const bool sourceOk = s.object((*list)[i], at,
                            [&](const std::string& sk, const JsonValue& sf, const std::string& sp, bool& skn) {
                                if (sk == "position") {
                                    hasPosition = true;
                                    return s.vec3(sf, sp, -kBig, kBig, one.position);
                                }
                                if (sk == "radius") {
                                    return s.number(sf, sp, 0.05f, 100.0f, one.radius);
                                }
                                if (sk == "height") {
                                    return s.number(sf, sp, 0.1f, 200.0f, one.height);
                                }
                                if (sk == "strength") {
                                    return s.number(sf, sp, 0.0f, 16.0f, one.strength);
                                }
                                skn = false;
                                return true;
                            });
                        if (!sourceOk) {
                            return false;
                        }
                        if (!hasPosition) {
                            return s.fail(at, "a heat source needs a position");
                        }
                        h.sources.push_back(one);
                    }
                    return true;
                }
                kn = false;
                return true;
            });
        }
        if (key == "particles") {
            // Lane vfx (kotor/ParticleVfx.h, docs/remaster/vfx.md).
            ParticleVfxSettings& pv = light.particles.emplace();
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, pv.enabled);
                }
                if (k == "soft") {
                    return s.number(f, p, 0.0f, 20.0f, pv.soft);
                }
                if (k == "lit") {
                    return s.number(f, p, 0.0f, 1.0f, pv.lit);
                }
                if (k == "backlight") {
                    return s.number(f, p, 0.0f, 4.0f, pv.backlight);
                }
                if (k == "sun") {
                    return s.optionalNumber(f, p, 0.0f, 4.0f, pv.sun);
                }
                if (k == "emissive") {
                    return s.number(f, p, 0.0f, 16.0f, pv.emissive);
                }
                if (k == "motion") {
                    return s.number(f, p, 0.0f, 4.0f, pv.motion);
                }
                if (k == "spark_blur") {
                    return s.number(f, p, 0.0f, 0.25f, pv.sparkBlur);
                }
                if (k == "firefly_density") {
                    return s.number(f, p, 0.0f, 4.0f, pv.fireflyDensity);
                }
                if (k == "moths") {
                    return s.number(f, p, 0.0f, 8.0f, pv.moths);
                }
                if (k == "lights") {
                    return s.boolean(f, p, pv.lights);
                }
                if (k == "light_intensity") {
                    return s.number(f, p, 0.0f, kColourMax, pv.lightIntensity);
                }
                if (k == "light_radius") {
                    return s.number(f, p, 0.1f, 50.0f, pv.lightRadius);
                }
                if (k == "volumetric") {
                    return s.number(f, p, 0.0f, 10.0f, pv.volumetric);
                }
                if (k == "ambient") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > 16) {
                        return s.fail(p, "expected an array of at most 16 ambient effects");
                    }
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        const std::string at = p + "[" + std::to_string(i) + "]";
                        AmbientEffect one;
                        bool hasType = false;
                        const bool effectOk = s.object((*list)[i], at,
                            [&](const std::string& ak, const JsonValue& af, const std::string& ap, bool& akn) {
                                if (ak == "type") {
                                    const std::string* name = af.string();
                                    static const std::pair<const char*, AmbientEffect::Type> kTypes[] = {
                                        {"motes", AmbientEffect::Type::Motes}, {"streaks", AmbientEffect::Type::Streaks},
                                        {"embers", AmbientEffect::Type::Embers},
                                        {"fireflies", AmbientEffect::Type::Fireflies},
                                        {"devils", AmbientEffect::Type::Devils},
                                        {"spores", AmbientEffect::Type::Spores}};
                                    for (const auto& [typeName, type] : kTypes) {
                                        if (name != nullptr && *name == typeName) {
                                            one.type = type;
                                            hasType = true;
                                            return true;
                                        }
                                    }
                                    return s.fail(ap, "expected motes, streaks, embers, fireflies, devils or spores");
                                }
                                if (ak == "density") {
                                    return s.number(af, ap, 0.0f, 20.0f, one.density);
                                }
                                if (ak == "colour") {
                                    one.colourSet = true;
                                    return s.vec3(af, ap, 0.0f, kColourMax, one.colour);
                                }
                                if (ak == "size") {
                                    return s.number(af, ap, 0.0f, 20.0f, one.size);
                                }
                                if (ak == "radius") {
                                    return s.number(af, ap, 0.0f, 500.0f, one.radius);
                                }
                                if (ak == "height") {
                                    const JsonArray* range = af.array();
                                    if (range == nullptr || range->size() != 2) {
                                        return s.fail(ap, "expected [min, max] metres above the ground");
                                    }
                                    return s.number((*range)[0], ap + "[0]", -100.0f, 500.0f, one.heightMin)
                                        && s.number((*range)[1], ap + "[1]", -100.0f, 500.0f, one.heightMax);
                                }
                                if (ak == "speed") {
                                    return s.number(af, ap, 0.0f, 20.0f, one.speed);
                                }
                                if (ak == "opacity") {
                                    return s.number(af, ap, 0.0f, 4.0f, one.opacity);
                                }
                                if (ak == "night") {
                                    return s.number(af, ap, -1.0f, 1.0f, one.night);
                                }
                                if (ak == "wind") {
                                    return s.vec3(af, ap, -100.0f, 100.0f, one.wind);
                                }
                                if (ak == "base_height") {
                                    return s.optionalNumber(af, ap, -kBig, kBig, one.baseHeight);
                                }
                                akn = false;
                                return true;
                            });
                        if (!effectOk) {
                            return false;
                        }
                        if (!hasType) {
                            return s.fail(at, "an ambient effect needs a type");
                        }
                        pv.ambient.push_back(one);
                    }
                    return true;
                }
                kn = false;
                return true;
            });
        }
        if (key == "scifi") {
            // Lane holo (kotor/SciFi.h): the energy surfaces. A sub-block is an object of its knobs or a boolean.
            SciFiSettings& sf = light.scifi;
            sf.enabled = true;
            const auto part = [&](const JsonValue& f, const std::string& p, bool& on, auto&& knob) {
                if (const bool* b = f.boolean()) {
                    on = *b;
                    return true;
                }
                return s.object(f, p, [&](const std::string& k, const JsonValue& g, const std::string& q, bool& kn) {
                    if (k == "enabled") {
                        return s.boolean(g, q, on);
                    }
                    float* target = knob(k);
                    if (target == nullptr) {
                        kn = false;
                        return true;
                    }
                    return s.number(g, q, 0.0f, 8.0f, *target);
                });
            };
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, sf.enabled);
                }
                if (k == "sabers") {
                    return part(f, p, sf.saber.on, [&](const std::string& n) -> float* {
                        return n == "core" ? &sf.saber.core : n == "glow" ? &sf.saber.glow
                            : n == "flicker" ? &sf.saber.flicker : n == "trail" ? &sf.saber.trail : nullptr;
                    });
                }
                if (k == "holograms") {
                    return part(f, p, sf.hologram.on, [&](const std::string& n) -> float* {
                        return n == "intensity" ? &sf.hologram.intensity : n == "scanlines" ? &sf.hologram.scanlines
                            : n == "jitter" ? &sf.hologram.jitter : n == "light" ? &sf.hologram.light : nullptr;
                    });
                }
                if (k == "force_fields") {
                    return part(f, p, sf.forceField.on, [&](const std::string& n) -> float* {
                        return n == "intensity" ? &sf.forceField.intensity : n == "edge" ? &sf.forceField.edge : nullptr;
                    });
                }
                if (k == "screens") {
                    return part(f, p, sf.screen.on, [&](const std::string& n) -> float* {
                        return n == "grid" ? &sf.screen.grid : n == "flicker" ? &sf.screen.flicker : nullptr;
                    });
                }
                if (k == "textures") {
                    return s.object(f, p, [&](const std::string& name, const JsonValue& g, const std::string& q, bool&) {
                        const std::string* word = g.string();
                        EnergyKind kind = EnergyKind::None;
                        if (word == nullptr || !parseEnergyKind(*word, kind)) {
                            return s.fail(q, "expected saber, hologram, force_field, screen or none");
                        }
                        std::string lower = name;
                        std::transform(lower.begin(), lower.end(), lower.begin(),
                                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
                        sf.textures.emplace_back(std::move(lower), kind);
                        return true;
                    });
                }
                kn = false;
                return true;
            });
        }
        if (key == "water") {
            // Lane water (kotor/Water.h, docs/remaster/water.md).
            WaterSettings& w = light.water.emplace();
            const auto colour = [&](const JsonValue& f, const std::string& p, Vec3& out) {
                return s.vec3(f, p, 0.0f, 4.0f, out);
            };
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, w.enabled);
                }
                if (k == "hide_water_class") {
                    return s.boolean(f, p, w.hideWaterClass);
                }
                if (k == "hide" || k == "keep") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > 64) {
                        return s.fail(p, "expected an array of at most 64 texture names");
                    }
                    std::vector<std::string>& names = k == "hide" ? w.hide : w.keep;
                    names.clear();
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        const std::string* name = (*list)[i].string();
                        if (name == nullptr || name->empty() || *name == "*") {
                            return s.fail(p + "[" + std::to_string(i) + "]", "expected a texture name");
                        }
                        names.push_back(*name);
                    }
                    return true;
                }
                if (k == "auto_bodies") {
                    return s.boolean(f, p, w.autoBodies);
                }
                if (k == "bodies") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > kMaxWaterBodies) {
                        return s.fail(p, "expected an array of at most 4 bodies");
                    }
                    w.bodies.clear();
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        const std::string at = p + "[" + std::to_string(i) + "]";
                        WaterSettings::Body body;
                        bool hasHeight = false;
                        bool hasMin = false;
                        bool hasMax = false;
                        const auto corner = [&](const JsonValue& c, const std::string& cp, float& x, float& y) {
                            const JsonArray* xy = c.array();
                            if (xy == nullptr || xy->size() != 2) {
                                return s.fail(cp, "expected [x, y]");
                            }
                            return s.number((*xy)[0], cp + "[0]", -kBig, kBig, x)
                                && s.number((*xy)[1], cp + "[1]", -kBig, kBig, y);
                        };
                        const bool bodyOk = s.object((*list)[i], at,
                                                     [&](const std::string& bk, const JsonValue& bf, const std::string& bp,
                                                         bool& bkn) {
                            if (bk == "height") {
                                hasHeight = true;
                                return s.number(bf, bp, -kBig, kBig, body.height);
                            }
                            if (bk == "min") {
                                hasMin = true;
                                return corner(bf, bp, body.minX, body.minY);
                            }
                            if (bk == "max") {
                                hasMax = true;
                                return corner(bf, bp, body.maxX, body.maxY);
                            }
                            if (bk == "waves") {
                                return s.number(bf, bp, 0.0f, 1.0f, body.waves);
                            }
                            if (bk == "infinite") {
                                return s.boolean(bf, bp, body.infinite);
                            }
                            bkn = false;
                            return true;
                        });
                        if (!bodyOk) {
                            return false;
                        }
                        if (!hasHeight) {
                            return s.fail(at, "a body needs a height");
                        }
                        if (!body.infinite && (!hasMin || !hasMax || body.maxX <= body.minX || body.maxY <= body.minY)) {
                            return s.fail(at, "a body needs min < max, or \"infinite\": true");
                        }
                        w.bodies.push_back(body);
                    }
                    return true;
                }
                if (k == "calm_area") {
                    return s.number(f, p, 0.0f, 1.0e7f, w.calmArea);
                }
                if (k == "shore_jitter") {
                    return s.number(f, p, 0.0f, 1.0f, w.shoreJitter);
                }
                if (k == "margin") {
                    return s.number(f, p, 0.0f, 100.0f, w.margin);
                }
                if (k == "shallow_colour") {
                    return colour(f, p, w.shallowColour);
                }
                if (k == "deep_colour") {
                    return colour(f, p, w.deepColour);
                }
                if (k == "absorption") {
                    return s.vec3(f, p, 0.0f, 100.0f, w.absorption);
                }
                if (k == "scattering") {
                    return s.number(f, p, 0.0f, 8.0f, w.scattering);
                }
                if (k == "refraction") {
                    return s.number(f, p, 0.0f, 8.0f, w.refraction);
                }
                if (k == "reflection") {
                    return s.number(f, p, 0.0f, 4.0f, w.reflection);
                }
                if (k == "roughness") {
                    return s.number(f, p, 0.005f, 1.0f, w.roughness);
                }
                if (k == "turbidity") {
                    return s.number(f, p, 0.0f, 20.0f, w.turbidity);
                }
                if (k == "reflection_blur") {
                    return s.number(f, p, 0.0f, 4.0f, w.reflectionBlur);
                }
                if (k == "subsurface") {
                    return s.number(f, p, 0.0f, 8.0f, w.subsurface);
                }
                if (k == "wind_direction") {
                    return s.number(f, p, -360.0f, 360.0f, w.windDirection);
                }
                if (k == "wind_speed") {
                    return s.number(f, p, 0.0f, 40.0f, w.windSpeed);
                }
                if (k == "wave_height") {
                    return s.number(f, p, 0.0f, 5.0f, w.waveHeight);
                }
                if (k == "wavelength") {
                    return s.number(f, p, 0.5f, 200.0f, w.wavelength);
                }
                if (k == "choppiness") {
                    return s.number(f, p, 0.0f, 1.0f, w.choppiness);
                }
                if (k == "detail") {
                    return s.number(f, p, 0.0f, 4.0f, w.detail);
                }
                if (k == "detail_scale") {
                    return s.number(f, p, 0.1f, 10.0f, w.detailScale);
                }
                if (k == "speed") {
                    return s.number(f, p, 0.0f, 10.0f, w.speed);
                }
                if (k == "foam") {
                    return s.number(f, p, 0.0f, 4.0f, w.foam);
                }
                if (k == "shore_foam_width") {
                    return s.number(f, p, 0.0f, 20.0f, w.shoreFoamWidth);
                }
                if (k == "swash") {
                    return s.number(f, p, 0.0f, 2.0f, w.swash);
                }
                if (k == "wet_sand") {
                    return s.number(f, p, 0.0f, 4.0f, w.wetSand);
                }
                if (k == "crest_foam") {
                    return s.number(f, p, 0.0f, 4.0f, w.crestFoam);
                }
                kn = false;
                return true;
            });
        }
        if (key == "nature") {
            // Lane nature (kotor/Nature.h).
            NatureSettings& n = light.nature.emplace();
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "wind") {
                    return s.object(f, p, [&](const std::string& wk, const JsonValue& wf, const std::string& wp, bool& wkn) {
                        if (wk == "azimuth") {
                            return s.number(wf, wp, -360.0f, 360.0f, n.windAzimuth);
                        }
                        if (wk == "strength") {
                            return s.optionalNumber(wf, wp, 0.0f, 3.0f, n.windStrength);
                        }
                        if (wk == "gustiness") {
                            return s.number(wf, wp, 0.0f, 1.0f, n.gustiness);
                        }
                        if (wk == "gust_speed") {
                            return s.number(wf, wp, 0.5f, 40.0f, n.gustSpeed);
                        }
                        if (wk == "trunk") {
                            return s.number(wf, wp, 0.0f, 5.0f, n.trunk);
                        }
                        if (wk == "branch") {
                            return s.number(wf, wp, 0.0f, 5.0f, n.branch);
                        }
                        if (wk == "leaf") {
                            return s.number(wf, wp, 0.0f, 5.0f, n.leaf);
                        }
                        if (wk == "grass") {
                            return s.number(wf, wp, 0.0f, 5.0f, n.grassBend);
                        }
                        wkn = false;
                        return true;
                    });
                }
                if (k == "translucency") {
                    return s.number(f, p, 0.0f, 4.0f, n.translucency);
                }
                if (k == "sheen") {
                    return s.number(f, p, 0.0f, 4.0f, n.sheen);
                }
                if (k == "grass") {
                    return s.object(f, p, [&](const std::string& gk, const JsonValue& gf, const std::string& gp, bool& gkn) {
                        if (gk == "enabled") {
                            return s.boolean(gf, gp, n.grass);
                        }
                        if (gk == "density") {
                            return s.number(gf, gp, 1.0f, 8.0f, n.grassDensity);
                        }
                        if (gk == "distance") {
                            return s.number(gf, gp, 10.0f, 400.0f, n.grassDistance);
                        }
                        if (gk == "near") {
                            return s.number(gf, gp, 5.0f, 100.0f, n.grassNear);
                        }
                        if (gk == "height") {
                            return s.number(gf, gp, 0.25f, 4.0f, n.grassHeight);
                        }
                        if (gk == "ground_blend") {
                            return s.number(gf, gp, 0.0f, 1.0f, n.grassGroundBlend);
                        }
                        if (gk == "root_ao") {
                            return s.number(gf, gp, 0.0f, 1.0f, n.grassRootAo);
                        }
                        if (gk == "cover") {
                            return s.number(gf, gp, 0.0f, 6.0f, n.grassCover);
                        }
                        if (gk == "cover_height") {
                            return s.number(gf, gp, 0.1f, 1.0f, n.grassCoverHeight);
                        }
                        if (gk == "flowers") {
                            return s.number(gf, gp, 0.0f, 0.5f, n.grassFlowers);
                        }
                        if (gk == "flower_hue") {
                            return s.number(gf, gp, 0.0f, 360.0f, n.grassFlowerHue);
                        }
                        gkn = false;
                        return true;
                    });
                }
                if (k == "textures") {
                    const JsonObject* list = f.object();
                    if (list == nullptr || list->size() > 256) {
                        return s.fail(p, "expected an object of at most 256 textures");
                    }
                    for (const auto& [rawName, rule] : *list) {
                        if (rawName.starts_with("_")) {
                            continue;
                        }
                        std::string name = rawName;
                        std::transform(name.begin(), name.end(), name.begin(),
                                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
                        NatureTextureRule& out = n.textures[name];
                        const std::string rp = p + "." + rawName;
                        const bool ruleOk = s.object(rule, rp, [&](const std::string& tk, const JsonValue& tf, const std::string& tp, bool& tkn) {
                            if (tk == "sway") {
                                const std::string* kind = tf.string();
                                if (kind != nullptr && *kind == "rooted") {
                                    out.sway = NatureSway::Rooted;
                                } else if (kind != nullptr && *kind == "hanging") {
                                    out.sway = NatureSway::Hanging;
                                } else if (kind != nullptr && *kind == "none") {
                                    out.sway = NatureSway::None;
                                } else {
                                    return s.fail(tp, "expected \"rooted\", \"hanging\" or \"none\"");
                                }
                                return true;
                            }
                            if (tk == "flex") {
                                return s.number(tf, tp, 0.0f, 4.0f, out.flex);
                            }
                            tkn = false;
                            return true;
                        });
                        if (!ruleOk) {
                            return false;
                        }
                    }
                    return true;
                }
                kn = false;
                return true;
            });
        }
        if (key == "sky") {
            SkyParams& sky = light.sky;
            sky.enabled = true;
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, sky.enabled);
                }
                if (k == "turbidity") {
                    return s.number(f, p, 0.0f, 10.0f, sky.turbidity);
                }
                if (k == "brightness") {
                    return s.number(f, p, 0.0f, 10.0f, sky.brightness);
                }
                if (k == "stars") {
                    return s.number(f, p, 0.0f, 10.0f, sky.stars);
                }
                if (k == "moon_brightness") {
                    return s.number(f, p, 0.0f, 10.0f, sky.moonBrightness);
                }
                if (k == "moon_day_face") {
                    return s.number(f, p, 0.0f, 1.0f, sky.moonDayFace);
                }
                if (k == "rooms") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > 64) {
                        return s.fail(p, "expected an array of at most 64 room names");
                    }
                    sky.rooms.clear();
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        const std::string* name = (*list)[i].string();
                        if (name == nullptr || name->empty()) {
                            return s.fail(p + "[" + std::to_string(i) + "]", "expected a room name");
                        }
                        sky.rooms.push_back(*name);
                    }
                    sky.roomsSet = true;
                    return true;
                }
                if (k == "twilight_haze") {
                    return s.number(f, p, 0.0f, 10.0f, sky.twilightHaze);
                }
                if (k == "zenith_tint") {
                    return s.vec3(f, p, 0.0f, 2.0f, sky.zenithTint);
                }
                if (k == "mode") {
                    const std::string* mode = f.string();
                    if (mode == nullptr || (*mode != "procedural" && *mode != "hybrid")) {
                        return s.fail(p, "expected \"procedural\" or \"hybrid\"");
                    }
                    sky.hybrid = *mode == "hybrid";
                    return true;
                }
                if (k == "painted_sun") {
                    sky.paintedSunSet = true;
                    return s.object(f, p, [&](const std::string& pk, const JsonValue& pf, const std::string& pp, bool& pkn) {
                        if (pk == "azimuth") {
                            return s.number(pf, pp, -360.0f, 360.0f, sky.paintedSunAzimuth);
                        }
                        if (pk == "elevation") {
                            return s.number(pf, pp, -10.0f, 90.0f, sky.paintedSunElevation);
                        }
                        if (pk == "radius") {
                            return s.number(pf, pp, 0.5f, 60.0f, sky.paintedSunRadius);
                        }
                        pkn = false;
                        return true;
                    });
                }
                if (k == "highlight_lift") {
                    return s.number(f, p, 0.0f, 8.0f, sky.highlightLift);
                }
                if (k == "horizon_blend") {
                    return s.number(f, p, 0.0f, 45.0f, sky.horizonBlend);
                }
                if (k == "suns") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > 4) {
                        return s.fail(p, "expected an array of at most 4 suns");
                    }
                    sky.suns.clear();
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        SunDisc disc;
                        if (i > 0) {
                            disc.intensity = 0.6f;
                            disc.diameter = 0.4f;
                        }
                        const bool ok = s.object((*list)[i], p + "[" + std::to_string(i) + "]",
                                                 [&](const std::string& sk, const JsonValue& sf, const std::string& sp, bool& skn) {
                            if (sk == "azimuth_offset") {
                                return s.number(sf, sp, -180.0f, 180.0f, disc.azimuthOffset);
                            }
                            if (sk == "elevation_offset") {
                                return s.number(sf, sp, -90.0f, 90.0f, disc.elevationOffset);
                            }
                            if (sk == "colour") {
                                return s.vec3(sf, sp, 0.0f, 4.0f, disc.colour);
                            }
                            if (sk == "intensity") {
                                return s.number(sf, sp, 0.0f, kColourMax, disc.intensity);
                            }
                            if (sk == "diameter") {
                                return s.number(sf, sp, 0.05f, 20.0f, disc.diameter);
                            }
                            if (sk == "limb_darkening") {
                                return s.number(sf, sp, 0.0f, 1.0f, disc.limbDarkening);
                            }
                            if (sk == "light") {
                                return s.number(sf, sp, 0.0f, 2.0f, disc.light);
                            }
                            skn = false;
                            return true;
                        });
                        if (!ok) {
                            return false;
                        }
                        sky.suns.push_back(disc);
                    }
                    return true;
                }
                if (k == "moons") {
                    const JsonArray* list = f.array();
                    if (list == nullptr || list->size() > 4) {
                        return s.fail(p, "expected an array of at most 4 moons");
                    }
                    sky.moons.clear();
                    for (std::size_t i = 0; i < list->size(); ++i) {
                        MoonDisc moon;
                        const bool ok = s.object((*list)[i], p + "[" + std::to_string(i) + "]",
                                                 [&](const std::string& mk, const JsonValue& mf, const std::string& mp, bool& mkn) {
                            if (mk == "azimuth") {
                                return s.number(mf, mp, -360.0f, 360.0f, moon.azimuth);
                            }
                            if (mk == "elevation") {
                                return s.number(mf, mp, -10.0f, 90.0f, moon.elevation);
                            }
                            if (mk == "at_hours") {
                                return s.number(mf, mp, 0.0f, 24.0f, moon.atHours);
                            }
                            if (mk == "period_days") {
                                return s.number(mf, mp, 0.0f, 100000.0f, moon.periodDays);
                            }
                            if (mk == "diameter") {
                                return s.number(mf, mp, 0.1f, 40.0f, moon.diameter);
                            }
                            if (mk == "colour") {
                                return s.vec3(mf, mp, 0.0f, 2.0f, moon.colour);
                            }
                            if (mk == "day") {
                                return s.number(mf, mp, 0.0f, 4.0f, moon.day);
                            }
                            if (mk == "night") {
                                return s.number(mf, mp, 0.0f, 16.0f, moon.night);
                            }
                            if (mk == "texture") {
                                return s.number(mf, mp, 0.0f, 1.0f, moon.texture);
                            }
                            if (mk == "earthshine") {
                                return s.number(mf, mp, 0.0f, 1.0f, moon.earthshine);
                            }
                            mkn = false;
                            return true;
                        });
                        if (!ok) {
                            return false;
                        }
                        sky.moons.push_back(moon);
                    }
                    return true;
                }
                if (k == "volumetric_clouds") {
                    VolumetricClouds& c = sky.clouds;
                    c.enabled = true;
                    return s.object(f, p, [&](const std::string& ck, const JsonValue& cf, const std::string& cp, bool& ckn) {
                        if (ck == "enabled") {
                            return s.boolean(cf, cp, c.enabled);
                        }
                        if (ck == "type") {
                            const std::string* type = cf.string();
                            if (type == nullptr) {
                                return s.fail(cp, "expected cumulus, stratus, cirrus or haze");
                            }
                            if (*type == "cumulus") {
                                c.type = VolumetricClouds::Type::Cumulus;
                            } else if (*type == "stratus") {
                                c.type = VolumetricClouds::Type::Stratus;
                            } else if (*type == "cirrus") {
                                c.type = VolumetricClouds::Type::Cirrus;
                            } else if (*type == "haze") {
                                c.type = VolumetricClouds::Type::Haze;
                            } else {
                                return s.fail(cp, "expected cumulus, stratus, cirrus or haze");
                            }
                            return true;
                        }
                        if (ck == "coverage") {
                            return s.number(cf, cp, 0.0f, 1.0f, c.coverage);
                        }
                        if (ck == "bottom") {
                            return s.number(cf, cp, 0.0f, 15000.0f, c.bottom);
                        }
                        if (ck == "thickness") {
                            return s.number(cf, cp, 10.0f, 10000.0f, c.thickness);
                        }
                        if (ck == "density") {
                            return s.number(cf, cp, 0.0f, 10.0f, c.density);
                        }
                        if (ck == "scale") {
                            return s.number(cf, cp, 0.1f, 10.0f, c.scale);
                        }
                        if (ck == "speed") {
                            return s.number(cf, cp, 0.0f, 200.0f, c.speed);
                        }
                        if (ck == "direction") {
                            return s.number(cf, cp, -360.0f, 360.0f, c.direction);
                        }
                        if (ck == "shadows") {
                            return s.number(cf, cp, 0.0f, 1.0f, c.shadows);
                        }
                        if (ck == "colour") {
                            return s.vec3(cf, cp, 0.0f, 2.0f, c.colour);
                        }
                        if (ck == "seed") {
                            return s.number(cf, cp, 0.0f, 1000.0f, c.seed);
                        }
                        if (ck == "cirrus") {
                            return s.number(cf, cp, 0.0f, 1.0f, c.cirrus);
                        }
                        if (ck == "cirrus_height") {
                            return s.number(cf, cp, 1000.0f, 20000.0f, c.cirrusHeight);
                        }
                        if (ck == "moon_light") {
                            return s.number(cf, cp, 0.0f, 10.0f, c.moonLight);
                        }
                        if (ck == "erosion") {
                            return s.number(cf, cp, 0.0f, 2.0f, c.erosion);
                        }
                        if (ck == "sky_light") {
                            return s.number(cf, cp, 0.0f, 4.0f, c.skyLight);
                        }
                        ckn = false;
                        return true;
                    });
                }
                if (k == "clouds") {
                    return s.object(f, p, [&](const std::string& ck, const JsonValue& cf, const std::string& cp, bool& ckn) {
                        if (ck == "coverage") {
                            return s.number(cf, cp, 0.0f, 1.0f, sky.cloudCoverage);
                        }
                        if (ck == "speed") {
                            return s.number(cf, cp, 0.0f, 1.0f, sky.cloudSpeed);
                        }
                        if (ck == "direction") {
                            return s.number(cf, cp, -360.0f, 360.0f, sky.cloudDirection);
                        }
                        ckn = false;
                        return true;
                    });
                }
                kn = false;
                return true;
            });
        }
        if (key == "horizon") {
            HorizonParams& h = light.horizon;
            h.enabled = true;
            return s.object(v, path, [&](const std::string& k, const JsonValue& f, const std::string& p, bool& kn) {
                if (k == "enabled") {
                    return s.boolean(f, p, h.enabled);
                }
                if (k == "match") {
                    return s.number(f, p, 0.0f, 1.0f, h.match);
                }
                if (k == "saturation") {
                    return s.number(f, p, 0.0f, 4.0f, h.saturation);
                }
                if (k == "keep_below") {
                    return s.number(f, p, -90.0f, 90.0f, h.keepBelow);
                }
                if (k == "softness") {
                    return s.number(f, p, 0.01f, 30.0f, h.softness);
                }
                if (k == "measure_from") {
                    return s.number(f, p, 0.0f, 5000.0f, h.measureFrom);
                }
                if (k == "visibility") {
                    return s.number(f, p, 100.0f, 1.0e6f, h.visibility);
                }
                if (k == "far_terrain") {
                    HorizonParams::FarTerrain& t = h.farTerrain;
                    t.enabled = true;
                    return s.object(f, p, [&](const std::string& tk, const JsonValue& tf, const std::string& tp, bool& tkn) {
                        if (tk == "enabled") {
                            return s.boolean(tf, tp, t.enabled);
                        }
                        if (tk == "height") {
                            return s.optionalNumber(tf, tp, -kBig, kBig, t.height);
                        }
                        if (tk == "amplitude") {
                            return s.number(tf, tp, 0.0f, 500.0f, t.amplitude);
                        }
                        if (tk == "wavelength") {
                            return s.number(tf, tp, 5.0f, 10000.0f, t.wavelength);
                        }
                        if (tk == "direction") {
                            return s.number(tf, tp, -360.0f, 360.0f, t.direction);
                        }
                        if (tk == "ripples") {
                            return s.number(tf, tp, 0.0f, 4.0f, t.ripples);
                        }
                        if (tk == "start") {
                            return s.number(tf, tp, 0.0f, 10000.0f, t.start);
                        }
                        if (tk == "fade_start") {
                            return s.number(tf, tp, 10.0f, 100000.0f, t.fadeStart);
                        }
                        if (tk == "fade_end") {
                            return s.number(tf, tp, 10.0f, 100000.0f, t.fadeEnd);
                        }
                        if (tk == "sink") {
                            return s.number(tf, tp, -100.0f, 100.0f, t.sink);
                        }
                        tkn = false;
                        return true;
                    });
                }
                kn = false;
                return true;
            });
        }
        known = false;
        return true;
    });
    if (!ok) {
        return false;
    }
    if (light.horizon.farTerrain.fadeEnd <= light.horizon.farTerrain.fadeStart) {
        error = "$.horizon.far_terrain: fade_end must be beyond fade_start";
        return false;
    }
    if (light.timeOfDay && light.sun.azimuth) {
        error = "$.sun: azimuth and elevation come from time_of_day when it is given";
        return false;
    }
    out = std::move(light);
    return true;
}

bool loadSceneLight(const std::filesystem::path& path, SceneLight& out, std::string& error)
{
    std::ifstream file(path, std::ios::binary);
    if (!file) {
        error = "cannot open the file";
        return false;
    }
    std::ostringstream text;
    text << file.rdbuf();
    std::string json = text.str();
    if (json.starts_with("\xEF\xBB\xBF")) {
        json.erase(0, 3); // UTF-8 byte order mark
    }
    if (!parseSceneLight(json, out, error)) {
        return false;
    }
    out.source = path.string();
    return true;
}

std::filesystem::path resolveSceneLight(const std::filesystem::path& file, const std::filesystem::path& dir,
                                        const std::string& module)
{
    if (!dir.empty() && !module.empty()) {
        std::string name = module;
        std::transform(name.begin(), name.end(), name.begin(),
                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        std::error_code ignored;
        for (const std::string& candidate : {name, module}) {
            const std::filesystem::path perModule = dir / (candidate + ".json");
            if (std::filesystem::is_regular_file(perModule, ignored)) {
                return perModule;
            }
        }
    }
    return file;
}

namespace {

std::string text(Vec3 v)
{
    std::ostringstream out;
    out.precision(3);
    out << v.x << "," << v.y << "," << v.z;
    return out.str();
}

} // namespace

std::vector<std::string> applySceneLight(const std::shared_ptr<const SceneLight>& file, Scene& scene)
{
    std::vector<std::string> log;
    if (file == nullptr) {
        return log;
    }
    const SceneLight& light = *file;
    if (light.hasSun) {
        if (const std::optional<Vec3> direction = light.sunDirection()) {
            // At retail's distance from the origin, so the sun's GL attenuation stays what it was.
            const float distance = length(Vec3{4000.0f, 4500.0f, 7000.0f});
            scene.sunPosition = *direction * distance;
            std::ostringstream line;
            line << "sun direction azimuth " << *light.sun.azimuth << " elevation " << *light.sun.elevation
                 << " (position " << text(scene.sunPosition) << ")";
            log.push_back(line.str());
        }
        const Vec3 colour = light.sun.colour.value_or(scene.diffuse);
        const Vec3 before = scene.diffuse;
        scene.diffuse = colour * light.sun.intensity;
        if (light.sun.colour || light.sun.intensity != 1.0f) {
            log.push_back("sun colour " + text(before) + " -> " + text(scene.diffuse));
        }
    }
    if (light.hasAmbient) {
        const Vec3 before = scene.ambient;
        scene.ambient = light.ambient.colour.value_or(scene.ambient) * light.ambient.intensity;
        scene.dynamicAmbient = scene.dynamicAmbient * light.ambient.intensity;
        log.push_back("ambient " + text(before) + " -> " + text(scene.ambient) + ", dynamic ambient "
                      + text(scene.dynamicAmbient));
    }
    if (light.hasFog) {
        const SceneLight::Fog& fog = light.fog;
        if (fog.enabled) {
            scene.fogOn = *fog.enabled;
        }
        if (fog.colour) {
            scene.fogColor = *fog.colour;
        }
        if (fog.nearDistance) {
            scene.fogNear = *fog.nearDistance;
        }
        if (fog.farDistance) {
            scene.fogFar = *fog.farDistance;
        }
        scene.fogNear /= fog.density;
        scene.fogFar = std::max(scene.fogFar / fog.density, scene.fogNear + 0.01f);
        std::ostringstream line;
        line << "fog " << (scene.fogOn ? "on" : "off") << " colour " << text(scene.fogColor) << " near "
             << scene.fogNear << " far " << scene.fogFar;
        log.push_back(line.str());
    }
    for (const SceneLight::Light& extra : light.lights) {
        Scene::WorldLight world;
        world.position = extra.position;
        // Objects bind a light's colour without its multiplier (004a3f70): the intensity goes into the colour.
        world.colour = extra.colour * extra.intensity;
        world.multiplier = 1.0f;
        world.radius = extra.radius;
        world.priority = 1;
        world.dynamicType = 1;
        world.shadow = extra.castsShadow;
        scene.lights.push_back(world);
        std::ostringstream line;
        line << (extra.spot ? "spot" : "point") << " light at " << text(extra.position) << " colour "
             << text(world.colour) << " radius " << extra.radius << (extra.castsShadow ? " casts shadows" : "")
             << (extra.relight ? " relights surfaces" : "") << (extra.volumetric ? "" : " not in the haze");
        log.push_back(line.str());
    }
    if (light.exposure != 0.0f) {
        std::ostringstream line;
        line << "exposure " << light.exposure << " stops";
        log.push_back(line.str());
    }
    if (!light.grade.neutral()) {
        const SceneLight::Grade& g = light.grade;
        std::ostringstream line;
        line << "grade lift " << text(g.lift) << " gamma " << text(g.gamma) << " gain " << text(g.gain)
             << " temperature " << g.temperature << " tint " << g.tint << " saturation " << g.saturation
             << " contrast " << g.contrast;
        log.push_back(line.str());
    }
    if (light.volumetrics.enabled) {
        const SceneLight::Volumetrics& v = light.volumetrics;
        std::ostringstream line;
        line << "volumetrics " << (*v.enabled ? "on" : "off") << " density " << v.density << " falloff "
             << v.heightFalloff << " g " << v.anisotropy << " intensity " << v.intensity << " max distance "
             << v.maxDistance << " clear distance " << v.clearDistance << " sky veil " << v.skyVeil;
        log.push_back(line.str());
    }
    if (light.sky.enabled) {
        const SkyParams& s = light.sky;
        std::ostringstream line;
        line.precision(3);
        line << "procedural sky: turbidity " << s.turbidity << " brightness " << s.brightness << " stars " << s.stars
             << " moon " << s.moonBrightness << " clouds " << s.cloudCoverage << " twilight haze " << s.twilightHaze
             << " (sun and moon from " << (light.timeOfDay ? "the time of day" : "the scene's sun") << ")";
        log.push_back(line.str());
    }
    if (!light.sky.suns.empty() || light.sky.clouds.enabled || light.horizon.enabled
        || light.volumetrics.groundDust.enabled || light.volumetrics.shaftLimit > 0.0f) {
        std::ostringstream line;
        line.precision(3);
        line << "worlds: " << light.sky.suns.size() << " sun disc(s)";
        if (light.sky.clouds.enabled) {
            line << ", volumetric clouds coverage " << light.sky.clouds.coverage << " at " << light.sky.clouds.bottom << " m";
        }
        if (light.horizon.enabled) {
            line << ", horizon match " << light.horizon.match << " keep below " << light.horizon.keepBelow << " deg"
                 << (light.horizon.farTerrain.enabled ? ", far terrain" : "");
        }
        if (light.volumetrics.groundDust.enabled) {
            line << ", ground dust " << light.volumetrics.groundDust.density << "/m over " << light.volumetrics.groundDust.height << " m";
        }
        if (light.volumetrics.shaftLimit > 0.0f) {
            line << ", shaft limit " << light.volumetrics.shaftLimit;
        }
        log.push_back(line.str());
    }
    if (light.water && light.water->enabled) {
        const WaterSettings& w = *light.water;
        std::ostringstream line;
        line.precision(3);
        line << "water: hides " << (w.hideWaterClass ? "the Water class" : "no class") << " and " << w.hide.size()
             << " names, " << w.bodies.size() << " bodies from the file" << (w.autoBodies ? " plus the hidden water's" : "")
             << ", waves " << w.waveHeight << " m x " << w.wavelength << " m toward " << w.windDirection << " deg";
        log.push_back(line.str());
    }
    if (light.nature) {
        // Lane nature: the dense grass replaces retail's blades (the renderer sways and shades it).
        const NatureSettings& n = *light.nature;
        const NatureWind wind = natureWind(n, scene);
        const std::size_t blades = buildNatureGrass(scene, n);
        std::ostringstream line;
        line.precision(3);
        line << "nature: wind azimuth " << n.windAzimuth << " strength " << wind.strength
             << (n.windStrength ? "" : " (the area's WindPower)") << " gustiness " << n.gustiness << ", grass "
             << (blades > 0 ? std::to_string(blades) + " blades out to " + std::to_string(static_cast<int>(n.grassDistance)) + " m"
                            : std::string("none"))
             << ", " << n.textures.size() << " texture rules";
        log.push_back(line.str());
    }
    scene.sceneLight = file;
    // Lane relight: the relight / time of day state (kotor/Relight.h), after the file's lights are in.
    for (std::string& line : applyRelight(light, scene)) {
        log.push_back(std::move(line));
    }
    return log;
}

} // namespace ke::kotor
