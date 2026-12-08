// Remaster relight mode and time of day: the solar model and the sky state (see Relight.h).

#include "kotor/Relight.h"

#include "kotor/SceneLight.h"

#include <algorithm>
#include <cmath>
#include <sstream>

namespace ke::kotor {

namespace {

constexpr float kPi = 3.14159265358979323846f;
constexpr float kRadians = kPi / 180.0f;
// Retail's sun model gidy_sun sits this far from the origin (Scene::sunPosition); a moved sun keeps it.
const float kSunDistance = length(Vec3{4000.0f, 4500.0f, 7000.0f});

float smooth(float edge0, float edge1, float x)
{
    const float t = std::clamp((x - edge0) / (edge1 - edge0), 0.0f, 1.0f);
    return t * t * (3.0f - 2.0f * t);
}

Vec3 mul(Vec3 a, Vec3 b) { return {a.x * b.x, a.y * b.y, a.z * b.z}; }
Vec3 mix(Vec3 a, Vec3 b, float t) { return a * (1.0f - t) + b * t; }
float toLinear(float c) { return std::pow(std::max(c, 0.0f), 2.2f); }
Vec3 toLinear(Vec3 c) { return {toLinear(c.x), toLinear(c.y), toLinear(c.z)}; }
float toDisplay(float c) { return std::pow(std::max(c, 0.0f), 1.0f / 2.2f); }
Vec3 toDisplay(Vec3 c) { return {toDisplay(c.x), toDisplay(c.y), toDisplay(c.z)}; }

// Local east / north / up of a body at hour angle `hour` (radians) and declination `dec`, seen from latitude
// `lat`, turned onto the area's compass (north at `north` radians: 0 = +Y, pi/2 = +X).
Vec3 bodyDirection(float hour, float dec, float lat, float north, float* elevationDegrees)
{
    const float east = -std::cos(dec) * std::sin(hour);
    const float northward = std::sin(dec) * std::cos(lat) - std::cos(dec) * std::cos(hour) * std::sin(lat);
    const float up = std::sin(dec) * std::sin(lat) + std::cos(dec) * std::cos(hour) * std::cos(lat);
    if (elevationDegrees != nullptr) {
        *elevationDegrees = std::asin(std::clamp(up, -1.0f, 1.0f)) / kRadians;
    }
    // North along (sin n, cos n), east a quarter turn clockwise from it: (cos n, -sin n).
    const float x = east * std::cos(north) + northward * std::sin(north);
    const float y = -east * std::sin(north) + northward * std::cos(north);
    return normalize(Vec3{x, y, up});
}

float declination(float dayOfYear)
{
    return 23.44f * kRadians * std::sin(2.0f * kPi * (284.0f + dayOfYear) / 365.0f);
}

// Sunlight through the air: Kasten-Young air mass, a per-channel optical depth (Rayleigh-like, blue first),
// normalised so the sun at the zenith is white. Low suns turn gold, then red.
Vec3 sunTransmittance(float elevationDegrees)
{
    const float e = std::max(elevationDegrees, -1.0f);
    const float airMass = 1.0f / (std::sin(std::max(e, 0.0f) * kRadians) + 0.50572f * std::pow(e + 6.07995f, -1.6364f));
    const float extra = std::max(airMass - 1.0f, 0.0f);
    const Vec3 depth{0.035f, 0.140f, 0.330f};
    return {std::exp(-extra * depth.x), std::exp(-extra * depth.y), std::exp(-extra * depth.z)};
}

// Linear radiance scale of the noon sun, the clear day sky and the night (see Units in Relight.h).
constexpr float kSunNoon = 2.4f;
constexpr Vec3 kDaySky{0.26f, 0.36f, 0.56f};
constexpr Vec3 kTwilightSky{0.30f, 0.17f, 0.14f};
constexpr Vec3 kNightSky{0.018f, 0.024f, 0.045f};
constexpr Vec3 kGroundAlbedo{0.30f, 0.26f, 0.21f};
constexpr float kMoonFull = 0.30f;

void refresh(SceneRelight& state, Scene& scene)
{
    const RelightSettings& s = state.settings;
    SkyState sky = state.timeOfDay ? skyAt(*state.timeOfDay, state.sky.hours) : skyFromScene(scene);
    sky.sunRadiance = sky.sunRadiance * s.sunIntensity;
    sky.moonRadiance = sky.moonRadiance * s.sunIntensity;
    sky.keyRadiance = sky.keyRadiance * s.sunIntensity;
    if (s.sunColour) {
        // Lane worlds: the file's sun hue at the time of day's brightness (retail tints sand and stone through a
        // coloured sun, e.g. Tatooine's gold); the moon keeps its own.
        const float level = std::max({sky.sunRadiance.x, sky.sunRadiance.y, sky.sunRadiance.z});
        const Vec3 colour = toLinear(*s.sunColour);
        const float peak = std::max({colour.x, colour.y, colour.z, 1e-4f});
        sky.sunRadiance = colour * (level / peak);
        if (!sky.keyIsMoon) {
            sky.keyRadiance = sky.sunRadiance;
        }
    }
    if (s.skyColour) {
        // The file's colour at the time of day's brightness.
        const float level = std::max({sky.skyRadiance.x, sky.skyRadiance.y, sky.skyRadiance.z});
        const Vec3 colour = toLinear(*s.skyColour);
        const float peak = std::max({colour.x, colour.y, colour.z, 1e-4f});
        sky.skyRadiance = colour * (level / peak);
    }
    if (s.groundColour) {
        const float level = std::max({sky.groundRadiance.x, sky.groundRadiance.y, sky.groundRadiance.z});
        const Vec3 colour = toLinear(*s.groundColour);
        const float peak = std::max({colour.x, colour.y, colour.z, 1e-4f});
        sky.groundRadiance = colour * (level / peak);
    }
    sky.skyRadiance = sky.skyRadiance * s.skyIntensity;
    sky.groundRadiance = sky.groundRadiance * s.skyIntensity;
    if (state.timeOfDay && state.timeOfDay->night) {
        // The night look's fill: less sky and bounce under the moon key, so the moon and the lamps model the scene
        // (a flat hemisphere is what makes a night read as an overcast day).
        const float fill = 1.0f + (state.timeOfDay->night->fill - 1.0f) * std::clamp(sky.night, 0.0f, 1.0f);
        sky.skyRadiance = sky.skyRadiance * fill;
        sky.groundRadiance = sky.groundRadiance * fill;
    }
    state.sky = sky;
    if (!state.timeOfDay) {
        return;
    }
    // The shared sun every other pass reads: direction, colour (display-referred, as the ARE stores it) and the
    // ambient, so the haze, the objects' binder and the ray tracer follow the time of day too.
    scene.sunPosition = sky.keyDirection * kSunDistance;
    scene.diffuse = toDisplay(sky.keyRadiance);
    scene.ambient = toDisplay((sky.skyRadiance + sky.groundRadiance) * 0.5f);
}

std::string text(Vec3 v)
{
    std::ostringstream out;
    out.precision(3);
    out << v.x << "," << v.y << "," << v.z;
    return out.str();
}

} // namespace

float wrapHours(float hours)
{
    float h = std::fmod(hours, 24.0f);
    return h < 0.0f ? h + 24.0f : h;
}

Vec3 solarDirection(float hours, float latitudeDegrees, float northAzimuthDegrees, float dayOfYear,
                    float* elevationDegrees)
{
    const float hour = (wrapHours(hours) - 12.0f) * 15.0f * kRadians;
    return bodyDirection(hour, declination(dayOfYear), latitudeDegrees * kRadians, northAzimuthDegrees * kRadians,
                         elevationDegrees);
}

Vec3 lunarDirection(float hours, float latitudeDegrees, float northAzimuthDegrees, float dayOfYear,
                    float* elevationDegrees)
{
    // Half a day behind the sun, on the other side of the equator, a little lower in the sky's arc.
    const float hour = (wrapHours(hours) - 12.0f) * 15.0f * kRadians + kPi + 20.0f * kRadians;
    return bodyDirection(hour, -declination(dayOfYear) * 0.8f, latitudeDegrees * kRadians,
                         northAzimuthDegrees * kRadians, elevationDegrees);
}

namespace {
// The hour angle (degrees) a moon with drift `drift` (degrees an hour) has turned since 18:00. From 18:00 to 06:00 it
// turns at 15 - drift; by day the same drift is balanced at 15 + drift, so a game day turns exactly 360 and the moon is in
// the same place each day. The clock has no day count to carry the drift across midnight, so this keeps it continuous.
float windowedHourAngle(float hours, float drift)
{
    float n = std::fmod(hours - 18.0f, 24.0f);
    if (n < 0.0f) {
        n += 24.0f;
    }
    return n <= 12.0f ? (15.0f - drift) * n : 15.0f * n + drift * (n - 24.0f);
}
} // namespace

Vec3 moonDirectionAt(const MoonDisc& moon, float hours, const TimeOfDaySettings& time, float* elevationDegrees)
{
    // The disc's place at its own time as the solar model's hour angle and declination: the inverse of bodyDirection
    // (east = x cos n - y sin n, northward = x sin n + y cos n, up = z, n the compass north).
    const float az = moon.azimuth * kRadians;
    const float el = moon.elevation * kRadians;
    const float north = time.northAzimuth * kRadians;
    const float x = std::sin(az) * std::cos(el);
    const float y = std::cos(az) * std::cos(el);
    const float up = std::sin(el);
    const float east = x * std::cos(north) - y * std::sin(north);
    const float northward = x * std::sin(north) + y * std::cos(north);
    const float lat = time.latitude * kRadians;
    const float dec = std::asin(std::clamp(std::sin(lat) * up + std::cos(lat) * northward, -1.0f, 1.0f));
    const float hourAtRef = std::atan2(-east, std::cos(lat) * up - std::sin(lat) * northward);
    // The sun turns 15 degrees a game hour (the game's 24 hours are one day). A moon of period P standard days on a day
    // of D standard hours loses 15 D / (24 P) degrees an hour against the sky: that is its drift, seen at night.
    const float drift = moon.periodDays > 0.0f ? 15.0f * time.dayHours / (24.0f * moon.periodDays) : 0.0f;
    const float hour = hourAtRef + (windowedHourAngle(hours, drift) - windowedHourAngle(moon.atHours, drift)) * kRadians;
    return bodyDirection(hour, dec, lat, north, elevationDegrees);
}

SkyState skyAt(const TimeOfDaySettings& time, float hours)
{
    SkyState sky;
    sky.hours = wrapHours(hours);
    sky.sunDirection = solarDirection(sky.hours, time.latitude, time.northAzimuth, time.dayOfYear, &sky.sunElevation);
    if (time.moonKeyDisc) {
        // "moon_key": "sky": the light comes from the moon the player sees, where that moon stands at this time.
        sky.moonDirection = moonDirectionAt(*time.moonKeyDisc, sky.hours, time, &sky.moonElevation);
    } else {
        sky.moonDirection =
            lunarDirection(sky.hours, time.latitude, time.northAzimuth, time.dayOfYear, &sky.moonElevation);
    }
    const float el = sky.sunElevation;

    // The sun: gold near the horizon, gone a little below it.
    const float horizon = smooth(-1.0f, 3.0f, el);
    sky.sunRadiance = sunTransmittance(el) * (kSunNoon * horizon);

    // The sky dome: day blue, a warm band through twilight, deep blue at night.
    const float day = smooth(-6.0f, 45.0f, el);
    const float twilight = smooth(-9.0f, -1.0f, el) * (1.0f - smooth(4.0f, 25.0f, el));
    sky.skyRadiance = mix(kNightSky, kDaySky, day) + kTwilightSky * (0.35f * twilight);

    // The moon carries the night: cool and dim, only once the sun has gone.
    const float moonUp = smooth(0.0f, 12.0f, sky.moonElevation);
    sky.moonRadiance = toLinear(time.moonColour) * (kMoonFull * time.moonIntensity * moonUp * (1.0f - day));
    sky.skyRadiance = sky.skyRadiance + toLinear(time.moonColour) * (0.03f * moonUp * (1.0f - day));

    // The key light the shadow map follows: the sun until it is well down, then the moon.
    sky.keyIsMoon = el < -2.0f;
    sky.keyDirection = sky.keyIsMoon ? sky.moonDirection : sky.sunDirection;
    sky.keyRadiance = sky.keyIsMoon ? sky.moonRadiance : sky.sunRadiance;

    // The bounce from the ground: its albedo under the key light and the sky.
    const float keyUp = std::max(sky.keyDirection.z, 0.0f);
    sky.groundRadiance = mul(kGroundAlbedo, sky.keyRadiance * keyUp + sky.skyRadiance);
    sky.night = 1.0f - smooth(-4.0f, 6.0f, el);
    return sky;
}

SkyState skyFromScene(const Scene& scene)
{
    SkyState sky;
    Vec3 direction = normalize(scene.sunPosition);
    if (scene.sceneLight != nullptr) {
        if (const std::optional<Vec3> asked = scene.sceneLight->sunDirection()) {
            direction = *asked;
        }
    }
    sky.sunDirection = direction;
    sky.sunElevation = std::asin(std::clamp(direction.z, -1.0f, 1.0f)) / kRadians;
    // The ARE's sun colour is its diffuse light at full strength on a white surface: a little more in linear
    // light than the display value, so a scene keeps its overall level.
    sky.sunRadiance = toLinear(scene.diffuse) * (kSunNoon / 2.0f);
    sky.keyDirection = direction;
    sky.keyRadiance = sky.sunRadiance;
    const Vec3 ambient = toLinear(scene.ambient + scene.dynamicAmbient);
    sky.skyRadiance = mul(ambient, Vec3{0.95f, 1.0f, 1.15f});
    sky.groundRadiance = mul(kGroundAlbedo, sky.sunRadiance * std::max(direction.z, 0.0f) + ambient);
    return sky;
}

std::vector<std::string> applyRelight(const SceneLight& file, Scene& scene)
{
    std::vector<std::string> log;
    if (!file.relight && !file.timeOfDay) {
        scene.relight = nullptr;
        return log;
    }
    auto state = std::make_shared<SceneRelight>();
    state->relight = file.relight.has_value();
    state->settings = file.relight.value_or(RelightSettings{});
    state->timeOfDay = file.timeOfDay;
    if (state->timeOfDay && state->timeOfDay->moonKeyFromSky) {
        // The brightest night disc of sky.moons: the moon key follows that disc through the time of day (skyAt).
        const MoonDisc* brightest = nullptr;
        for (const MoonDisc& moon : file.sky.moons) {
            if (brightest == nullptr || moon.night > brightest->night) {
                brightest = &moon;
            }
        }
        if (brightest != nullptr) {
            state->timeOfDay->moonKeyDisc = *brightest;
        }
    }
    state->fileLightCount = std::min(file.lights.size(), scene.lights.size());
    state->firstFileLight = scene.lights.size() - state->fileLightCount;
    state->sky.hours = file.timeOfDay ? wrapHours(file.timeOfDay->hours) : 12.0f;
    scene.relight = state;
    if (file.timeOfDay) {
        setTimeOfDay(scene, state->sky.hours);
        const TimeOfDaySettings& t = *file.timeOfDay;
        std::ostringstream line;
        line << "time of day " << state->sky.hours << " h, latitude " << t.latitude << ", north at " << t.northAzimuth
             << ", day " << t.dayOfYear << ": sun elevation " << state->sky.sunElevation << " (key "
             << (state->sky.keyIsMoon ? "moon" : "sun") << " " << text(state->sky.keyRadiance) << ")";
        log.push_back(line.str());
    } else {
        refresh(*state, scene);
    }
    if (state->relight) {
        const RelightSettings& s = state->settings;
        std::ostringstream line;
        line << "relight: lightmap ao " << s.lightmapAo << ", sun x" << s.sunIntensity << ", sky x" << s.skyIntensity
             << ", retail lights x" << s.retailLights << " (radius <= " << s.retailLightRadius << " m), roughness "
             << s.roughness << ", metalness " << s.metalness << ", shadows to " << s.shadowDistance << " m"
             << (s.creatures ? "" : ", creatures kept retail");
        if (s.secondSun > 0.0f) {
            line << ", second sun x" << s.secondSun;
        }
        if (s.sand) {
            line << ", sand on " << s.sand->textures.size() << " texture(s) (retro " << s.sand->retro << ", glint "
                 << s.sand->glint << ")";
        }
        log.push_back(line.str());
    }
    return log;
}

bool setTimeOfDay(Scene& scene, float hours)
{
    if (scene.relight == nullptr || !scene.relight->timeOfDay) {
        return false;
    }
    SceneRelight& state = *scene.relight;
    state.sky.hours = wrapHours(hours);
    refresh(state, scene);
    // The file's lamps that light up at night follow the dusk (the haze and the objects' binder read
    // Scene::lights; the relight pass reads the file and the sky).
    if (scene.sceneLight != nullptr) {
        const std::vector<SceneLight::Light>& lights = scene.sceneLight->lights;
        for (std::size_t i = 0; i < state.fileLightCount && i < lights.size(); ++i) {
            const SceneLight::Light& lamp = lights[i];
            const std::size_t at = state.firstFileLight + i;
            if (lampSwitches(lamp) && at < scene.lights.size()) {
                scene.lights[at].colour = lamp.colour * (lamp.intensity * lampLevel(lamp, i, state.sky, scene.clock));
            }
        }
    }
    return true;
}

namespace {

float lampHash01(std::uint32_t x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return static_cast<float>(x >> 8) * (1.0f / 16777216.0f);
}

} // namespace

bool lampSwitches(const SceneLight::Light& lamp)
{
    return lamp.onAt.has_value() || lamp.onAtNight || lamp.flicker > 0.0f;
}

float lampFlicker(const SceneLight::Light& lamp, std::size_t index, float seconds)
{
    if (lamp.flicker <= 0.0f) {
        return 1.0f;
    }
    const std::uint32_t id = static_cast<std::uint32_t>(index);
    const float t = seconds * lamp.flickerSpeed;
    constexpr float kTau = 6.2831853f;
    // A flame: two slow incommensurate sways and a smooth value noise at about 9 Hz (no strobing), each lamp out
    // of step with the others.
    const float sway = 0.45f * std::sin(kTau * (1.3f * t + lampHash01(id * 31u + 7u)))
        + 0.25f * std::sin(kTau * (3.7f * t + lampHash01(id * 57u + 11u)));
    const float u = 9.0f * t + 100.0f * lampHash01(id * 91u + 3u);
    const float cell = std::floor(u);
    const float f = u - cell;
    const std::uint32_t k = static_cast<std::uint32_t>(static_cast<std::int64_t>(cell) & 0xffffff);
    const float a = lampHash01(id * 7919u + k * 2654435761u) * 2.0f - 1.0f;
    const float b = lampHash01(id * 7919u + (k + 1u) * 2654435761u) * 2.0f - 1.0f;
    const float jitter = 0.3f * (a + (b - a) * f * f * (3.0f - 2.0f * f));
    return std::max(1.0f + 0.5f * lamp.flicker * (sway + jitter), 0.0f);
}

float lampLevel(const SceneLight::Light& lamp, std::size_t index, const SkyState& sky, float seconds)
{
    const float flicker = lampFlicker(lamp, index, seconds);
    if (!lamp.onAt) {
        return (lamp.onAtNight ? std::clamp(sky.night, 0.0f, 1.0f) : 1.0f) * flicker;
    }
    const std::uint32_t id = static_cast<std::uint32_t>(index);
    const float threshold = *lamp.onAt + lamp.spread * (2.0f * lampHash01(id * 2654435761u + 17u) - 1.0f);
    // How far the sun has sunk past this lamp's switch point, over its warm-up span: 0 off .. 1 fully on (the same
    // path backwards at dawn).
    const float p = std::clamp((threshold - sky.sunElevation) / std::max(lamp.warmupSpan, 0.01f), 0.0f, 1.0f);
    if (p <= 0.0f || p >= 1.0f) {
        return p * flicker;
    }
    if (lamp.warmup == SceneLight::Light::Warmup::Ramp) {
        return p * p * (3.0f - 2.0f * p) * flicker;
    }
    // A fluorescent tube striking: ten steps across the warm-up, each lit or dark by a fixed random draw that
    // favours lit as it warms; a lit step glows a little under full until the end.
    const std::uint32_t step = static_cast<std::uint32_t>(p * 10.0f);
    const bool lit = lampHash01(id * 977u + step * 7919u + 101u) < 0.2f + 0.8f * p;
    return (lit ? 0.55f + 0.45f * p : 0.04f) * flicker;
}

std::optional<LampGlow> lampGlowFor(const SceneLight* file, const std::string& texture, Vec3 centre, float tableStrength,
                                    float tableThreshold, bool tableChroma)
{
    LampGlow glow;
    const SceneLight::Light* first = nullptr;
    if (file != nullptr) {
        for (std::size_t i = 0; i < file->lights.size(); ++i) {
            const SceneLight::Light& lamp = file->lights[i];
            if (!lampSwitches(lamp)) {
                continue;
            }
            bool owns = false;
            if (!lamp.emissiveTextures.empty()) {
                owns = std::find(lamp.emissiveTextures.begin(), lamp.emissiveTextures.end(), texture)
                    != lamp.emissiveTextures.end();
            } else if (tableStrength > 0.0f) {
                const float radius = lamp.emissiveRadius < 0.0f ? 2.0f : lamp.emissiveRadius;
                owns = length(centre - lamp.position) <= radius;
            }
            if (owns) {
                glow.lamps.push_back(static_cast<std::uint32_t>(i));
                first = first == nullptr ? &lamp : first;
            }
        }
    }
    if (first == nullptr && tableStrength <= 0.0f) {
        return std::nullopt;
    }
    glow.strength = first != nullptr && first->emissiveStrength > 0.0f ? first->emissiveStrength
        : tableStrength > 0.0f                                          ? tableStrength
                                                                        : 4.0f;
    glow.threshold = first != nullptr && first->emissiveThreshold >= 0.0f ? first->emissiveThreshold
        : tableStrength > 0.0f                                            ? tableThreshold
                                                                          : 0.3f;
    glow.chroma = first != nullptr && first->emissiveChroma ? true : tableStrength > 0.0f && tableChroma;
    return glow;
}

float lampGlowStrength(const LampGlow& glow, const SceneLight* file, const SkyState& sky, float seconds)
{
    if (glow.lamps.empty() || file == nullptr) {
        return glow.strength;
    }
    float level = 0.0f;
    for (const std::uint32_t i : glow.lamps) {
        if (i < file->lights.size()) {
            level = std::max(level, lampLevel(file->lights[i], i, sky, seconds));
        }
    }
    return glow.strength * level;
}

float lampGlowFlicker(const LampGlow& glow, const SceneLight* file, float seconds)
{
    if (glow.lamps.empty() || file == nullptr) {
        return glow.strength;
    }
    float level = 0.0f;
    for (const std::uint32_t i : glow.lamps) {
        if (i < file->lights.size()) {
            level = std::max(level, lampFlicker(file->lights[i], i, seconds));
        }
    }
    return glow.strength * level;
}

void updateLampFlicker(Scene& scene)
{
    if (scene.relight == nullptr || scene.sceneLight == nullptr) {
        return;
    }
    const SceneRelight& state = *scene.relight;
    const std::vector<SceneLight::Light>& lights = scene.sceneLight->lights;
    for (std::size_t i = 0; i < state.fileLightCount && i < lights.size(); ++i) {
        const SceneLight::Light& lamp = lights[i];
        const std::size_t at = state.firstFileLight + i;
        if (lamp.flicker > 0.0f && at < scene.lights.size()) {
            scene.lights[at].colour = lamp.colour * (lamp.intensity * lampLevel(lamp, i, state.sky, scene.clock));
        }
    }
}

Vec3 sunDirection(const Scene& scene)
{
    if (scene.relight != nullptr) {
        return scene.relight->sky.keyDirection;
    }
    if (scene.sceneLight != nullptr) {
        if (const std::optional<Vec3> asked = scene.sceneLight->sunDirection()) {
            return *asked;
        }
    }
    return normalize(scene.sunPosition);
}

} // namespace ke::kotor
