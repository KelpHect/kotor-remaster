#version 460
// Remaster atmosphere, pass 3 of 3 (render/VulkanAtmosphere.h): on the full-resolution HDR scene target, before
// the tone map and the upscaler. In linear light: exposure, the haze (a depth-aware upsample of the half
// resolution result: scene x transmittance + scattered light), the screen-space relight of the scene light
// file's surface lights, then the grade (white balance, contrast, saturation, lift / gamma / gain). Reads a copy
// of the scene, writes the scene target; alpha is untouched.
#include "atmos_common.glsl"

layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D sceneDepth;
layout(set = 0, binding = 1) uniform sampler2DShadow sunShadow;
layout(set = 0, binding = 4, rgba16f) uniform readonly image2D haze;
layout(set = 0, binding = 5, r32f) uniform readonly image2D halfDistance;
layout(set = 0, binding = 6) uniform sampler2D sceneCopy;

const vec3 kLuma = vec3(0.2126, 0.7152, 0.0722);

vec4 upsampledHaze(vec2 uv, float distanceHere)
{
    vec2 at = uv * atmos.extent.zw - 0.5;
    ivec2 origin = ivec2(floor(at));
    vec2 f = at - vec2(origin);
    ivec2 halfSize = ivec2(atmos.extent.zw);
    vec4 sum = vec4(0.0);
    float total = 0.0;
    vec4 closest = vec4(0.0, 0.0, 0.0, 1.0);
    float closestGap = 1e30;
    for (int i = 0; i < 4; ++i) {
        ivec2 o = ivec2(i & 1, i >> 1);
        ivec2 q = clamp(origin + o, ivec2(0), halfSize - 1);
        float d = imageLoad(halfDistance, q).r;
        vec4 v = imageLoad(haze, q);
        float gap = abs(d - distanceHere);
        float bilinear = (o.x == 1 ? f.x : 1.0 - f.x) * (o.y == 1 ? f.y : 1.0 - f.y);
        // Depth-aware: a tap on another surface (a character's edge against the far wall) counts for nothing.
        float w = bilinear * exp(-gap / (0.03 * distanceHere + 0.05));
        sum += v * w;
        total += w;
        if (gap < closestGap) {
            closestGap = gap;
            closest = v;
        }
    }
    return total > 1e-4 ? sum / total : closest;
}

vec3 surfaceNormal(vec2 uv, vec3 world)
{
    vec2 texel = 1.0 / atmos.extent.xy;
    float dx0 = texture(sceneDepth, uv - vec2(texel.x, 0.0)).r;
    float dx1 = texture(sceneDepth, uv + vec2(texel.x, 0.0)).r;
    float dy0 = texture(sceneDepth, uv - vec2(0.0, texel.y)).r;
    float dy1 = texture(sceneDepth, uv + vec2(0.0, texel.y)).r;
    vec3 px0 = atmosWorldAt(uv - vec2(texel.x, 0.0), dx0);
    vec3 px1 = atmosWorldAt(uv + vec2(texel.x, 0.0), dx1);
    vec3 py0 = atmosWorldAt(uv - vec2(0.0, texel.y), dy0);
    vec3 py1 = atmosWorldAt(uv + vec2(0.0, texel.y), dy1);
    // The smaller step on each axis, so an edge does not tilt the normal.
    vec3 ddx = abs(dx1 - texture(sceneDepth, uv).r) < abs(texture(sceneDepth, uv).r - dx0) ? px1 - world : world - px0;
    vec3 ddy = abs(dy1 - texture(sceneDepth, uv).r) < abs(texture(sceneDepth, uv).r - dy0) ? py1 - world : world - py0;
    vec3 n = normalize(cross(ddx, ddy));
    return dot(n, atmos.eye.xyz - world) < 0.0 ? -n : n;
}

void main()
{
    vec3 stored = max(textureLod(sceneCopy, vUv, 0.0).rgb, vec3(0.0));
    vec3 linear = pow(stored, vec3(kSceneGamma)) * atmos.grade0.w;
    float depth = textureLod(sceneDepth, vUv, 0.0).r;
    bool sky = depth >= 1.0;
    vec3 world = atmosWorldAt(vUv, sky ? 0.999999 : depth);
    float distanceHere = sky ? kAtmosSkyDistance : length(world - atmos.eye.xyz);
    int debugView = int(atmos.shadow.w);

    int lightCount = clamp(int(atmos.params.w), 0, kAtmosMaxLights);
    if (!sky && lightCount > 0) {
        // Screen-space relight for lights flagged so: lightmapped rooms take no dynamic light in Classic. The
        // surface's own colour stands in for its albedo (its chroma at a fixed reflectance).
        vec3 n = surfaceNormal(vUv, world);
        float peak = max(max(linear.r, linear.g), max(linear.b, 1e-3));
        vec3 albedo = clamp(linear / peak, 0.0, 1.0) * 0.6;
        for (int i = 0; i < kAtmosMaxLights && i < lightCount; ++i) {
            if ((int(atmos.lightColour[i].w) & 2) == 0) {
                continue;
            }
            vec3 toLight = atmos.lightPosition[i].xyz - world;
            float r = atmos.lightPosition[i].w;
            if (dot(toLight, toLight) >= r * r) {
                continue;
            }
            float lambert = max(dot(n, normalize(toLight)), 0.0);
            linear += albedo * atmosLightAt(i, toLight) * lambert;
        }
    }

    if (atmos.shadow.z > 0.5) {
        vec4 h = upsampledHaze(vUv, distanceHere);
        if (debugView == 1) {
            linear = h.rgb;
        } else if (debugView == 2) {
            linear = vec3(h.a);
        } else {
            linear = linear * h.a + h.rgb;
        }
    }
    if (debugView == 3) {
        // The sun shadow map at the surface: white lit, black shadowed, red outside its coverage.
        vec4 clip = atmos.sunViewProj * vec4(world, 1.0);
        vec2 suv = clip.xy * 0.5 + 0.5;
        bool inside = all(greaterThanEqual(suv, vec2(0.0))) && all(lessThanEqual(suv, vec2(1.0))) && clip.z > 0.0
            && clip.z < 1.0;
        linear = inside ? vec3(texture(sunShadow, vec3(suv, clip.z - atmos.shadow.y))) : vec3(1.0, 0.0, 0.0);
    }

    if (atmos.grade3.w > 0.5) {
        linear *= atmos.grade3.rgb;
        float luma = dot(linear, kLuma);
        // Contrast around mid grey, in log space.
        if (atmos.grade2.w != 1.0 && luma > 0.0) {
            float graded = 0.18 * pow(luma / 0.18, atmos.grade2.w);
            linear *= graded / luma;
            luma = graded;
        }
        linear = max(mix(vec3(luma), linear, atmos.grade1.w), vec3(0.0));
        // Lift / gamma / gain (ASC CDL style): lift raises the blacks, gain scales, gamma bends the middle.
        vec3 x = linear * atmos.grade2.rgb + atmos.grade0.rgb * (1.0 - min(linear, vec3(1.0)));
        linear = pow(max(x, vec3(0.0)), atmos.grade1.rgb);
    }
    vec3 encoded = pow(max(linear, vec3(0.0)), vec3(1.0 / kSceneGamma));
    outColour = vec4(encoded, 1.0);
}
