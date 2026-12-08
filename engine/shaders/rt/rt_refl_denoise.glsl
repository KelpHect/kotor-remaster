// The reflection denoiser (docs/remaster/raytracing.md "Reflections"): rt_refl_temporal.comp, then two
// rt_refl_atrous.comp passes, between rt_reflections.comp and the scene pass (VulkanRemaster::traceScene).
// A rough surface's GGX ray is one jittered sample a frame: the temporal pass accumulates it through the
// surface's reprojection (the camera's motion: rtFrame.prevViewProj), clamped to the current neighbourhood and
// kept longer the rougher the surface; the a-trous passes blur it within surfaces of the same layer, plane,
// normal and roughness. A sharp surface (roughness below kSpecularSharp) passes through untouched: its ray is
// the mirror direction and has no noise, so it never ghosts.
//
// Signals (RGBA32F): rgb the reflected light times the hit fraction, a = frames x 4 + hit fraction x 2.
// The surface images (rt_reflections.comp outSurface, RGBA32F): xyz the traced surface, w = layer (1 the mirror
// layer, 2 the G-buffer; 0 no ray) + roughness x 0.49.
// The output (the reflection target the scene pass reads, RGBA16F): rgb as above, a = layer + hit fraction x 0.499.

#define RT_SET 0
#include "rt_frame.glsl"

layout(set = 1, binding = 0) uniform sampler2D inSignal;      // this pass's input (temporal: the noisy target)
layout(set = 1, binding = 1) uniform sampler2D inSurface;     // this frame's surface image
layout(set = 1, binding = 2) uniform sampler2D inHistory;     // temporal: the last frame's accumulated signal
layout(set = 1, binding = 3) uniform sampler2D inPrevSurface; // temporal: the last frame's surface image
layout(set = 1, binding = 4) uniform sampler2D gShade;        // the G-buffer's shading normal (layer 2)
layout(set = 1, binding = 5) uniform sampler2D mirrorShade;   // the mirror layer's (layer 1)
layout(set = 1, binding = 6, rgba32f) uniform writeonly image2D outSignal;
layout(set = 1, binding = 7, rgba16f) uniform writeonly image2D outFinal;

layout(push_constant) uniform ReflectionDenoisePush {
    uint step;  // a-trous tap spacing (before the roughness scale)
    uint final; // 1: write outFinal (the reflection target) instead of outSignal
    uint reset; // 1: no history (the first frame, a resize)
    uint historyScale; // temporal pass: renders per picture frame (--record-substeps), the history holds that many times more
} rp;

const float kSharpRoughness = 0.1; // rt_specular.glsl kSpecularSharp

int surfaceLayer(vec4 surface) { return int(floor(surface.w + 1e-3)); }
float surfaceRoughness(vec4 surface) { return clamp(fract(surface.w + 1e-3) / 0.49, 0.0, 1.0); }

float signalFrames(vec4 v) { return floor(v.a / 4.0 + 1e-3); }
float signalHit(vec4 v) { return clamp((v.a - signalFrames(v) * 4.0) / 2.0, 0.0, 1.0); }
vec4 packSignal(vec3 light, float hit, float frames) { return vec4(light, frames * 4.0 + clamp(hit, 0.0, 1.0) * 2.0); }

float luminance(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

vec3 layerNormal(ivec2 pixel, int layer)
{
    vec3 n = layer == 1 ? texelFetch(mirrorShade, pixel, 0).xyz : texelFetch(gShade, pixel, 0).xyz;
    return dot(n, n) > 0.0 ? normalize(n) : vec3(0.0, 0.0, 1.0);
}

void writeOut(ivec2 pixel, vec4 signal, int layer)
{
    if (rp.final != 0u) {
        imageStore(outFinal, pixel, layer > 0 ? vec4(signal.rgb, float(layer) + signalHit(signal) * 0.499) : vec4(0.0));
    } else {
        imageStore(outSignal, pixel, signal);
    }
}
