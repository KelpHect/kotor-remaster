// Remaster procedural sky (lane atmos, kotor/SkyState.h): the atmosphere the sky-view pass integrates. Mirrors
// kotor/SkyState.cpp (kPlanet .. kOzone, the single-scattering march with a flat multiple-scattering term), in
// kilometres. Included after atmos_common.glsl.

const float kSkyPi = 3.14159265358979;
const float kSkyPlanet = 6360.0;
const float kSkyTop = 6460.0;
const float kSkyEyeHeight = 0.2;
const vec3 kSkyRayleigh = vec3(5.802e-3, 13.558e-3, 33.1e-3);
const float kSkyRayleighHeight = 8.0;
const float kSkyMieScatter = 3.996e-3;
const float kSkyMieExtinction = 4.40e-3;
const float kSkyMieHeight = 1.2;
const vec3 kSkyOzone = vec3(0.650e-3, 1.881e-3, 0.085e-3);
const int kSkyTransmittanceSteps = 16;
const int kSkyViewSteps = 24;

struct SkyMedium {
    vec3 scatterR;
    float scatterM;
    vec3 extinction;
};

SkyMedium skyMediumAt(float height, float turbidity)
{
    float r = exp(-height / kSkyRayleighHeight);
    float m = exp(-height / kSkyMieHeight) * turbidity;
    float ozone = max(0.0, 1.0 - abs(height - 25.0) / 15.0);
    SkyMedium s;
    s.scatterR = kSkyRayleigh * r;
    s.scatterM = kSkyMieScatter * m;
    s.extinction = kSkyRayleigh * r + vec3(kSkyMieExtinction * m) + kSkyOzone * ozone;
    return s;
}

bool skyHitsGround(float r, float mu)
{
    return mu < 0.0 && r * r * (mu * mu - 1.0) + kSkyPlanet * kSkyPlanet >= 0.0;
}

float skyExit(float r, float mu, float radius)
{
    float d = r * r * (mu * mu - 1.0) + radius * radius;
    return d < 0.0 ? -1.0 : -r * mu + sqrt(d);
}

vec3 skyTransmittance(float h, float mu, float turbidity)
{
    float r = kSkyPlanet + h;
    if (skyHitsGround(r, mu)) {
        return vec3(0.0);
    }
    float len = skyExit(r, mu, kSkyTop);
    float dt = len / float(kSkyTransmittanceSteps);
    vec3 depth = vec3(0.0);
    for (int i = 0; i < kSkyTransmittanceSteps; ++i) {
        float t = (float(i) + 0.5) * dt;
        float rr = sqrt(r * r + t * t + 2.0 * r * t * mu);
        depth += skyMediumAt(rr - kSkyPlanet, turbidity).extinction * dt;
    }
    return exp(-depth);
}

float skyRayleighPhase(float c)
{
    return 3.0 / (16.0 * kSkyPi) * (1.0 + c * c);
}

float skyMiePhase(float c)
{
    const float g = 0.8;
    float d = 1.0 + g * g - 2.0 * g * c;
    return (1.0 - g * g) / (4.0 * kSkyPi * d * sqrt(d));
}

// Toward `view` (world, z up), lit by two lights (top-of-atmosphere colours) in directions l0 and l1.
vec3 skyRadiance(vec3 view, vec3 l0, vec3 c0, vec3 l1, vec3 c1, float turbidity)
{
    float r = kSkyPlanet + kSkyEyeHeight;
    float mu = view.z;
    float len = skyHitsGround(r, mu) ? -r * mu - sqrt(max(r * r * (mu * mu - 1.0) + kSkyPlanet * kSkyPlanet, 0.0))
                                     : skyExit(r, mu, kSkyTop);
    len = max(len, 0.0);
    float a0 = dot(view, l0);
    float a1 = dot(view, l1);
    float pr0 = skyRayleighPhase(a0);
    float pm0 = skyMiePhase(a0);
    float pr1 = skyRayleighPhase(a1);
    float pm1 = skyMiePhase(a1);
    float dt = len / float(kSkyViewSteps);
    vec3 sum = vec3(0.0);
    vec3 throughput = vec3(1.0);
    for (int i = 0; i < kSkyViewSteps; ++i) {
        float t = (float(i) + 0.5) * dt;
        vec3 p = vec3(view.xy * t, r + view.z * t);
        float pr = length(p);
        float h = pr - kSkyPlanet;
        SkyMedium m = skyMediumAt(h, turbidity);
        vec3 up = p / pr;
        vec3 in0 = (m.scatterR * pr0 + vec3(m.scatterM * pm0)) * skyTransmittance(h, dot(up, l0), turbidity)
            + (m.scatterR + vec3(m.scatterM)) * (0.12 * max(l0.z + 0.1, 0.0));
        vec3 in1 = vec3(0.0);
        if (dot(c1, c1) > 0.0) {
            in1 = (m.scatterR * pr1 + vec3(m.scatterM * pm1)) * skyTransmittance(h, dot(up, l1), turbidity)
                + (m.scatterR + vec3(m.scatterM)) * (0.12 * max(l1.z + 0.1, 0.0));
        }
        vec3 step = exp(-m.extinction * dt);
        vec3 integral = (1.0 - step) / max(m.extinction, vec3(1e-7));
        sum += (in0 * c0 + in1 * c1) * integral * throughput;
        throughput *= step;
    }
    return sum;
}

// The sky-view table: u = compass azimuth / 2 pi (0 = +Y, a quarter = +X), v = elevation, denser at the horizon.
vec3 skyDirectionAt(vec2 uv)
{
    float azimuth = uv.x * 2.0 * kSkyPi;
    float l = uv.y * 2.0 - 1.0;
    float elevation = sign(l) * l * l * 0.5 * kSkyPi;
    return vec3(sin(azimuth) * cos(elevation), cos(azimuth) * cos(elevation), sin(elevation));
}

vec2 skyUvAt(vec3 dir)
{
    float azimuth = atan(dir.x, dir.y);
    float u = fract(azimuth / (2.0 * kSkyPi) + 1.0);
    float elevation = asin(clamp(dir.z, -1.0, 1.0));
    float l = sign(elevation) * sqrt(abs(elevation) / (0.5 * kSkyPi));
    return vec2(u, l * 0.5 + 0.5);
}
