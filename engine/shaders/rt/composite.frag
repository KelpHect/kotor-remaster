#version 460
// Remaster composite, inside the scene pass after the solid surfaces: dual-source blend
// colour = gi + destination x ao (VulkanRemaster composite pipeline: ONE, SRC1_COLOR).
// AO darkens everything lit; GI adds albedo x bounce light to the lit surfaces without a lightmap.

layout(set = 0, binding = 0) uniform sampler2D aoSignal;
layout(set = 0, binding = 1) uniform sampler2D giSignal;
layout(set = 0, binding = 2) uniform sampler2D gNormal;
layout(set = 0, binding = 3) uniform sampler2D gAlbedo;

layout(push_constant) uniform CompositePush {
    float aoOn;
    float giOn;
    float giStrength;
    float aoStrength;
} cp;

layout(location = 0, index = 0) out vec4 outAdd;
layout(location = 0, index = 1) out vec4 outScale;

void main()
{
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    vec4 n = texelFetch(gNormal, pixel, 0);
    vec3 add = vec3(0.0);
    float scale = 1.0;
    if (n.w > 0.3) {
        if (cp.aoOn > 0.5) {
            float ao = clamp(texelFetch(aoSignal, pixel, 0).r, 0.0, 1.0);
            scale = mix(1.0, ao, cp.aoStrength);
        }
        if (cp.giOn > 0.5 && n.w < 0.75) {
            vec3 albedo = texelFetch(gAlbedo, pixel, 0).rgb;
            add = albedo * max(texelFetch(giSignal, pixel, 0).rgb, vec3(0.0)) * cp.giStrength * scale;
        }
    }
    outAdd = vec4(add, 0.0);
    outScale = vec4(vec3(scale), 1.0);
}
