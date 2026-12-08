#version 450
#extension GL_GOOGLE_include_directive : require

// Remaster heat haze (lane vfx, render/VulkanHeatHaze.h, docs/remaster/vfx.md): a screen-space refraction of the
// HDR scene before the upscaler. Hot air near the ground bends the light: the shift grows with the length of the
// view ray's path through the hot layer (strongest low toward the horizon, nothing near the eye, fading upward),
// and the air above local heat sources (fires, engines) boils harder. Animated two-octave gradient noise rising
// with time. The sky itself is never moved; a sample that would pull a nearer surface over a farther one is
// refused (no foreground smear). Writes the scene and FSR's reactive mask (MAX), so the upscaler keeps the shimmer.
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;
layout(location = 1) out float outReactive;

layout(set = 0, binding = 0) uniform sampler2D sceneCopy;
layout(set = 0, binding = 1) uniform sampler2D sceneDepth;

#include "heat_haze_common.glsl"

// Gradient noise (Quilez), two channels from two hashes.
vec2 hash2(vec2 p)
{
    p = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
    return fract(sin(p) * 43758.5453) * 2.0 - 1.0;
}
float gradientNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = dot(hash2(i), f);
    float b = dot(hash2(i + vec2(1.0, 0.0)), f - vec2(1.0, 0.0));
    float c = dot(hash2(i + vec2(0.0, 1.0)), f - vec2(0.0, 1.0));
    float d = dot(hash2(i + vec2(1.0, 1.0)), f - vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// The shimmer direction at a screen point: horizontal wobble and vertical bands that rise with time.
vec2 shimmer(vec2 uv, float frequency, float time)
{
    float aspect = haze.extent.x / max(haze.extent.y, 1.0);
    vec2 p = vec2(uv.x * aspect, uv.y) * frequency;
    // Bands stretched sideways (hot air cells are wider than tall), rising up the screen.
    vec2 q = vec2(p.x * 0.45, p.y + time * 1.7);
    float n1 = gradientNoise(q) + 0.5 * gradientNoise(q * 2.13 + vec2(17.3, time * 1.3));
    float n2 = gradientNoise(q + vec2(41.7, 9.2)) + 0.5 * gradientNoise(q * 2.07 + vec2(3.1, 27.5 + time * 0.9));
    return vec2(n1 * 0.55, n2);
}

// Lane worlds (heat_haze.mirage): the view direction through a screen point (a point on its ray: depth 0.5).
vec3 hazeDirAt(vec2 uv)
{
    return normalize(hazeWorldAt(uv, 0.5) - haze.eye.xyz);
}

// The screen point that sees the mirror image of `dir` above the horizon: the elevation flipped and stretched
// (kMirageStretch: the hot layer's bent rays fan out, so the band shows the sky a little higher up, bluer than the
// white haze at the horizon line). One Newton step on the elevation down the screen column, exact enough for the
// degree or two the band spans.
const float kMirageStretch = 2.5;
vec2 mirageMirror(vec2 uv, vec3 dir)
{
    float step = 0.01;
    float dz = hazeDirAt(uv + vec2(0.0, step)).z - dir.z;
    if (abs(dz) < 1e-6) {
        return uv;
    }
    return vec2(uv.x, uv.y - (1.0 + kMirageStretch) * dir.z * step / dz);
}

// 1 on far ground just below the horizon (within the mirage band), 0 elsewhere.
float mirageBand(vec3 dir, float surface)
{
    float below = -dir.z / max(length(dir.xy), 1e-4); // tan of the angle below the horizon
    float band = 1.0 - smoothstep(0.35 * haze.mirage.y, haze.mirage.y, abs(below));
    return band * smoothstep(haze.mirage.z, haze.mirage.z * 2.0, surface);
}

// How much of the mirage shows at a ground point: far off (past the start), seen just below the horizon (a grazing
// ray over the hot ground), broken into wobbling watery patches that drift with the hot air.
float mirageWeight(vec2 uv, vec3 dir, float surface, float time)
{
    if (haze.mirage.x <= 0.0 || dir.z >= 0.0) {
        return 0.0;
    }
    float aspect = haze.extent.x / max(haze.extent.y, 1.0);
    // Watery pools, wide and flat, drifting sideways and flickering.
    vec2 p = vec2(uv.x * aspect * 7.0 + time * 0.35, uv.y * 30.0 - time * 0.6);
    float n = gradientNoise(p) + 0.5 * gradientNoise(p * 2.3 + vec2(5.1, time * 0.9));
    float pools = smoothstep(-0.25, 0.25, n);
    return clamp(haze.mirage.x * mirageBand(dir, surface) * pools, 0.0, 1.0);
}

// The optical path through the hot layer from the near distance to `reach` along `dir`, metres.
float layerPath(vec3 eye, vec3 dir, float reach)
{
    float near = haze.params.y;
    float span = reach - near;
    if (span <= 0.0) {
        return 0.0;
    }
    float h = max(haze.shape.y, 0.1);
    float a = max(eye.z + dir.z * near - haze.params.x, 0.0);
    float dz = dir.z;
    if (abs(dz) < 1e-4) {
        return exp(-a / h) * span;
    }
    float b = max(a + dz * span, 0.0);
    return max(h / dz * (exp(-a / h) - exp(-b / h)), 0.0);
}

// How strongly the air above source i bends the ray: near its hot column, in front of the surface.
float sourceWeight(int i, vec3 eye, vec3 dir, float surface)
{
    vec3 base = haze.source[i].xyz;
    float radius = max(haze.source[i].w, 0.05);
    float height = max(haze.sourceShape[i].x, 0.1);
    // Closest approach of the view ray (eye + t dir) and the column (base + s up), s in [0, height].
    vec3 w = eye - base;
    float b = dir.z;
    float d = dot(dir, w);
    float e = w.z;
    float denom = 1.0 - b * b;
    float t = 0.0;
    float s = 0.0;
    if (denom > 1e-5) {
        t = (b * e - d) / denom;
        s = (e - b * d) / denom;
    }
    s = clamp(s, 0.0, height);
    t = max(dot(base + vec3(0.0, 0.0, s) - eye, dir), 0.0);
    if (t > surface + radius * 0.5 || t < 0.3) {
        return 0.0;
    }
    float miss = length(eye + dir * t - (base + vec3(0.0, 0.0, s)));
    float across = 1.0 - smoothstep(0.0, radius, miss);
    // Strongest just above the flames, fading toward the top of the column.
    float along = smoothstep(0.0, 0.15 * height, s) * (1.0 - smoothstep(0.35 * height, height, s));
    return across * along * haze.sourceShape[i].y;
}

void main()
{
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    float depth = texelFetch(sceneDepth, pixel, 0).r;
    vec4 centre = textureLod(sceneCopy, vUv, 0.0);
    outColour = centre;
    outReactive = 0.0;
    if (depth >= 1.0) {
        return; // the sky stays still
    }
    vec3 eye = haze.eye.xyz;
    vec3 world = hazeWorldAt(vUv, depth);
    vec3 ray = world - eye;
    float surface = length(ray);
    vec3 dir = ray / max(surface, 1e-5);
    float time = haze.eye.w * haze.shape.z;

    // The ground layer: saturating in the low path length, faded in past the near distance.
    float amount = 0.0;
    if (haze.shape.x > 0.0) {
        float path = layerPath(eye, dir, min(surface, 4000.0));
        amount = (1.0 - exp(-path / max(haze.shape.w, 1.0))) * smoothstep(haze.params.y, haze.params.y * 2.5 + 1.0, surface);
        // What stands up out of the hot layer (hulls, rocks, people) keeps its detail: the shimmer hugs the ground
        // line it was seen across, and fades with the seen point's height above the hot ground.
        float lift = exp(-max(world.z - haze.params.x, 0.0) / (2.0 * max(haze.shape.y, 0.1)));
        // Lane worlds (heat_haze.far): past `far` metres (a painted backdrop's far ground at its own height) the
        // horizon shimmers whatever its height.
        if (haze.mirage.w > 0.0) {
            lift = mix(lift, 1.0, smoothstep(haze.mirage.w, haze.mirage.w * 2.0, surface));
        }
        amount *= lift;
    }
    // Lane worlds: the horizon boils hardest (the longest grazing path through the hot layer, the films' wobbling
    // skyline): up to three times the shift on far ground in the mirage band.
    if (haze.mirage.x > 0.0) {
        amount *= 1.0 + 2.0 * mirageBand(dir, surface);
    }
    // Finer, faster noise far away (the same air cells, smaller on screen).
    float far = clamp(surface / max(haze.shape.w * 2.0, 1.0), 0.0, 1.0);
    vec2 offset = shimmer(vUv, mix(70.0, 160.0, far), time) * amount * haze.shape.x;
    float sources = 0.0;
    int count = clamp(int(haze.params.w), 0, kHazeMaxSources);
    for (int i = 0; i < kHazeMaxSources && i < count; ++i) {
        sources += sourceWeight(i, eye, dir, surface);
    }
    if (sources > 0.0) {
        sources = min(sources, 2.0);
        offset += shimmer(vUv + vec2(0.37, 0.11), 55.0, time * 2.2) * sources * max(haze.shape.x, 1.0) * 1.6;
    }
    // Pixels at 1080p, scaled with the render height.
    vec2 shift = offset * (haze.extent.y / 1080.0) / haze.extent.xy;
    float pixels = length(offset);
    float mirage = mirageWeight(vUv, dir, surface, time);
    if (pixels < 1e-3 && mirage <= 0.0) {
        return;
    }
    vec2 uv = clamp(vUv + shift, vec2(0.0), vec2(1.0));
    // Refuse a nearer surface (foreground over background): shrink the shift until it lands behind.
    for (int k = 0; k < 2; ++k) {
        float d = textureLod(sceneDepth, uv, 0.0).r;
        if (d >= 1.0 || length(hazeWorldAt(uv, d) - eye) > surface * 0.92 - 0.3) {
            break;
        }
        shift *= 0.35;
        uv = clamp(vUv + shift, vec2(0.0), vec2(1.0));
    }
    outColour = textureLod(sceneCopy, uv, 0.0);
    outReactive = clamp(pixels * 0.18, 0.0, 0.45);
    if (mirage > 0.0) {
        // The sky (or what stands above the horizon there) seen mirrored in the hot air over the ground, wobbling.
        vec2 mirrored = mirageMirror(vUv, dir) + shimmer(vUv + vec2(0.61, 0.23), 120.0, time * 1.4) * vec2(1.5, 0.8) * haze.extent.zw * (haze.extent.y / 1080.0);
        mirrored = clamp(mirrored, vec2(0.0), vec2(1.0));
        float md = textureLod(sceneDepth, mirrored, 0.0).r;
        // Only what lies far off: a nearer surface (the crawler, a figure) is not mirrored onto the ground behind it.
        if (md >= 1.0 || length(hazeWorldAt(mirrored, md) - eye) > surface * 0.8) {
            vec3 sky = textureLod(sceneCopy, mirrored, 0.0).rgb;
            outColour.rgb = mix(outColour.rgb, sky, mirage);
            outReactive = max(outReactive, clamp(mirage * 0.8, 0.0, 0.5));
        }
    }
}
