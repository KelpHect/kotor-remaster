#version 460
// Remaster composite, inside the scene pass after every surface that writes depth (the solid and the
// blended ones; the G-buffer holds the same surfaces) and before the additive glows, in two full-screen draws:
//   mode 0 (blend ZERO, SRC_COLOR): colour x AO;
//   mode 1 (blend ONE, ONE):        + albedo x GI bounce light x strength (x AO): remaster.rt_gi_strength on lit
//                                   surfaces without a lightmap, the scene file's gi_strength on lightmapped ones
//                                   (rt_gi.comp traces those only when it is above 0); + albedo x the emissive light
//                                   (ReSTIR DI), on every surface. In a relit frame giOn is 0: scene_relight.frag
//                                   adds the GI itself, in linear light.
// Only the HDR colour target is written (VulkanRemaster::createCompositePipelines).

layout(set = 0, binding = 0) uniform sampler2D aoSignal;
layout(set = 0, binding = 1) uniform sampler2D giSignal;
layout(set = 0, binding = 2) uniform sampler2D gNormal;
layout(set = 0, binding = 3) uniform sampler2D gAlbedo;
layout(set = 0, binding = 4) uniform sampler2D emissiveSignal;

layout(push_constant) uniform CompositePush {
    float aoOn;
    float giOn;
    float giStrength;
    float mode;
    float emissiveOn;
    float giLightmapStrength; // the scene file's gi_strength (0: lightmapped surfaces take no GI)
    float aoFloor;            // lane worlds: the darkest AO (relit frames, where it also scales the live sun)
    float pad2;
} cp;

layout(location = 0) out vec4 outColour;

void main()
{
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    vec4 n = texelFetch(gNormal, pixel, 0);
    float scale = 1.0;
    vec3 add = vec3(0.0);
    if (n.w > 0.3) {
        // The surface's cover (gbuffer.frag outAlbedo.a): a blended surface shows only that much of itself,
        // the rest is what lies behind it, which this light does not belong to.
        vec4 surface = texelFetch(gAlbedo, pixel, 0);
        float cover = clamp(surface.a, 0.0, 1.0);
        if (cp.aoOn > 0.5) {
            float ao = clamp(texelFetch(aoSignal, pixel, 0).r, 0.0, 1.0);
            scale = mix(1.0, mix(cp.aoFloor, 1.0, ao), cover);
        }
        vec3 albedo = surface.rgb * cover;
        float giStrength = n.w < 0.75 ? cp.giStrength : cp.giLightmapStrength;
        if (cp.giOn > 0.5 && giStrength > 0.0) {
            add = albedo * max(texelFetch(giSignal, pixel, 0).rgb, vec3(0.0)) * giStrength * scale;
        }
        if (cp.emissiveOn > 0.5) {
            add += albedo * max(texelFetch(emissiveSignal, pixel, 0).rgb, vec3(0.0));
        }
    }
    outColour = cp.mode < 0.5 ? vec4(vec3(scale), 1.0) : vec4(add, 0.0);
}
