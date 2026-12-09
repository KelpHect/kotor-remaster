// Remaster worlds, the volumetric cloud model (docs/remaster/atmosphere.md "Clouds"): what the cloud march and the
// cloud shadow map share. Included after atmos_common.glsl, atmos_sky.glsl and atmos_worlds.glsl.
//
// After Schneider 2015 and 2017 (Horizon Zero Dawn, Nubis): a weather map says how much cloud a column holds and how
// tall it grows; a height gradient per cloud type shapes the column (flat bases, rounded tops); a tileable
// Perlin-Worley volume gives the billows and a Worley volume erodes the edges (wispy at the base, billowy at the
// top). Both volumes are built once by atmos_cloudnoise.comp. Everything moves with the game clock.

layout(set = 0, binding = 19) uniform sampler3D cloudBase;   // r Perlin-Worley, gba Worley fbm (4, 8, 16 cells)
layout(set = 0, binding = 20) uniform sampler3D cloudDetail; // rgb Worley fbm (2, 4, 8 cells)

const float kCloudBaseTile = 7000.0;    // metres: one repeat of the base volume (its Worley cells ~1.75 km: big clouds)
const float kCloudDetailTile = 900.0;   // metres: one repeat of the erosion volume
const float kCloudWeatherTile = 48000.0; // metres: the weather map's large repeat (a second one 2 x finer): fields
const float kCloudSigma = 0.05;         // extinction per metre of the densest cumulus, x "density" (translucent edges)

float cloudRemap(float v, float a, float b, float c, float d)
{
    return c + (v - a) / max(b - a, 1e-5) * (d - c);
}

// The wind's offset (m) and the slow rise of the billows.
vec3 cloudWind()
{
    return vec3(atmos.cloud1.zw, -atmos.worldTime.x * 0.6);
}

struct CloudColumn {
    float cover; // 0..1: how much of the column is cloud
    float top;   // 0..1: the height (share of the layer) its tops reach
};

// The weather map: two slices of the base volume's Worley cells, one at the cluster scale and one at the single
// cloud's. Coverage c puts about c of the sky under some cloud (the threshold is calibrated on the volume).
CloudColumn cloudWeather(vec2 xy)
{
    float scale = max(atmos.cloud1.y, 0.05);
    vec2 uv = (xy - atmos.cloud1.zw) / (kCloudWeatherTile * scale) + atmos.cloud3.w * 0.137;
    int type = int(atmos.cloud1.x + 0.5);
    if (type == 2) {
        // Cirrus: streaks drawn out along the wind.
        float a = atmos.far2.w;
        vec2 along = vec2(sin(a), cos(a));
        uv = vec2(dot(uv, along) * 0.3, dot(uv, vec2(along.y, -along.x)) * 2.5);
    }
    // A domain warp from the volume's own fbm turns the round Worley cells into irregular lobes.
    vec2 warp = textureLod(cloudBase, vec3(uv * 1.7 + 0.53, 0.91), 0.0).ba - 0.45;
    uv += warp * 0.09;
    vec4 large = textureLod(cloudBase, vec3(uv, 0.31), 0.0);
    vec4 small = textureLod(cloudBase, vec3(uv * 2.0 + 0.27, 0.73), 0.0);
    float field = large.g * 0.55 + small.g * 0.45;
    float coverage = clamp(atmos.cloud0.x, 0.0, 1.0);
    CloudColumn column;
    if (type == 1 || type == 3) {
        // Stratus and haze: a sheet, thinner where the field is low.
        column.cover = coverage * (0.55 + 0.45 * smoothstep(0.3, 0.6, field));
        column.top = 1.0;
        return column;
    }
    float threshold = 0.585 - 0.25 * coverage;
    // A soft ramp (connected fields with thinning edges, not cut-out puffs), at most 0.85 so the billows still carve
    // the inside of a full column.
    column.cover = 0.85 * smoothstep(threshold - 0.14, threshold + 0.14, field);
    // Thicker columns grow taller: small fair-weather puffs at the edges of a field, a few towers inside it.
    column.top = clamp(0.3 + 0.7 * smoothstep(threshold, threshold + 0.2, field) * (0.55 + 0.45 * large.b * 1.6), 0.0, 1.0);
    return column;
}

// The share of the column's density at height h (0 base .. 1 top of the layer) for this cloud type.
float cloudHeightGradient(float h, CloudColumn column, int type)
{
    if (type == 0) {
        // Cumulus: a flat base, a rounded top at the column's own height.
        // Lower toward the column's edge, so each cloud domes instead of ending in a cliff.
        float top = max(column.top * (0.45 + 0.55 * clamp(column.cover / 0.85, 0.0, 1.0)), 0.12);
        // A soft base (no flat cut seen edge-on at the horizon) and a long rounded fall-off to the top.
        return smoothstep(0.0, 0.2, h) * (1.0 - smoothstep(top * 0.35, top, h));
    }
    if (type == 1) {
        return smoothstep(0.0, 0.15, h) * (1.0 - smoothstep(0.5, 0.9, h));
    }
    if (type == 2) {
        return smoothstep(0.0, 0.4, h) * (1.0 - smoothstep(0.5, 1.0, h));
    }
    return smoothstep(0.0, 0.5, h) * (1.0 - smoothstep(0.4, 1.0, h));
}

// Extinction per metre at a point of the layer (h its height in it). `detail` adds the erosion (the view march
// only; the light march and the shadow map take the base shape).
float cloudDensity(vec3 p, float h, bool detail)
{
    if (h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    CloudColumn column = cloudWeather(p.xy);
    if (column.cover <= 0.002) {
        return 0.0;
    }
    int type = int(atmos.cloud1.x + 0.5);
    float gradient = cloudHeightGradient(h, column, type);
    if (gradient <= 0.002) {
        return 0.0;
    }
    float scale = max(atmos.cloud1.y, 0.05);
    vec3 q = (p - cloudWind()) / (kCloudBaseTile * scale);
    vec4 n = textureLod(cloudBase, q, 0.0);
    float fbm = n.g * 0.625 + n.b * 0.25 + n.a * 0.125;
    float shape = clamp(cloudRemap(n.r, fbm - 1.0, 1.0, 0.0, 1.0), 0.0, 1.0);
    float base = clamp(cloudRemap(shape * gradient, 1.0 - column.cover, 1.0, 0.0, 1.0), 0.0, 1.0) * column.cover;
    if (base <= 0.0) {
        return 0.0;
    }
    if (detail) {
        // The erosion moves a little faster than the body (shear), so the edges change as the cloud drifts.
        vec3 d = (p - cloudWind() * 1.15) / (kCloudDetailTile * scale);
        vec3 e = textureLod(cloudDetail, d, 0.0).rgb;
        float efbm = e.r * 0.625 + e.g * 0.25 + e.b * 0.125;
        float erosion = mix(efbm, 1.0 - efbm, clamp(h * 6.0, 0.0, 1.0));
        base = clamp(cloudRemap(base, erosion * 0.55 * atmos.cloud5.x, 1.0, 0.0, 1.0), 0.0, 1.0);
    }
    float sigma = type == 0 ? kCloudSigma : type == 1 ? 0.02
        : type == 2                                   ? 0.004
                                                      : 0.0012;
    return base * sigma * atmos.cloud0.w;
}

// The sun's irradiance at a point at `height` metres above the ground (on the sky's scale, before the exposure):
// the atmosphere's transmittance from that height, so clouds stay lit (gold, then red) after the sun has set for
// the eye, and the planet's shadow climbs up the layer, softened by the sun's disc and the refraction.
vec3 cloudSunAt(vec3 p, float height, vec3 toSun, float zenithLuma)
{
    if (atmos.cloud4.w <= 0.0) {
        return atmos.keyLight.rgb * smoothstep(-0.03, 0.02, toSun.z);
    }
    vec3 centre = vec3(atmos.eye.xy, atmos.horizon2.z - kWorldsPlanet);
    vec3 up = normalize(p - centre);
    float hKm = max(height, 0.0) * 0.001 + kSkyEyeHeight;
    float r = kSkyPlanet + hKm;
    float mu = dot(up, toSun);
    float muHorizon = -sqrt(max(1.0 - (kSkyPlanet / r) * (kSkyPlanet / r), 0.0));
    float visible = smoothstep(muHorizon - 0.004, muHorizon + 0.006, mu + 0.008);
    if (visible <= 0.0) {
        return vec3(0.0);
    }
    vec3 t = skyTransmittance(hKm, max(mu, muHorizon + 0.002), atmos.skySun.w);
    return t * (visible * atmos.cloud4.w / max(zenithLuma, 1e-4));
}
