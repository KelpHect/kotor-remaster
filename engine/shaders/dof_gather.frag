#version 450
#extension GL_GOOGLE_include_directive : require

// Depth of field 2/3: a half-resolution scatter-as-gather bokeh over a golden-angle disc. A sample adds its
// colour where its own circle reaches this texel. A sample behind this texel may not be larger than twice
// this texel's circle, so a sharp subject never smears over the blurred background and the background never
// leaks onto it (no halo); a near-field sample in front is not limited, so foreground blur spreads over what
// is behind it. Alpha: how much near-field blur covers this texel (the composite's floor).
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D halfTexture;

#include "dof_common.glsl"

const int kSamples = 48;
const float kGoldenAngle = 2.39996323;

void main()
{
    vec4 centre = textureLod(halfTexture, vUv, 0.0);
    float centreSize = abs(centre.a);
    vec3 sum = centre.rgb;
    float total = 1.0;
    float nearCover = 0.0;
    for (int i = 0; i < kSamples; ++i) {
        float radius = pc.maxCoc * sqrt((float(i) + 0.5) / float(kSamples));
        float angle = float(i) * kGoldenAngle;
        vec4 tap = textureLod(halfTexture, vUv + vec2(cos(angle), sin(angle)) * radius * pc.texel, 0.0);
        float size = abs(tap.a);
        if (tap.a > centre.a) {
            size = min(size, centreSize * 2.0);
        }
        float reach = smoothstep(radius - 0.5, radius + 0.5, size);
        sum += mix(sum / total, tap.rgb, reach);
        total += 1.0;
        if (tap.a < -0.5 && tap.a < centre.a) {
            nearCover = max(nearCover, reach * smoothstep(0.5, 1.5, -tap.a));
        }
    }
    outColour = vec4(sum / total, nearCover);
}
