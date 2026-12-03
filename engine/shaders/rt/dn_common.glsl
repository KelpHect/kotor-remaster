// The remaster denoiser (SvgfDenoiser, VulkanRemaster.cpp): a temporal accumulation with
// reprojection through the world positions, then an edge-stopping a-trous filter (after Schied et al.
// 2017, "Spatiotemporal Variance-Guided Filtering", written for this engine). Set 0 is the ray
// tracing set (for the frame block), set 1 the pass's images.

#define RT_SET 0
#include "rt_frame.glsl"

layout(set = 1, binding = 0) uniform sampler2D inSignal;
layout(set = 1, binding = 1) uniform sampler2D inHistory;
layout(set = 1, binding = 2) uniform sampler2D inPosition;
layout(set = 1, binding = 3) uniform sampler2D inPrevPosition;
layout(set = 1, binding = 4) uniform sampler2D inNormal;
layout(set = 1, binding = 5, rgba16f) uniform writeonly image2D outSignal;

layout(push_constant) uniform DenoisePush {
    uint step;       // a-trous tap spacing
    uint channels;   // 1: AO in r, 3: rgb
    float maxHistory;
    uint reset;      // 1: drop the history (scene change, resize)
} dp;

float luminance(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
float signalLum(vec4 v) { return dp.channels == 1u ? v.r : luminance(v.rgb); }
