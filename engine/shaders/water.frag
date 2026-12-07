#version 460
// Remaster water (lane water, render/VulkanWater.h, docs/remaster/water.md): our own water surface in place of
// retail's water and surf planes, from a scene light file's "water" block. A full-screen pass that finds where the
// view ray meets each water body (a height, a rectangle and a top-down mask), its surface a Gerstner sum around the
// wind plus fine ripples, all animated by the scene clock. Builds:
//   (none)          the scene pass between the blended and the additive surfaces: refraction of what lies below
//                   (screen space), depth absorption, in-scatter, Fresnel reflection (the ray-traced one from
//                   rt_reflections.comp where it ran, else screen space, else the sky), the sun glint, subsurface
//                   light on the crests, shore and crest foam; writes the colour, motion and reactive targets.
//   WATER_DEPTH     depth only (gl_FragDepth): the scene depth after the colour pass, and the haze depth.
//   WATER_GBUFFER   the ray tracing G-buffer (gbuffer.frag RM_TRACED's targets): the wave normal and the Water
//                   material, so rt_reflections.comp traces the water's mirror ray.
//   WATER_MIRROR    the mirror layer (gbuffer.frag RM_MIRROR's targets).
// No ray queries: rays run only from compute.

layout(location = 0) in vec2 vUv;

const int kWaterWaves = 8;
const int kWaterHeightWaves = 4; // the ones the intersection follows (the rest only bend the normal)
const int kWaterBodies = 4;
const int kWaterMarchSteps = 16;
const int kWaterRefineSteps = 5;
const int kWaterSsrSteps = 24;
const float kWaterPi = 3.14159265358979;
const int kWaterBlurTaps = 5;
const vec2 kWaterBlurPattern[kWaterBlurTaps] = vec2[](vec2(0.0), vec2(1.0, 0.3), vec2(-0.3, 1.0), vec2(-1.0, -0.3),
                                                      vec2(0.3, -1.0));
const float kSceneGamma = 2.2;

layout(set = 0, binding = 0, std140) uniform WaterFrame {
    mat4 invViewProj;   // this frame's jittered clip -> world
    mat4 viewProj;      // jittered world -> clip (the depth the scene was drawn with)
    mat4 unjittered;    // this frame without the jitter (motion vectors)
    mat4 previous;      // the last frame without its jitter
    vec4 eye;           // xyz, w = seconds (the scene clock x speed)
    vec4 sunDirection;  // xyz toward the key light, w = 1 when it is up
    vec4 sunRadiance;   // linear rgb, w = the glint's roughness
    vec4 skyZenith;     // linear rgb straight up, w = the sky-view table's scale (0: no table)
    vec4 skyHorizon;    // linear rgb at the horizon, w = reflection strength
    vec4 shallow;       // linear in-scattered colour where thin, w = scattering
    vec4 deep;          // linear where deep, w = refraction strength
    vec4 absorption;    // per metre, w = subsurface
    vec4 foam;          // x overall, y shore width (m), z crest, w F0 (the Water material's)
    vec4 detail;        // x strength, y frequency (1 / m), zw the wind's direction
    vec4 misc;          // x pixel angle (radians), y fog near, z fog far (0 = no fog), w the material record
    vec4 fogColour;     // rgb gamma-encoded like the scene, w = 1 traced reflections are valid this frame
    vec4 extent;        // width, height, 1 / width, 1 / height
    vec4 params;        // x body count, y largest total amplitude, z frame, w reactive
    vec4 optics;        // x turbidity (per metre), y reflection blur, z wet sand height, w swash run-up (m)
    vec4 waveA[kWaterWaves]; // xy direction, z wavenumber, w amplitude
    vec4 waveB[kWaterWaves]; // x angular frequency, y steepness, z phase, w wavelength
    vec4 bodyRect[kWaterBodies]; // min x, min y, max x, max y
    vec4 bodyInfo[kWaterBodies]; // x height, y mask layer (-1 none), z 1 = infinite, w total amplitude
    vec4 bodyWave[kWaterBodies]; // x the waves' share (small and sheltered water ~0), y the ripples', z shore jitter (m)
} water;

layout(set = 0, binding = 3) uniform sampler2DArray waterMasks;

#if !defined(WATER_DEPTH) && !defined(WATER_GBUFFER) && !defined(WATER_MIRROR)
#define WATER_SHADE
layout(set = 0, binding = 1) uniform sampler2D sceneColour; // a copy of the scene target (gamma-encoded)
layout(set = 0, binding = 2) uniform sampler2D sceneDepth;  // the scene depth (read-only)
layout(set = 0, binding = 4) uniform sampler2D skyView;     // the atmosphere's sky-view table (or a stand-in)
layout(set = 0, binding = 5) uniform sampler2D traced;      // rt_reflections.comp: rgb, a = 1 hit (mirror layer)
layout(location = 0) out vec4 outColour;
layout(location = 1) out vec2 outMotion;
layout(location = 2) out float outReactive;
#elif defined(WATER_GBUFFER)
layout(location = 0) out vec4 outNormal;
layout(location = 1) out vec4 outAlbedo;
layout(location = 2) out vec4 outShade;
layout(location = 3) out vec4 outGeometry;
#elif defined(WATER_MIRROR)
layout(location = 0) out vec4 outShade;
layout(location = 1) out vec4 outGeometry;
#endif

// ---- waves ----------------------------------------------------------------------------------------------------

float waveFade(int i, float footprint)
{
    // A wave shorter than a few pixels at this distance would only shimmer (and smear in the upscaler).
    return clamp(water.waveB[i].w / max(footprint, 1e-4) * 0.25 - 0.5, 0.0, 1.0);
}

float waterHeight(vec2 p, float t, float share)
{
    if (share <= 0.0) {
        return 0.0;
    }
    float h = 0.0;
    for (int i = 0; i < kWaterHeightWaves; ++i) {
        vec4 a = water.waveA[i];
        vec4 b = water.waveB[i];
        h += a.w * sin(a.z * dot(a.xy, p) - b.x * t + b.z);
    }
    return h * share;
}

// Value noise with its derivatives (xy) and value (z).
float waterHash(vec2 p)
{
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

vec3 waterNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    vec2 du = 6.0 * f * (1.0 - f);
    float a = waterHash(i);
    float b = waterHash(i + vec2(1.0, 0.0));
    float c = waterHash(i + vec2(0.0, 1.0));
    float d = waterHash(i + vec2(1.0, 1.0));
    float k1 = b - a;
    float k2 = c - a;
    float k3 = a - b - c + d;
    return vec3(du * vec2(k1 + k3 * u.y, k2 + k3 * u.x), a + k1 * u.x + k2 * u.y + k3 * u.x * u.y);
}

// The surface at p: the normal (Gerstner, then ripples) and the crest factor (0 trough .. 1 sharp crest).
vec3 waterNormal(vec2 p, float t, float footprint, vec2 share, out float crest)
{
    vec3 n = vec3(0.0, 0.0, 1.0);
    float sharp = 0.0;
    float sharpest = 1e-4;
    for (int i = 0; i < kWaterWaves; ++i) {
        vec4 a = water.waveA[i];
        vec4 b = water.waveB[i];
        float fade = waveFade(i, footprint);
        float phase = a.z * dot(a.xy, p) - b.x * t + b.z;
        float ka = a.z * a.w * fade * share.x;
        float c = cos(phase);
        float s = sin(phase);
        n.xy -= a.xy * (ka * c);
        n.z -= b.y * ka * s;
        sharp += b.y * ka * s;
        sharpest += b.y * ka;
    }
    // How near this point is to every wave cresting at once (1).
    crest = clamp(sharp / sharpest, 0.0, 1.0);
    // Ripples: two layers of noise drifting with the wind at different scales and angles.
    float strength = water.detail.x * share.y * clamp(1.5 - footprint * water.detail.y * 6.0, 0.0, 1.0);
    if (strength > 0.0) {
        vec2 wind = water.detail.zw;
        vec2 side = vec2(-wind.y, wind.x);
        float f = water.detail.y;
        vec2 q1 = vec2(dot(p, wind), dot(p, side)) * f - vec2(t * 0.45, 0.0);
        vec2 q2 = vec2(dot(p, wind + side * 0.6), dot(p, side - wind * 0.6)) * (f * 2.3) - vec2(t * 0.7, t * 0.2);
        vec3 r1 = waterNoise(q1);
        vec3 r2 = waterNoise(q2 + 17.0);
        // The noise gradients back from the drifting frames to world xy, as slopes (0.10 and 0.05 at most).
        vec2 slope = (r1.x * wind + r1.y * side) * 0.10 + (r2.x * (wind + side * 0.6) + r2.y * (side - wind * 0.6)) * 0.05;
        n.xy -= slope * strength;
    }
    return normalize(n);
}

// ---- the view ray against the bodies --------------------------------------------------------------------------

struct WaterHit {
    bool hit;
    float t;      // along the ray, metres
    vec3 position;
    int body;
};

float bodyMask(int body, vec2 p)
{
    vec4 rect = water.bodyRect[body];
    vec4 info = water.bodyInfo[body];
    if (info.z > 0.5) {
        return 1.0;
    }
    if (p.x < rect.x || p.y < rect.y || p.x > rect.z || p.y > rect.w) {
        return 0.0;
    }
    if (info.y < -0.5) {
        return 1.0;
    }
    vec2 uv = (p - rect.xy) / max(rect.zw - rect.xy, vec2(1e-3));
    return textureLod(waterMasks, vec3(uv, info.y), 0.0).r;
}

WaterHit traceWater(vec3 origin, vec3 dir)
{
    WaterHit best;
    best.hit = false;
    best.t = 1e30;
    best.position = vec3(0.0);
    best.body = -1;
    float t = water.eye.w;
    int count = int(water.params.x);
    for (int b = 0; b < kWaterBodies; ++b) {
        if (b >= count) {
            break;
        }
        float h = water.bodyInfo[b].x;
        float amp = water.bodyInfo[b].w;
        float share = water.bodyWave[b].x;
        if (origin.z < h - amp) {
            continue; // under the water: not drawn from below
        }
        if (dir.z > -1e-5 && origin.z > h + amp) {
            continue;
        }
        float t0 = dir.z < -1e-5 ? max((h + amp - origin.z) / dir.z, 0.0) : 0.0;
        float t1 = dir.z < -1e-5 ? (h - amp - origin.z) / dir.z : 6000.0;
        t1 = min(t1, 6000.0);
        if (t0 >= best.t || t1 <= t0) {
            continue;
        }
        // March the height field from the top of the wave slab to its bottom, then bisect the crossing.
        float lo = t0;
        float hi = t1;
        float fLo = origin.z + dir.z * lo - (h + waterHeight(origin.xy + dir.xy * lo, t, share));
        bool crossed = fLo <= 0.0;
        if (!crossed) {
            for (int i = 1; i <= kWaterMarchSteps; ++i) {
                float s = float(i) / float(kWaterMarchSteps);
                float tt = mix(t0, t1, s * s);
                vec3 q = origin + dir * tt;
                float f = q.z - (h + waterHeight(q.xy, t, share));
                if (f <= 0.0) {
                    hi = tt;
                    crossed = true;
                    break;
                }
                lo = tt;
            }
            if (!crossed) {
                hi = t1;
            }
            for (int i = 0; i < kWaterRefineSteps; ++i) {
                float mid = 0.5 * (lo + hi);
                vec3 q = origin + dir * mid;
                if (q.z - (h + waterHeight(q.xy, t, share)) > 0.0) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
        } else {
            hi = lo;
        }
        float tHit = 0.5 * (lo + hi);
        vec3 p = origin + dir * tHit;
        if (bodyMask(b, p.xy) < 0.5) {
            continue;
        }
        if (tHit < best.t) {
            best.hit = true;
            best.t = tHit;
            best.position = p;
            best.body = b;
        }
    }
    return best;
}

vec3 worldAt(vec2 uv, float depth)
{
    vec4 w = water.invViewProj * vec4(uv * 2.0 - 1.0, depth, 1.0);
    return w.xyz / w.w;
}

vec3 viewRay(vec2 uv)
{
    return normalize(worldAt(uv, 0.5) - worldAt(uv, 0.0));
}

float clipDepth(vec3 p)
{
    vec4 clip = water.viewProj * vec4(p, 1.0);
    return clip.z / clip.w;
}

#ifdef WATER_SHADE
// ---- shading --------------------------------------------------------------------------------------------------

vec3 decode(vec3 c) { return pow(max(c, vec3(0.0)), vec3(kSceneGamma)); }
vec3 encode(vec3 c) { return pow(max(c, vec3(0.0)), vec3(1.0 / kSceneGamma)); }

vec2 skyUvAt(vec3 dir)
{
    float azimuth = atan(dir.x, dir.y);
    float u = fract(azimuth / (2.0 * kWaterPi) + 1.0);
    float elevation = asin(clamp(dir.z, -1.0, 1.0));
    float l = sign(elevation) * sqrt(abs(elevation) / (0.5 * kWaterPi));
    return vec2(u, l * 0.5 + 0.5);
}

// The sky toward dir (linear): the atmosphere's sky-view table when it runs, else a gradient from the horizon to
// the zenith with the sun's glow.
vec3 skyAt(vec3 dir)
{
    dir.z = max(dir.z, 0.0);
    dir = normalize(dir);
    float cosSun = max(dot(dir, water.sunDirection.xyz), 0.0);
    vec3 glow = water.sunRadiance.rgb * (0.08 * pow(cosSun, 12.0) + 0.6 * pow(cosSun, 600.0)) * water.sunDirection.w;
    if (water.skyZenith.w > 0.0) {
        return textureLod(skyView, skyUvAt(dir), 0.0).rgb * water.skyZenith.w + glow * 0.25;
    }
    vec3 base = mix(water.skyHorizon.rgb, water.skyZenith.rgb, pow(dir.z, 0.45));
    return base + glow;
}

// Screen-space reflection: march the reflected ray in world space, test against the scene depth.
bool screenReflection(vec3 origin, vec3 dir, out vec3 colour)
{
    colour = vec3(0.0);
    const float kReach = 80.0;
    float previousT = 0.0;
    for (int i = 1; i <= kWaterSsrSteps; ++i) {
        float s = float(i) / float(kWaterSsrSteps);
        float t = kReach * s * s + 0.05;
        vec3 q = origin + dir * t;
        vec4 clip = water.viewProj * vec4(q, 1.0);
        if (clip.w <= 1e-4) {
            return false;
        }
        vec2 uv = clip.xy / clip.w * 0.5 + 0.5;
        if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0)))) {
            return false;
        }
        float d = textureLod(sceneDepth, uv, 0.0).r;
        if (d < 1.0) {
            vec3 scene = worldAt(uv, d);
            float sceneDistance = length(scene - water.eye.xyz);
            float rayDistance = length(q - water.eye.xyz);
            float thickness = 0.6 + (t - previousT) * 1.5;
            if (rayDistance > sceneDistance && rayDistance - sceneDistance < thickness) {
                vec2 edge = smoothstep(vec2(0.0), vec2(0.08), uv) * smoothstep(vec2(0.0), vec2(0.08), 1.0 - uv);
                float fade = edge.x * edge.y * (1.0 - s * s);
                colour = decode(textureLod(sceneColour, uv, 0.0).rgb);
                colour = mix(skyAt(dir), colour, fade);
                return true;
            }
        }
        previousT = t;
    }
    return false;
}

float ggx(float nh, float alpha)
{
    float a2 = alpha * alpha;
    float d = nh * nh * (a2 - 1.0) + 1.0;
    return a2 / (kWaterPi * d * d);
}

float foamPattern(vec2 p, float t)
{
    vec2 wind = water.detail.zw;
    float n = waterNoise(p * 0.9 + wind * t * 0.35).z * 0.55;
    n += waterNoise(p * 2.7 - wind.yx * t * 0.5 + 31.0).z * 0.30;
    n += waterNoise(p * 7.1 + wind * t * 0.9 + 7.0).z * 0.15;
    return n;
}
#endif

#ifdef WATER_SHADE
float lapHeight(vec2 xy, float t)
{
    // The run-up: slow surges along the shore, staggered by position so the line breathes rather than pulses.
    vec2 wind = water.detail.zw;
    float wave = 0.5 + 0.5 * sin(t * 0.85 - dot(xy, wind) * 0.35 + waterNoise(xy * 0.08).z * 5.0);
    return water.optics.w * (0.2 + 0.8 * wave * wave);
}

void beach(vec2 uv, float sceneD, int body)
{
    float wetTop = max(water.optics.z, water.optics.w);
    if (wetTop <= 0.0 || sceneD >= 1.0) {
        discard;
    }
    vec3 ground = worldAt(uv, sceneD);
    float above = ground.z - water.bodyInfo[body].x;
    // The ground's slope from the neighbouring depth texels (no derivatives: this runs in a branch).
    vec2 texel = water.extent.zw;
    vec2 uvX = uv + vec2(texel.x, 0.0);
    vec2 uvY = uv + vec2(0.0, texel.y);
    vec3 gx = worldAt(uvX, textureLod(sceneDepth, uvX, 0.0).r) - ground;
    vec3 gy = worldAt(uvY, textureLod(sceneDepth, uvY, 0.0).r) - ground;
    vec3 gn = normalize(cross(gx, gy) + vec3(0.0, 0.0, 1e-6));
    if (above < 0.0 || above > wetTop || abs(gn.z) < 0.6 || bodyMask(body, ground.xy) < 0.5) {
        discard;
    }
    float t = water.eye.w;
    vec3 sand = decode(textureLod(sceneColour, uv, 0.0).rgb);
    // Wet sand: darker and a touch more saturated, drying out toward the top of the band.
    float wet = 1.0 - smoothstep(water.optics.z * 0.35, water.optics.z, above);
    vec3 colour = mix(sand, sand * sand * 1.6 * vec3(0.9, 0.95, 1.0) + sand * 0.15, wet * 0.55);
    // The swash: a thin sheet with lace foam at its leading edge.
    float lap = lapHeight(ground.xy, t) + water.bodyWave[body].z * (waterNoise(ground.xy * 0.35 + 3.0).z - 0.5);
    float sheet = 1.0 - smoothstep(lap - 0.03, lap, above);
    if (sheet > 0.0) {
        float lace = foamPattern(ground.xy * 1.6, t);
        float front = smoothstep(lap - 0.04, lap - 0.005, above);
        float foamCover = clamp(smoothstep(0.45, 0.8, lace + front * 0.35) * (0.35 + 0.65 * front), 0.0, 0.85);
        vec3 ambient = water.skyZenith.rgb * 0.6 + water.skyHorizon.rgb * 0.4;
        float sunUp = water.sunDirection.w * max(water.sunDirection.z, 0.0);
        vec3 foamLight = water.sunRadiance.rgb * (0.25 + 0.75 * sunUp) * 0.6 + ambient * 0.9;
        foamLight = mix(foamLight, vec3(dot(foamLight, vec3(0.2126, 0.7152, 0.0722))), 0.55);
        // A clear film: the wet sand under it with a faint tint of the water and a sheen of the sky (never darker
        // than the wet sand around it, which would draw a dark line along the shore).
        vec3 film = mix(colour * mix(vec3(1.0), water.shallow.rgb * 0.5 + 0.5, 0.3),
                        skyAt(reflect(viewRay(uv), vec3(0.0, 0.0, 1.0))), 0.15);
        film = max(film, colour);
        vec3 laceColour = foamLight * 0.85;
        laceColour *= min(1.0, 0.85 / max(max(laceColour.r, max(laceColour.g, laceColour.b)), 1e-3));
        film = mix(film, laceColour, foamCover * water.foam.x);
        colour = mix(colour, film, sheet);
    }
    vec3 encoded = encode(colour);
    if (water.misc.z > water.misc.y) {
        float fog = clamp((length(ground - water.eye.xyz) - water.misc.y) / (water.misc.z - water.misc.y), 0.0, 1.0);
        // The scene copy already carries its fog: only the change is faded by it.
        encoded = mix(encoded, textureLod(sceneColour, uv, 0.0).rgb, fog);
    }
    outColour = vec4(encoded, 1.0);
    vec4 current = water.unjittered * vec4(ground, 1.0);
    vec4 previous = water.previous * vec4(ground, 1.0);
    outMotion = previous.w > 1e-6 ? (previous.xy / previous.w - current.xy / current.w) * 0.5 : vec2(0.0);
    outReactive = sheet * 0.3;
}
#endif

void main()
{
    vec2 uv = gl_FragCoord.xy * water.extent.zw;
    vec3 origin = water.eye.xyz;
    vec3 dir = viewRay(uv);
    WaterHit w = traceWater(origin, dir);
    if (!w.hit) {
        discard;
    }
    float depth = clipDepth(w.position);
    if (depth <= 0.0 || depth >= 1.0) {
        discard;
    }
    // The water at rest along this ray: where the ground rises above it the water ends (a crest never laps over the
    // sand), so every build tests that depth too.
    float rest = water.bodyInfo[w.body].x;
    float restDepth = dir.z < -1e-5 ? clipDepth(origin + dir * ((rest - origin.z) / dir.z)) : depth;
    float testDepth = max(depth, restDepth > 0.0 && restDepth < 1.0 ? restDepth : depth);
    float footprint = max(w.t * water.misc.x, 1e-4);
    float crest = 0.0;
    vec3 n = waterNormal(w.position.xy, water.eye.w, footprint, water.bodyWave[w.body].xy, crest);
    // Seen from above: keep the normal on the eye's side.
    if (dot(n, -dir) < 0.02) {
        n = normalize(n + dir * (dot(n, dir) + 0.02));
    }
#ifndef WATER_SHADE
    gl_FragDepth = testDepth;
#endif
#if defined(WATER_GBUFFER)
    // gbuffer.frag RM_TRACED's layout: normal.w 0.25 = unlit (no AO or GI), no cover; shade.w = 8 + 4 (a surface,
    // environment mapped: a mirror ray); geometry.w = 1 + the Water material's record + texel alpha / 2.
    outNormal = vec4(n, 0.25);
    outAlbedo = vec4(0.0);
    outShade = vec4(n, 12.0);
    outGeometry = vec4(0.0, 0.0, 1.0, 1.0 + water.misc.w + 0.499);
#elif defined(WATER_MIRROR)
    outShade = vec4(n, 12.0);
    outGeometry = vec4(0.0, 0.0, 1.0, 1.0 + water.misc.w + 0.499);
#elif defined(WATER_SHADE)
    float sceneD = textureLod(sceneDepth, uv, 0.0).r;
    if (sceneD < testDepth) {
        // Something in front, or the ground above the water's rest level: the beach, where the swash runs up it
        // and the sand stays wet a little higher.
        beach(uv, sceneD, w.body);
        return;
    }
    vec3 p = w.position;
    float h = water.bodyInfo[w.body].x;
    vec3 v = -dir;
    float nv = max(dot(n, v), 1e-3);

    // What lies below: straight through, then along the refracted ray (screen space), kept only where the
    // refracted sample is still under the water.
    bool floorSeen = sceneD < 1.0;
    vec3 floorStraight = floorSeen ? worldAt(uv, sceneD) : p + dir * 1e4;
    float straightDistance = length(floorStraight - p);
    vec3 refracted = refract(dir, n, 1.0 / 1.333);
    vec2 refractUv = uv;
    float pathLength = straightDistance;
    if (water.deep.w > 0.0 && floorSeen) {
        vec3 q = p + refracted * min(straightDistance, 4.0) * water.deep.w;
        vec4 clip = water.viewProj * vec4(q, 1.0);
        vec2 candidate = clip.w > 1e-4 ? clip.xy / clip.w * 0.5 + 0.5 : uv;
        // Off the screen there is nothing to refract: stay straight through (a clamp would smear the edge texels).
        bool onScreen = all(greaterThanEqual(candidate, vec2(0.0))) && all(lessThanEqual(candidate, vec2(1.0)));
        float candidateDepth = onScreen ? textureLod(sceneDepth, candidate, 0.0).r : 0.0;
        if (onScreen && candidateDepth > depth) {
            refractUv = candidate;
            pathLength = candidateDepth < 1.0 ? length(worldAt(candidate, candidateDepth) - p) : 1e4;
        }
    }
    vec3 behind = decode(textureLod(sceneColour, refractUv, 0.0).rgb);
    vec3 behindStraight = decode(textureLod(sceneColour, uv, 0.0).rgb);
    float verticalDepth = floorSeen ? max(h - floorStraight.z, 0.0) : 1e4;
    // The shoreline: the water ends a little short of where the ground crosses the rest level, by a noise that also
    // laps slowly, so the waterline and its foam never follow the ground mesh's straight edges.
    float jitter = water.bodyWave[w.body].z;
    float shoreShift = 0.0;
    if (jitter > 0.0 && floorSeen) {
        float n1 = waterNoise(p.xy * 0.35 + 3.0).z;
        float n2 = waterNoise(p.xy * 1.4 + 11.0).z;
        float lapping = 0.5 + 0.5 * sin(water.eye.w * 0.8 - dot(p.xy, water.detail.zw) * 0.3 + n1 * 6.0);
        shoreShift = jitter * (0.6 * n1 + 0.25 * n2 + 0.35 * lapping);
    }
    float shoreDepth = verticalDepth - shoreShift; // below 0: the ground the water left, still wet

    // Absorption and turbidity along the path below (the floor fades into the water's own colour within a few
    // metres), and the light the water scatters toward the eye.
    vec3 transmittance = exp(-(water.absorption.rgb + vec3(water.optics.x)) * pathLength);
    float sunUp = water.sunDirection.w * max(water.sunDirection.z, 0.0);
    vec3 ambient = water.skyZenith.rgb * 0.6 + water.skyHorizon.rgb * 0.4;
    vec3 light = water.sunRadiance.rgb * (0.04 + 0.12 * sunUp) + ambient * 1.5;
    float deepness = 1.0 - exp(-pathLength * (0.12 + water.optics.x * 0.5));
    vec3 scatterColour = mix(water.shallow.rgb, water.deep.rgb, deepness);
    vec3 inscatter = scatterColour * light * water.shallow.w;
    vec3 body = behind * transmittance + inscatter * (vec3(1.0) - transmittance);

    // Subsurface: light through the thin crests toward the sun.
    float toward = pow(max(dot(dir, water.sunDirection.xyz), 0.0), 4.0);
    body += water.shallow.rgb * water.sunRadiance.rgb * (toward * (0.25 + crest) * 0.35 * water.absorption.w) * sunUp;

    // Reflection: Fresnel with the Water material's F0.
    vec3 r = reflect(dir, n);
    r.z = max(r.z, 0.02);
    r = normalize(r);
    float f0 = water.foam.w;
    float fresnel = f0 + (1.0 - f0) * pow(1.0 - nv, 5.0);
    fresnel = min(fresnel, 0.95) * water.skyHorizon.w;
    // A sheet a few centimetres deep over sand is broken by the grains under it: it reads as wet ground with a
    // sheen, never as a glass pane mirroring the palms. The reflection grows with the depth over the first 40 cm.
    float sheetDepth = floorSeen ? verticalDepth : 1e4;
    fresnel *= mix(0.2, 1.0, smoothstep(0.02, 0.4, sheetDepth));
    vec3 reflected = vec3(0.0);
    bool found = false;
    if (water.fogColour.w > 0.5) {
        // The traced mirror ray, blurred along the ripples (a calm surface is never a perfect mirror).
        vec2 spread = (abs(n.xy) * water.extent.y * 0.04 + 1.5) * water.optics.y;
        vec3 sum = vec3(0.0);
        float weight = 0.0;
        for (int i = 0; i < kWaterBlurTaps; ++i) {
            vec2 offset = kWaterBlurPattern[i] * spread;
            vec4 t = texelFetch(traced, clamp(ivec2(gl_FragCoord.xy + offset), ivec2(0), ivec2(water.extent.xy) - 1), 0);
            vec3 c = t.a > 0.5 && t.a < 1.5 ? decode(t.rgb) : skyAt(r);
            float k = i == 0 ? 2.0 : 1.0;
            sum += c * k;
            weight += k;
        }
        reflected = sum / weight;
        found = true;
    }
    if (!found && !screenReflection(p + n * 0.05, r, reflected)) {
        reflected = skyAt(r);
    }
    vec3 colour = mix(body, reflected, fresnel);

    // The sun's glint (GGX, Schlick, a light visibility term).
    vec3 l = water.sunDirection.xyz;
    float nl = dot(n, l);
    if (nl > 0.0 && sunUp > 0.0) {
        vec3 hv = normalize(l + v);
        float alpha = max(water.sunRadiance.w, 0.005);
        float fh = f0 + (1.0 - f0) * pow(1.0 - max(dot(hv, v), 0.0), 5.0);
        float spec = ggx(max(dot(n, hv), 0.0), alpha) * fh / (4.0 * nv + 1e-3);
        colour += water.sunRadiance.rgb * min(spec, 80.0) * water.skyHorizon.w;
    }

    // Foam: along the shore (thin water) in bands that run toward it, and on the sharpest crests.
    float time = water.eye.w;
    float shoreWidth = max(water.foam.y, 0.01);
    // Thin water: over a shallow floor, and the contact line along walls and pillars (the view ray meets them
    // just below the surface).
    float thin = max(shoreDepth, 0.0);
    float shore = floorSeen ? 1.0 - smoothstep(0.0, shoreWidth, thin) : 0.0;
    float pattern = foamPattern(p.xy * 1.8, time);
    float bands = 0.5 + 0.5 * sin(thin / shoreWidth * 9.0 - time * 1.7 + pattern * 4.0);
    // Broken foam: the noise cuts it into lace, never a solid band.
    // Thin lines of foam running in toward the shore, frayed by the noise, and a lace line where the water ends.
    float lines = pow(bands, 6.0);
    float lip = 1.0 - smoothstep(0.0, shoreWidth * 0.25, thin);
    float shoreFoam = shore * smoothstep(0.55, 0.9, pattern * 0.65 + lines * 0.5 + lip * 0.35 * pattern);
    // Along walls and pillars (deep water, the view ray meets them just below the surface): a faint broken wash
    // where the ripples slap the wall, not a lit outline.
    float wallThin = straightDistance * 2.0;
    float wall = floorSeen && verticalDepth > shoreWidth ? 1.0 - smoothstep(0.0, shoreWidth * 1.5, wallThin) : 0.0;
    shoreFoam = max(shoreFoam, wall * 0.35 * smoothstep(0.45, 0.8, pattern));
    float crestFoam = smoothstep(0.7, 0.95, crest) * smoothstep(0.5, 0.75, pattern) * water.foam.z;
    float foamCover = clamp((shoreFoam + crestFoam) * water.foam.x, 0.0, 0.8);
    vec3 foamLight = water.sunRadiance.rgb * (0.25 + 0.75 * sunUp) * 0.6 + ambient * 0.9;
    // Foam is white: the light's tint only in part.
    foamLight = mix(foamLight, vec3(dot(foamLight, vec3(0.2126, 0.7152, 0.0722))), 0.55);
    // Foam is a bright diffuse surface, as bright as lit white sand, never a glowing line.
    vec3 foamColour = foamLight * 0.7;
    foamColour *= min(1.0, 0.85 / max(max(foamColour.r, max(foamColour.g, foamColour.b)), 1e-3));
    colour = mix(colour, foamColour, foamCover);

    // A soft edge where the water meets the ground, so the shore has no hard line.
    float edge = smoothstep(0.0, 0.04, min(straightDistance, shoreDepth));
    // Where the water drew back the ground stays wet: darker, drying within a few centimetres of height.
    float wetness = floorSeen ? 0.5 * (1.0 - smoothstep(0.0, max(jitter * 1.5, 0.02), -shoreDepth)) : 0.0;
    vec3 ground = mix(behindStraight, behindStraight * behindStraight * 1.6 + behindStraight * 0.15, wetness);
    colour = mix(ground, colour, edge);

    vec3 encoded = encode(colour);
    // Retail's fog, as the scene's own surfaces have it.
    if (water.misc.z > water.misc.y) {
        float distance = length(p - water.eye.xyz);
        float fog = clamp((distance - water.misc.y) / (water.misc.z - water.misc.y), 0.0, 1.0);
        encoded = mix(encoded, water.fogColour.rgb, fog);
    }
    outColour = vec4(encoded, 1.0);
    // The water point's own motion (a still plane moved only by the camera); the waves move on it, so the
    // upscaler is told to trust its history less here.
    vec4 current = water.unjittered * vec4(p, 1.0);
    vec4 previous = water.previous * vec4(p, 1.0);
    outMotion = previous.w > 1e-6 ? (previous.xy / previous.w - current.xy / current.w) * 0.5 : vec2(0.0);
    outReactive = water.params.w * edge;
#endif
}
