// Remaster worlds (lane worlds, docs/remaster/atmosphere.md "Worlds"): what the horizon, the volumetric clouds,
// the ground dust and the sun discs share. Included after atmos_common.glsl. Deterministic: every noise is a hash
// of the position, and everything that moves moves with the game clock (atmos.worldTime.x), never the wall clock.

const float kWorldsPi = 3.14159265358979;
const float kWorldsPlanet = 6360000.0; // metres: the curvature the far terrain and the cloud layer follow
const vec3 kWorldsLuma = vec3(0.2126, 0.7152, 0.0722);

// The frame's measurements (atmos_measure.comp, atmos_resolve.comp): this frame's sums and the smoothed means.
// Buckets: 0 the walkable terrain's far edge, 1 the painted backdrop's ground, 2 every surface (the scene's
// level), 3 the painted sky just above the backdrop's horizon.
const int kWorldsBuckets = 4;
const float kWorldsFixed = 256.0; // fixed point of the sums

layout(set = 0, binding = 11, std430) buffer AtmosMeasure {
    uint sums[16];
    vec4 means[4]; // linear rgb (before the exposure), w 1 = measured at least once
} measure;

uvec3 worldsPcg(uvec3 v)
{
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

float worldsHash(ivec3 cell)
{
    return float(worldsPcg(uvec3(cell)).x & 0xffffffu) / 16777215.0;
}

// Value noise, quintic fade, 0..1.
float worldsNoise3(vec3 p)
{
    ivec3 i = ivec3(floor(p));
    vec3 f = p - floor(p);
    vec3 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float a = mix(worldsHash(i), worldsHash(i + ivec3(1, 0, 0)), u.x);
    float b = mix(worldsHash(i + ivec3(0, 1, 0)), worldsHash(i + ivec3(1, 1, 0)), u.x);
    float c = mix(worldsHash(i + ivec3(0, 0, 1)), worldsHash(i + ivec3(1, 0, 1)), u.x);
    float d = mix(worldsHash(i + ivec3(0, 1, 1)), worldsHash(i + ivec3(1, 1, 1)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

float worldsNoise2(vec2 p)
{
    ivec2 i = ivec2(floor(p));
    vec2 f = p - floor(p);
    vec2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float a = worldsHash(ivec3(i, 17));
    float b = worldsHash(ivec3(i + ivec2(1, 0), 17));
    float c = worldsHash(ivec3(i + ivec2(0, 1), 17));
    float d = worldsHash(ivec3(i + ivec2(1, 1), 17));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

const int kWorldsFbmOctaves = 4;

// Fractal sums, normalised to 0..1. `octaves` is clamped to kWorldsFbmOctaves.
float worldsFbm2(vec2 p, int octaves)
{
    float sum = 0.0;
    float amplitude = 0.5;
    float total = 0.0;
    for (int i = 0; i < kWorldsFbmOctaves && i < octaves; ++i) {
        sum += worldsNoise2(p) * amplitude;
        total += amplitude;
        p = mat2(1.6, 1.2, -1.2, 1.6) * p + vec2(5.3, 1.9);
        amplitude *= 0.5;
    }
    return sum / max(total, 1e-4);
}

float worldsFbm3(vec3 p, int octaves)
{
    float sum = 0.0;
    float amplitude = 0.5;
    float total = 0.0;
    for (int i = 0; i < kWorldsFbmOctaves && i < octaves; ++i) {
        sum += worldsNoise3(p) * amplitude;
        total += amplitude;
        p = p * 2.03 + vec3(1.7, 9.2, 3.4);
        amplitude *= 0.5;
    }
    return sum / max(total, 1e-4);
}

// ---- the sun discs ----

// The scene's own suns toward `dir`: limb-darkened discs with a small aureole. Scene scale, before the exposure.
vec3 worldsSunDiscs(vec3 dir, float aboveHorizon)
{
    vec3 sum = vec3(0.0);
    int count = clamp(int(atmos.keyLight.w), 0, 4);
    for (int i = 0; i < 4 && i < count; ++i) {
        vec3 centre = atmos.sunDisc[i].xyz;
        float radius = max(atmos.sunDisc[i].w, 1e-4);
        float angle = acos(clamp(dot(dir, centre), -1.0, 1.0));
        vec3 colour = atmos.sunDiscColour[i].rgb;
        if (angle < radius * 1.05) {
            float x = min(angle / radius, 1.0);
            float mu = sqrt(max(1.0 - x * x, 0.0));
            float limb = 1.0 - atmos.sunDiscColour[i].w * (1.0 - mu);
            float edge = smoothstep(radius * 1.05, radius * 0.95, angle);
            sum += colour * limb * edge;
        }
        // The aureole: the bright forward scattering just around the disc (the procedural sky's own glow is
        // wider and fainter).
        float outside = max(angle - radius, 0.0);
        sum += colour * (0.03 * exp(-outside / (radius * 1.5)) + 0.003 * exp(-outside / 0.06));
    }
    return sum * aboveHorizon;
}

// Lane worlds: the planet's moons (sky.moons) over the sky colour `behind` (scene scale): each a sphere lit by the
// key sun (its phase), with procedural maria; by day its lit side adds a share of the sky behind it (a pale disc,
// the dark side is the sky), at night its own radiance. Soft edge, no aureole.
vec3 worldsMoons(vec3 dir, vec3 behind)
{
    int count = clamp(int(atmos.moonParams[0].x), 0, 4);
    if (count == 0) {
        return vec3(0.0);
    }
    vec3 toSun = dot(atmos.skySun.xyz, atmos.skySun.xyz) > 0.25 ? normalize(atmos.skySun.xyz) : vec3(0.0, 0.0, 1.0);
    float night = clamp(atmos.moonParams[0].y, 0.0, 1.0);
    float skyLuma = dot(behind, vec3(0.2126, 0.7152, 0.0722));
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 4 && i < count; ++i) {
        vec3 centre = atmos.moonDisc[i].xyz;
        float radius = max(atmos.moonDisc[i].w, 1e-4);
        float angle = acos(clamp(dot(dir, centre), -1.0, 1.0));
        if (angle > radius * 1.04) {
            continue;
        }
        // The point on the sphere seen along dir: x across the disc, the normal toward the viewer.
        float x = min(angle / radius, 1.0);
        vec3 side = dir - centre * dot(dir, centre);
        vec3 across = dot(side, side) > 1e-12 ? normalize(side) : vec3(0.0);
        vec3 normal = across * x - centre * sqrt(max(1.0 - x * x, 0.0));
        float lit = smoothstep(-0.05, 0.12, dot(normal, toSun));
        // Maria: low-frequency noise fixed on the sphere (the moon keeps its face).
        vec3 local = normal * 3.0 + vec3(float(i) * 7.3, 1.7, 4.1);
        float maria = smoothstep(0.42, 0.68, worldsNoise3(local)) * 0.7 + worldsNoise3(local * 4.0) * 0.3;
        float albedo = 1.0 - atmos.moonParams[i].z * maria;
        float edge = smoothstep(radius * 1.04, radius * 0.96, angle);
        float limb = 0.75 + 0.25 * sqrt(max(1.0 - x * x, 0.0));
        float shine = mix(atmos.moonParams[i].w, 1.0, lit);
        vec3 tint = atmos.moonColour[i].rgb / max(dot(atmos.moonColour[i].rgb, vec3(0.2126, 0.7152, 0.0722)), 1e-4);
        vec3 day = tint * (skyLuma * atmos.moonColour[i].w);
        vec3 nightLight = atmos.moonColour[i].rgb;
        sum += mix(day, nightLight + day, night) * (albedo * limb * shine * edge);
    }
    return sum;
}

// Lane worlds: the moons' full face by day ("sky": {"moon_day_face": f}, skyDaylight.x), over the finished sky (after
// the haze), as retail's painted dome shows them: a moon near the sun would otherwise be a new moon lost in the
// glare. The face is the sky's own luminance there, x 1.05 at its brightest, with the maria and the limb: a pale
// textured disc in any light, never darker than 0.79 x the sky. Only for a moon within 45 degrees of the sun; weighted
// by the day (night keeps worldsMoons) and by `open` (clouds and far terrain in front).
vec3 worldsDayMoonFace(vec3 dir, vec3 lit, float open)
{
    int count = clamp(int(atmos.moonParams[0].x), 0, 4);
    float weight = clamp(atmos.skyDaylight.x, 0.0, 1.0) * (1.0 - clamp(atmos.moonParams[0].y, 0.0, 1.0)) * open;
    if (count == 0 || weight <= 0.0) {
        return lit;
    }
    float skyLuma = dot(lit, vec3(0.2126, 0.7152, 0.0722));
    vec3 toSun = dot(atmos.skySun.xyz, atmos.skySun.xyz) > 0.25 ? normalize(atmos.skySun.xyz) : vec3(0.0, 0.0, 1.0);
    for (int i = 0; i < 4 && i < count; ++i) {
        vec3 centre = atmos.moonDisc[i].xyz;
        float radius = max(atmos.moonDisc[i].w, 1e-4);
        float angle = acos(clamp(dot(dir, centre), -1.0, 1.0));
        // Only a moon near the sun (full within 25 degrees, none past 45): there the phase is new and the glare
        // washes it out; further away worldsMoons' pale phase already reads (an opaque face there is a sticker).
        float nearSun = smoothstep(0.7071, 0.9063, dot(centre, toSun));
        if (angle > radius * 1.04 || nearSun <= 0.0) {
            continue;
        }
        float x = min(angle / radius, 1.0);
        vec3 side = dir - centre * dot(dir, centre);
        vec3 across = dot(side, side) > 1e-12 ? normalize(side) : vec3(0.0);
        vec3 normal = across * x - centre * sqrt(max(1.0 - x * x, 0.0));
        vec3 local = normal * 3.0 + vec3(float(i) * 7.3, 1.7, 4.1);
        float maria = smoothstep(0.42, 0.68, worldsNoise3(local)) * 0.7 + worldsNoise3(local * 4.0) * 0.3;
        float albedo = 1.0 - atmos.moonParams[i].z * maria;
        float limb = 0.75 + 0.25 * sqrt(max(1.0 - x * x, 0.0));
        float edge = smoothstep(radius * 1.04, radius * 0.96, angle);
        float tintLuma = dot(atmos.moonColour[i].rgb, vec3(0.2126, 0.7152, 0.0722));
        vec3 tint = tintLuma > 1e-6 ? atmos.moonColour[i].rgb / tintLuma : vec3(1.0);
        vec3 face = tint * (skyLuma * 1.05 * albedo * limb);
        lit = mix(lit, face, edge * weight * nearSun);
    }
    return lit;
}

// ---- the painted backdrop ----

// Sine of the elevation of a backdrop point seen from the backdrop's centre on the ground.
float worldsBackdropSin(vec3 world)
{
    vec3 d = world - atmos.horizon1.xyz;
    return d.z / max(length(d), 1e-3);
}

// 1 on the painted ground (below "keep_below"), 0 on the painted sky, a soft band between.
float worldsPaintedGround(vec3 world)
{
    float elevation = asin(clamp(worldsBackdropSin(world), -1.0, 1.0));
    float keep = asin(clamp(atmos.horizon0.z, -1.0, 1.0));
    return 1.0 - smoothstep(keep - atmos.horizon0.w, keep + atmos.horizon0.w, elevation);
}

// How much a painted texel below "keep_below" is ground (mesas, dunes) rather than the painted haze and sky down
// there: its chroma nearer the measured painted ground's than the painted sky band's. 1 without both means.
float worldsGroundLike(vec3 painted)
{
    vec4 ground = measure.means[1];
    vec4 skyBand = measure.means[3];
    if (ground.w < 0.5 || skyBand.w < 0.5) {
        return 1.0;
    }
    vec3 c = painted / max(painted.r + painted.g + painted.b, 1e-4);
    vec3 g = ground.rgb / max(ground.r + ground.g + ground.b, 1e-4);
    vec3 k = skyBand.rgb / max(skyBand.r + skyBand.g + skyBand.b, 1e-4);
    return smoothstep(-0.015, 0.015, distance(c, k) - distance(c, g));
}

// The painted ground in the light of the walkable terrain: its measured mean moved onto the terrain edge's, its
// saturation, then the aerial perspective of the distance the far terrain fades out at.
vec3 worldsMatchBackdrop(vec3 painted, vec3 horizonColour)
{
    vec4 edge = measure.means[0];
    vec4 ground = measure.means[1];
    vec3 matched = painted;
    if (edge.w > 0.5 && ground.w > 0.5) {
        vec3 ratio = clamp(edge.rgb / max(ground.rgb, vec3(1e-4)), vec3(0.2), vec3(5.0));
        matched = painted * mix(vec3(1.0), ratio, atmos.horizon0.x);
    }
    float luma = dot(matched, kWorldsLuma);
    matched = max(mix(vec3(luma), matched, atmos.horizon0.y), vec3(0.0));
    float distance = atmos.far2.y > 0.5 ? atmos.far1.w : atmos.horizon2.x * 4.0;
    float veil = 1.0 - exp(-distance / max(atmos.horizon2.y, 1.0));
    return mix(matched, horizonColour, veil);
}

// ---- the far terrain ----

// The height of the procedural dunes above their mean, at a world point. Transverse dunes across the wind: a
// gentle windward slope and a steep slip face, crests bent by a large noise, and a long swell under them.
float worldsDunes(vec2 xy)
{
    float a = atmos.far0.w;
    vec2 along = vec2(sin(a), cos(a));
    vec2 across = vec2(along.y, -along.x);
    float wavelength = max(atmos.far0.z, 1.0);
    float u = dot(xy, along) / wavelength;
    float v = dot(xy, across) / wavelength;
    u += 0.55 * (worldsFbm2(vec2(u, v) * 0.18 + 3.1, 3) - 0.5) * 4.0 + 0.25 * sin(v * 0.7);
    float f = fract(u);
    // Rise over 70 % of the wavelength, fall over the last 30 % (the slip face).
    float profile = f < 0.7 ? smoothstep(0.0, 0.7, f) : 1.0 - smoothstep(0.7, 1.0, f);
    float strength = 0.55 + 0.45 * worldsFbm2(vec2(u * 0.3, v * 0.45) + 7.7, 2);
    float swell = worldsFbm2(xy / (wavelength * 7.0) + 11.0, 3) - 0.5;
    return atmos.far0.y * (profile * strength - 0.5 + 1.2 * swell);
}

float worldsFarHeight(vec2 xy)
{
    return atmos.far0.x - atmos.far2.x + worldsDunes(xy);
}

// ---- the clouds ----

// Height in the cloud layer (0 bottom .. 1 top) of a point, on the curved planet under the eye.
float worldsCloudHeight(vec3 p)
{
    vec3 centre = vec3(atmos.eye.xy, atmos.horizon2.z - kWorldsPlanet);
    float r = length(p - centre) - kWorldsPlanet;
    return (r - atmos.cloud0.y) / max(atmos.cloud0.z, 1.0);
}

// Distances along `dir` from `origin` to the sphere of radius `radius` about the planet's centre (x entry, y exit;
// y < 0 when it misses).
vec2 worldsShell(vec3 origin, vec3 dir, float radius)
{
    vec3 centre = vec3(atmos.eye.xy, atmos.horizon2.z - kWorldsPlanet);
    vec3 o = origin - centre;
    float b = dot(o, dir);
    float c = dot(o, o) - radius * radius;
    float d = b * b - c;
    if (d < 0.0) {
        return vec2(-1.0);
    }
    float s = sqrt(d);
    return vec2(-b - s, -b + s);
}

// The weather map: how much cloud a column at `xy` holds (0..1), from the coverage, the type and the wind.
float worldsWeather(vec2 xy)
{
    int type = int(atmos.cloud1.x + 0.5);
    float cell = (type == 1 ? 9000.0 : type == 2 ? 7000.0
                      : type == 3                ? 12000.0
                                                 : 3200.0)
        * atmos.cloud1.y;
    vec2 p = (xy - atmos.cloud1.zw) / cell + atmos.cloud3.w * 13.7;
    if (type == 2) {
        // Cirrus: streaks drawn out along the wind.
        float a = atmos.far2.w;
        vec2 along = vec2(sin(a), cos(a));
        p = vec2(dot(p, along) * 0.25, dot(p, vec2(along.y, -along.x)) * 2.5);
    }
    float n = worldsFbm2(p, 4);
    float coverage = atmos.cloud0.x;
    if (type == 3) {
        return coverage * (0.6 + 0.4 * n);
    }
    // Coverage 0.5 puts about half the sky under some cloud.
    return clamp((n - (1.0 - coverage) * 0.75 - 0.1) / 0.3, 0.0, 1.0);
}

// Extinction per metre at a point of the layer. `detail` adds the small erosion (off for the shadow map).
float worldsCloudDensity(vec3 p, float h, bool detail)
{
    if (h <= 0.0 || h >= 1.0) {
        return 0.0;
    }
    float weather = worldsWeather(p.xy);
    if (weather <= 0.001) {
        return 0.0;
    }
    int type = int(atmos.cloud1.x + 0.5);
    float profile;
    float sigma;
    float puff;
    if (type == 0) {
        // Cumulus: flat bases, rounded tops that rise where the column is thick.
        profile = smoothstep(0.0, 0.08, h) * smoothstep(0.25 + 0.75 * weather, 0.15 + 0.5 * weather, h);
        sigma = 0.05;
        puff = 700.0;
    } else if (type == 1) {
        profile = smoothstep(0.0, 0.2, h) * smoothstep(1.0, 0.6, h);
        sigma = 0.02;
        puff = 1400.0;
    } else if (type == 2) {
        profile = smoothstep(0.0, 0.4, h) * smoothstep(1.0, 0.5, h);
        sigma = 0.004;
        puff = 1800.0;
    } else {
        profile = smoothstep(0.0, 0.5, h) * smoothstep(1.0, 0.4, h);
        sigma = 0.0012;
        puff = 4000.0;
    }
    float base = weather * profile;
    if (base <= 0.001) {
        return 0.0;
    }
    vec3 wind = vec3(atmos.cloud1.zw, 0.0);
    vec3 q = (p - wind) / (puff * atmos.cloud1.y);
    // A slow boil: the shape noise drifts upward with the clock.
    q.z -= atmos.worldTime.x * 0.0008;
    float shape = worldsFbm3(q, 3);
    float d = clamp((shape - (1.0 - base)) / max(base, 0.05), 0.0, 1.0);
    if (detail && d > 0.0 && type <= 1) {
        float erosion = worldsFbm3(q * 5.3 + 2.1, 2);
        d = clamp(d - (1.0 - d) * erosion * 0.45, 0.0, 1.0);
    }
    return d * sigma * atmos.cloud0.w;
}
