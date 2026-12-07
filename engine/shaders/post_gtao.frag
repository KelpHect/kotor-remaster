#version 450

// Remaster S16-04: ground-truth ambient occlusion (Jimenez et al. 2016, as XeGTAO lays it out) from the
// scene depth alone. Deterministic: the per-pixel slice rotation is interleaved gradient noise of the
// pixel position, with no frame index. Output: visibility in [0, 1] (1 = unoccluded, also for the sky).
layout(location = 0) in vec2 vUv;
layout(location = 0) out float outVisibility;

layout(set = 0, binding = 0) uniform sampler2D depthTexture; // depth aspect, [0, 1], 1 = far

layout(push_constant) uniform Push {
    vec2 tanHalfFov;   // x, y
    vec2 texel;        // 1 / size
    float nearClip;
    float farClip;
    float radius;      // metres
    float fadeStart;   // metres; occlusion fades to none at fadeEnd
    float fadeEnd;
    float pad0;
    float pad1;
    float pad2;
} pc;

const float PI = 3.14159265;
const int SLICES = 3;
const int STEPS = 6;

float linearDepth(float d)
{
    return pc.nearClip * pc.farClip / (pc.farClip - d * (pc.farClip - pc.nearClip));
}

// View space: x right, y up, z forward (positive), from a top-left uv.
vec3 viewPosition(vec2 uv)
{
    float z = linearDepth(textureLod(depthTexture, uv, 0.0).r);
    vec2 ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    return vec3(ndc * pc.tanHalfFov * z, z);
}

float fastAcos(float x)
{
    x = clamp(x, -1.0, 1.0); // dot products of unit vectors can round past 1: sqrt of a negative is NaN
    float r = -0.156583 * abs(x) + PI * 0.5;
    r *= sqrt(1.0 - abs(x));
    return x >= 0.0 ? r : PI - r;
}

void main()
{
    float d = textureLod(depthTexture, vUv, 0.0).r;
    if (d >= 1.0) {
        outVisibility = 1.0;
        return;
    }
    vec3 P = viewPosition(vUv);
    if (P.z > pc.fadeEnd) {
        outVisibility = 1.0;
        return;
    }
    // Normal from the neighbour with the smaller depth step on each axis (no smearing across edges).
    vec3 L = viewPosition(vUv - vec2(pc.texel.x, 0.0));
    vec3 R = viewPosition(vUv + vec2(pc.texel.x, 0.0));
    vec3 T = viewPosition(vUv - vec2(0.0, pc.texel.y));
    vec3 B = viewPosition(vUv + vec2(0.0, pc.texel.y));
    vec3 dx = abs(R.z - P.z) < abs(P.z - L.z) ? R - P : P - L;
    vec3 dy = abs(B.z - P.z) < abs(P.z - T.z) ? B - P : P - T;
    vec3 N = normalize(cross(dx, dy));
    vec3 V = normalize(-P);
    if (dot(N, V) < 0.0) {
        N = -N;
    }

    // Screen radius in pixels of the world radius at this depth.
    float screenRadius = pc.radius / (P.z * pc.tanHalfFov.y) * (0.5 / pc.texel.y);
    if (screenRadius < 1.0) {
        outVisibility = 1.0;
        return;
    }
    screenRadius = min(screenRadius, 256.0);
    float falloffRange = 0.615 * pc.radius;
    float falloffFrom = pc.radius * (1.0 - 0.615);
    float falloffMul = -1.0 / falloffRange;
    float falloffAdd = falloffFrom / falloffRange + 1.0;

    float minHeight = 0.06 + 0.004 * P.z;
    float noise = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    float noiseStep = fract(noise * 7.0 + 0.5);
    float visibility = 0.0;
    for (int slice = 0; slice < SLICES; ++slice) {
        float phi = (float(slice) + noise) * PI / float(SLICES);
        vec2 omega = vec2(cos(phi), -sin(phi)); // screen (y down)
        vec3 direction = vec3(cos(phi), sin(phi), 0.0);
        vec3 orthoDirection = direction - dot(direction, V) * V;
        vec3 axis = normalize(cross(orthoDirection, V));
        vec3 projectedNormal = N - axis * dot(N, axis);
        float signNormal = sign(dot(orthoDirection, projectedNormal));
        float projectedLength = length(projectedNormal);
        float cosNormal = clamp(dot(projectedNormal, V) / max(projectedLength, 1e-4), 0.0, 1.0);
        float n = signNormal * fastAcos(cosNormal);
        float lowCos0 = cos(n + PI * 0.5);
        float lowCos1 = cos(n - PI * 0.5);
        float horizonCos0 = lowCos0;
        float horizonCos1 = lowCos1;
        for (int step = 0; step < STEPS; ++step) {
            float s = (float(step) + noiseStep) / float(STEPS);
            s *= s;
            vec2 offset = s * screenRadius * omega * pc.texel;
            offset = sign(offset) * max(abs(offset), pc.texel); // at least one pixel away
            // Lane worlds: a sample counts only above a small height over the tangent plane, so a step of a few
            // centimetres (two terrain meshes meeting one above the other, or a crack showing the ground under them:
            // unk_m41aa's beach) does not draw a dark line.
            vec3 delta0 = viewPosition(vUv + offset) - P - N * minHeight;
            vec3 delta1 = viewPosition(vUv - offset) - P - N * minHeight;
            float dist0 = length(delta0);
            float dist1 = length(delta1);
            float shc0 = dot(delta0 / max(dist0, 1e-4), V);
            float shc1 = dot(delta1 / max(dist1, 1e-4), V);
            shc0 = mix(lowCos0, shc0, clamp(dist0 * falloffMul + falloffAdd, 0.0, 1.0));
            shc1 = mix(lowCos1, shc1, clamp(dist1 * falloffMul + falloffAdd, 0.0, 1.0));
            horizonCos0 = max(horizonCos0, shc0);
            horizonCos1 = max(horizonCos1, shc1);
        }
        projectedLength = mix(projectedLength, 1.0, 0.05);
        float h0 = -fastAcos(horizonCos1);
        float h1 = fastAcos(horizonCos0);
        h0 = n + clamp(h0 - n, -PI * 0.5, PI * 0.5);
        h1 = n + clamp(h1 - n, -PI * 0.5, PI * 0.5);
        float arc0 = (cosNormal + 2.0 * h0 * sin(n) - cos(2.0 * h0 - n)) * 0.25;
        float arc1 = (cosNormal + 2.0 * h1 * sin(n) - cos(2.0 * h1 - n)) * 0.25;
        visibility += projectedLength * (arc0 + arc1);
    }
    visibility = clamp(visibility / float(SLICES), 0.0, 1.0);
    float fade = clamp((P.z - pc.fadeStart) / max(pc.fadeEnd - pc.fadeStart, 1e-3), 0.0, 1.0);
    outVisibility = mix(visibility, 1.0, fade);
}
