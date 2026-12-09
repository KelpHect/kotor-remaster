#version 450

// Remaster S16-04: physically based bloom, upsample step: a 3x3 tent of the smaller level. The pipeline
// blends with the constant alpha (dst = mix(dst, tent, scatter)), so every level stays a weighted mean
// of blurred copies of the scene and no energy is added. The composite uses the same shader with the
// bloom intensity as the constant: scene = mix(scene, bloom, intensity).
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D source;

layout(push_constant) uniform Push {
    vec2 sourceTexel;
    float radius; // in source texels
    float pad0;
} pc;

void main()
{
    vec2 r = pc.sourceTexel * pc.radius;
    vec3 sum = textureLod(source, vUv, 0.0).rgb * 4.0;
    sum += (textureLod(source, vUv + vec2(-r.x, 0.0), 0.0).rgb + textureLod(source, vUv + vec2(r.x, 0.0), 0.0).rgb
            + textureLod(source, vUv + vec2(0.0, -r.y), 0.0).rgb + textureLod(source, vUv + vec2(0.0, r.y), 0.0).rgb)
        * 2.0;
    sum += textureLod(source, vUv + vec2(-r.x, -r.y), 0.0).rgb + textureLod(source, vUv + vec2(r.x, -r.y), 0.0).rgb
        + textureLod(source, vUv + vec2(-r.x, r.y), 0.0).rgb + textureLod(source, vUv + vec2(r.x, r.y), 0.0).rgb;
    outColour = vec4(sum / 16.0, 1.0);
}
