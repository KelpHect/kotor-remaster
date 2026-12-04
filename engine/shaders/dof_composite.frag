#version 450
#extension GL_GOOGLE_include_directive : require

// Depth of field 3/3: at full resolution, over the scene target with alpha blending (SRC_ALPHA,
// ONE_MINUS_SRC_ALPHA, RGB only). Where this pixel's own circle is under a pixel, or no near-field blur covers
// it, the alpha is 0 and the sharp scene stays exactly as it was.
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D blurTexture;
layout(set = 0, binding = 1) uniform sampler2D depthTexture;

#include "dof_common.glsl"

void main()
{
    float coc = abs(cocRadius(linearDepth(textureLod(depthTexture, vUv, 0.0).r)));
    vec4 blurred = textureLod(blurTexture, vUv, 0.0);
    float amount = max(smoothstep(0.5, 1.5, coc), blurred.a);
    outColour = vec4(encodeScene(blurred.rgb), amount);
}
