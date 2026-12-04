#version 450
#extension GL_GOOGLE_include_directive : require

// Depth of field 1/3: the scene to half resolution in linear light, with each texel's signed circle of
// confusion (half-resolution pixels) in alpha. The CoC is the nearest of the four depths, so a foreground
// edge keeps its own (small or near-field) size and never takes the background's.
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
layout(set = 0, binding = 1) uniform sampler2D depthTexture;

#include "dof_common.glsl"

const vec2 kTaps[4] = vec2[](vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(-0.5, 0.5), vec2(0.5, 0.5));

void main()
{
    vec3 sum = vec3(0.0);
    float nearest = 1e30;
    for (int i = 0; i < 4; ++i) {
        vec2 uv = vUv + kTaps[i] * pc.texel;
        sum += decodeScene(textureLod(sceneTexture, uv, 0.0).rgb);
        nearest = min(nearest, linearDepth(textureLod(depthTexture, uv, 0.0).r));
    }
    float coc = clamp(cocRadius(nearest) * 0.5, -pc.maxCoc, pc.maxCoc);
    outColour = vec4(sum * 0.25, coc);
}
