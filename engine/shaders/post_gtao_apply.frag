#version 450

// Remaster S16-04: depth-aware 5x5 blur of the GTAO visibility, written as a multiplier. The pipeline
// blends DST_COLOR x src: the scene colour is multiplied by the softened visibility in linear light. While
// the scene target is gamma-encoded (docs/remaster/frame.md "HDR scene colour"), (v c)^(1/g) = v^(1/g) c^(1/g),
// so the multiplier is v^(1/g).
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D visibilityTexture;
layout(set = 0, binding = 1) uniform sampler2D depthTexture;
// The remaster frame's reactive mask (docs/remaster/frame.md): 0 on solid surfaces, up to 0.9 where a see-through
// or glowing surface (glass, smoke, sparks, a glow) was drawn over them. Read only when pc.reactiveOn.
layout(set = 0, binding = 2) uniform sampler2D reactiveTexture;

layout(push_constant) uniform Push {
    vec2 texel;
    float nearClip;
    float farClip;
    float strength; // 0 = no effect, 1 = as computed, up to 2 = squared
    float sceneGamma; // 0: linear scene; g: the scene is stored as linear^(1/g)
    float reactiveOn; // 1: binding 2 is the reactive mask
    float pad2;
} pc;

float linearDepth(float d)
{
    return pc.nearClip * pc.farClip / (pc.farClip - d * (pc.farClip - pc.nearClip));
}

void main()
{
    float centre = linearDepth(textureLod(depthTexture, vUv, 0.0).r);
    float sum = 0.0;
    float weights = 0.0;
    for (int y = -2; y <= 2; ++y) {
        for (int x = -2; x <= 2; ++x) {
            vec2 uv = vUv + vec2(x, y) * pc.texel;
            float z = linearDepth(textureLod(depthTexture, uv, 0.0).r);
            float w = exp(-abs(z - centre) / max(centre * 0.02, 1e-3)) * (1.0 - 0.1 * float(abs(x) + abs(y)));
            sum += textureLod(visibilityTexture, uv, 0.0).r * w;
            weights += w;
        }
    }
    float visibility = sum / max(weights, 1e-4);
    if (pc.reactiveOn > 0.5) {
        // AO belongs to the solid surface; what was blended or added over it shows by its own cover, unoccluded
        // (the depth AO reads is the solid one, or a blended surface's own: retail's blended walls write depth).
        float overlay = clamp(textureLod(reactiveTexture, vUv, 0.0).r / 0.9, 0.0, 1.0);
        visibility = mix(visibility, 1.0, overlay);
    }
    float exponent = max(pc.strength, 0.0) / (pc.sceneGamma > 0.0 ? pc.sceneGamma : 1.0);
    float shaded = pow(visibility, exponent);
    outColour = vec4(shaded, shaded, shaded, 1.0);
}
