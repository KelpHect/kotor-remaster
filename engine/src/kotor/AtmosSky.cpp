// Remaster procedural sky: the atmosphere the sky shader shares (shaders/atmos_sky.glsl mirrors kPlanet .. kOzone
// and the single-scattering march), lit by the shared sun and moon (kotor/Relight.h).

#include "kotor/AtmosSky.h"
#include "kotor/Relight.h"
#include "kotor/SceneLight.h"

#include <algorithm>
#include <cmath>

namespace ke::kotor {

namespace {

constexpr float kPi = 3.14159265358979323846f;
constexpr float kDegrees = kPi / 180.0f;

// Earth-like atmosphere in kilometres (Hillaire 2020, table 1).
constexpr float kPlanet = 6360.0f;
constexpr float kTop = 6460.0f;
constexpr float kEyeHeight = 0.2f;
const Vec3 kRayleigh{5.802e-3f, 13.558e-3f, 33.1e-3f};
constexpr float kRayleighHeight = 8.0f;
constexpr float kMieScatter = 3.996e-3f;
constexpr float kMieExtinction = 4.40e-3f;
constexpr float kMieHeight = 1.2f;
const Vec3 kOzone{0.650e-3f, 1.881e-3f, 0.085e-3f};

Vec3 mul(Vec3 a, Vec3 b) { return {a.x * b.x, a.y * b.y, a.z * b.z}; }
Vec3 expv(Vec3 v) { return {std::exp(v.x), std::exp(v.y), std::exp(v.z)}; }
float luma(Vec3 v) { return 0.2126f * v.x + 0.7152f * v.y + 0.0722f * v.z; }

struct Medium {
    Vec3 scatterR;
    float scatterM;
    Vec3 extinction;
};

Medium mediumAt(float height, float turbidity)
{
    const float r = std::exp(-height / kRayleighHeight);
    const float m = std::exp(-height / kMieHeight) * turbidity;
    const float ozone = std::max(0.0f, 1.0f - std::fabs(height - 25.0f) / 15.0f);
    Medium out;
    out.scatterR = kRayleigh * r;
    out.scatterM = kMieScatter * m;
    out.extinction = kRayleigh * r + Vec3{kMieExtinction * m, kMieExtinction * m, kMieExtinction * m} + kOzone * ozone;
    return out;
}

// Distance from a point at radius r along cos zenith mu to the sphere of radius R (the far hit), or -1.
float sphereExit(float r, float mu, float radius)
{
    const float d = r * r * (mu * mu - 1.0f) + radius * radius;
    return d < 0.0f ? -1.0f : -r * mu + std::sqrt(d);
}

bool hitsGround(float r, float mu)
{
    return mu < 0.0f && r * r * (mu * mu - 1.0f) + kPlanet * kPlanet >= 0.0f;
}

// Transmittance from height `h` (km) toward cos zenith mu, to the top of the atmosphere.
Vec3 transmittance(float h, float mu, float turbidity)
{
    const float r = kPlanet + h;
    if (hitsGround(r, mu)) {
        return {};
    }
    const float pathLength = sphereExit(r, mu, kTop);
    constexpr int kSteps = 32;
    const float dt = pathLength / kSteps;
    Vec3 depth{};
    for (int i = 0; i < kSteps; ++i) {
        const float t = (static_cast<float>(i) + 0.5f) * dt;
        const float rr = std::sqrt(r * r + t * t + 2.0f * r * t * mu);
        depth = depth + mediumAt(rr - kPlanet, turbidity).extinction * dt;
    }
    return expv(depth * -1.0f);
}

float rayleighPhase(float c) { return 3.0f / (16.0f * kPi) * (1.0f + c * c); }
float miePhase(float c)
{
    constexpr float g = 0.8f;
    const float d = 1.0f + g * g - 2.0f * g * c;
    return (1.0f - g * g) / (4.0f * kPi * d * std::sqrt(d));
}

// Single scattering plus a flat multiple-scattering term, toward world direction `view` (z up), lit by a light of
// colour `light` (top of the atmosphere) in direction `toLight`.
Vec3 skyRadiance(Vec3 view, Vec3 toLight, Vec3 light, float turbidity)
{
    const float r = kPlanet + kEyeHeight;
    const float mu = view.z;
    float pathLength = hitsGround(r, mu) ? -r * mu - std::sqrt(std::max(r * r * (mu * mu - 1.0f) + kPlanet * kPlanet, 0.0f))
                                     : sphereExit(r, mu, kTop);
    pathLength = std::max(pathLength, 0.0f);
    const float c = dot(view, toLight);
    const float pr = rayleighPhase(c);
    const float pm = miePhase(c);
    constexpr int kSteps = 24;
    const float dt = pathLength / kSteps;
    Vec3 sum{};
    Vec3 throughput{1.0f, 1.0f, 1.0f};
    for (int i = 0; i < kSteps; ++i) {
        const float t = (static_cast<float>(i) + 0.5f) * dt;
        const Vec3 p{view.x * t, view.y * t, r + view.z * t};
        const float pr2 = length(p);
        const float h = pr2 - kPlanet;
        const Medium m = mediumAt(h, turbidity);
        const Vec3 up = p * (1.0f / pr2);
        const Vec3 toSun = transmittance(h, dot(up, toLight), turbidity);
        const Vec3 scatter = m.scatterR * pr + Vec3{m.scatterM, m.scatterM, m.scatterM} * pm;
        const Vec3 multi = (m.scatterR + Vec3{m.scatterM, m.scatterM, m.scatterM}) * (0.12f * std::max(toLight.z + 0.1f, 0.0f));
        const Vec3 step = expv(m.extinction * -dt);
        const Vec3 in = mul(scatter, toSun) + multi;
        // Integrated over the step (Hillaire 2020 eq. 6 style).
        const Vec3 integral{(1.0f - step.x) / std::max(m.extinction.x, 1e-7f), (1.0f - step.y) / std::max(m.extinction.y, 1e-7f),
                            (1.0f - step.z) / std::max(m.extinction.z, 1e-7f)};
        sum = sum + mul(mul(in, integral), throughput);
        throughput = mul(throughput, step);
    }
    return mul(sum, light);
}

Vec3 directionAt(float azimuthDegrees, float elevationDegrees)
{
    const float a = azimuthDegrees * kDegrees;
    const float e = elevationDegrees * kDegrees;
    return {std::sin(a) * std::cos(e), std::cos(a) * std::cos(e), std::sin(e)};
}

float smooth(float a, float b, float x)
{
    const float t = std::clamp((x - a) / (b - a), 0.0f, 1.0f);
    return t * t * (3.0f - 2.0f * t);
}

// The sun's colour reaching the ground at this elevation, white at the top of the atmosphere; zero past the
// horizon with a short fade (the disc sets over ~1 degree).
Vec3 lightThrough(float elevationDegrees, float turbidity)
{
    const float clamped = std::max(elevationDegrees, 0.5f);
    const Vec3 t = transmittance(kEyeHeight, std::sin(clamped * kDegrees), turbidity);
    return t * smooth(-1.5f, 0.5f, elevationDegrees);
}

Vec3 hemisphere(Vec3 toLight, Vec3 light, float turbidity, Vec3& horizonOut)
{
    // Five directions: the zenith and four at 15 degrees; the horizon colour from the four.
    Vec3 sum = skyRadiance({0.0f, 0.0f, 1.0f}, toLight, light, turbidity);
    Vec3 horizon{};
    for (int i = 0; i < 4; ++i) {
        const Vec3 v = directionAt(45.0f + 90.0f * static_cast<float>(i), 15.0f);
        const Vec3 l = skyRadiance(v, toLight, light, turbidity);
        sum = sum + l;
        horizon = horizon + l;
    }
    horizonOut = horizon * 0.25f;
    return sum * 0.2f;
}

} // namespace

AtmosSky computeAtmosSky(const SkyParams& params, Vec3 sunDirection, Vec3 moonDirection)
{
    AtmosSky out;
    out.active = params.enabled;
    const float turbidity = std::max(params.turbidity, 0.0f);
    out.sunDirection = normalize(sunDirection);
    out.moonDirection = normalize(moonDirection);
    const float el = std::asin(std::clamp(out.sunDirection.z, -1.0f, 1.0f)) / kDegrees;
    const float mel = std::asin(std::clamp(out.moonDirection.z, -1.0f, 1.0f)) / kDegrees;
    out.sunElevation = el;
    out.moonElevation = mel;
    // Normalised so the sun at the zenith is white 1.
    const Vec3 zenith = transmittance(kEyeHeight, 1.0f, turbidity);
    const float zenithLuma = std::max(luma(zenith), 1e-4f);
    out.sunColour = lightThrough(el, turbidity) * (1.0f / zenithLuma);
    // Far brighter than the real moon (1/400000 of the sun): a game night must stay readable.
    const Vec3 moonTint{0.62f, 0.72f, 1.0f};
    out.moonColour = mul(moonTint, lightThrough(mel, turbidity)) * (0.22f * params.moonBrightness / zenithLuma);

    out.night = smooth(-2.0f, -12.0f, el);
    out.twilight = std::clamp(1.0f - std::fabs(el - 1.0f) / 9.0f, 0.0f, 1.0f);
    out.hazeDensityScale = 1.0f + params.twilightHaze * out.twilight + 0.3f * out.night;

    const Vec3 white{1.0f, 1.0f, 1.0f};
    Vec3 noonHorizon{};
    const Vec3 noon = hemisphere(directionAt(180.0f, 60.0f), white, turbidity, noonHorizon);
    Vec3 sunHorizon{};
    Vec3 moonHorizon{};
    const Vec3 sunSky = hemisphere(out.sunDirection, white, turbidity, sunHorizon);
    const Vec3 moonSky = mel > -2.0f ? hemisphere(out.moonDirection, out.moonColour * 0.5f, turbidity, moonHorizon) : Vec3{};
    const Vec3 airglow{0.010f, 0.014f, 0.030f};
    // The display-ready horizon: noon's horizon at 0.8 luminance.
    const float display = 0.8f / std::max(luma(noonHorizon), 1e-6f) * params.brightness;
    out.radianceScale = display;
    out.horizon = (sunHorizon + moonHorizon) * display + airglow;
    // The eye's partial adaptation: the sky's light against noon's, raised to -0.4 (dusk and night read).
    const float daylight = std::max(luma(sunSky + moonSky) / std::max(luma(noon), 1e-6f), 0.05f);
    out.skyAdaptation = std::min(std::pow(daylight, -0.4f), 2.5f);
    return out;
}

std::pair<Vec3, Vec3> sharedSunAndMoon(const Scene& scene)
{
    if (scene.relight != nullptr && scene.relight->timeOfDay) {
        return {scene.relight->sky.sunDirection, scene.relight->sky.moonDirection};
    }
    Vec3 sun = normalize(scene.sunPosition);
    if (scene.sceneLight != nullptr) {
        if (const std::optional<Vec3> asked = scene.sceneLight->sunDirection()) {
            sun = *asked;
        }
    }
    return {sun, sun * -1.0f};
}

} // namespace ke::kotor
