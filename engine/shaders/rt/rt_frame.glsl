// The remaster frame block (VulkanRemaster.h RmFrame). std140.
#include "bounds.glsl"

const uint kFeatureShadows = 1u;
const uint kFeatureReflections = 2u;
const uint kFeatureAo = 4u;
const uint kFeatureGi = 8u;
const uint kFeatureShadowMap = 16u;
const uint kFeatureEmissive = 32u;
const uint kFeatureSoftShadows = 64u;
// KOTOR_RT_PHASE=trivial (diagnostic): every ray query opaque, first hit, one candidate, a tiny tmax.
const uint kFeatureTrivialRays = 128u;
// KOTOR_RT_PHASE=noquery (diagnostic): the ray tracing pipelines run, no rayQueryProceedEXT is called (no traversal).
const uint kFeatureNoQuery = 256u;
// KOTOR_RT_PHASE=norays (diagnostic): the scene pipeline runs, a shadow ray reserves nothing and starts no query.
const uint kFeatureNoRays = 512u;
// KOTOR_RT_PHASE=counter (diagnostic): a shadow ray reserves from the ray counter (the atomic), then starts no query.
const uint kFeatureCounterOnly = 1024u;
// Lane perf: rt_gi.comp pools its rays over 2x2 pixels (VulkanRemaster::setGiPooling).
const uint kFeatureGiPool = 2048u;
const int kMaxRtLights = 32;

layout(set = RT_SET, binding = 1, std140) uniform RtFrame {
    mat4 viewProj;
    mat4 invViewProj;
    mat4 prevViewProj;
    vec4 eye;          // xyz, w = the angle one pixel spans (radians)
    vec4 ambient;      // rgb the area ambient, w = light count
    vec4 fogColour;    // rgb, w = fog on
    vec4 fogRange;     // near, far, longest traced ray, unused
    vec4 tuning;       // shadow strength, AO radius, GI strength, AO rays
    uvec4 frame;       // feature bits, frame index, width, height
    vec4 shadowLight;  // shadow map: xyz the light, w = far (0: no shadow light)
    vec4 shadowParams; // x the shadow slot's intensity, y the traced passes' pixel stride (1, 2, 4: rt_traced.glsl)
    vec4 sky;          // rgb: what a GI ray that leaves the area sees
    vec4 lightPos[kMaxRtLights];    // xyz, w = quadratic attenuation
    vec4 lightColour[kMaxRtLights]; // rgb, w = 1 when the light casts shadows (MDL shadow flag)
    uvec4 counts;      // x lights[] count, y emissive[] count, z shadow rays per light, w textures[] written
    vec4 tuning2;      // x emissive strength, y default light source radius, z 1 = no history this frame,
                       // w records[] count this frame (exact as a float: instance custom indices are 24 bits)
    uvec4 budget;      // xy device address of this frame's ray counter (scene pass; 0 = none), z rays the scene
                       // pass may trace this frame (all fragments together), w AO rays per pixel after the budget
} rtFrame;

// Every index a shader takes from a buffer is checked against these before it is used: the device
// runs without robustness, so an index past the end reads or writes another allocation.
uint rtRecordCount() { return uint(max(rtFrame.tuning2.w, 0.0)); }
uint rtTextureCount() { return rtFrame.counts.w; }
int rtFrameLightCount() { return clamp(int(rtFrame.ambient.w), 0, kMaxRtLights); }

// Casting lights the traced shadows keep per pixel (rt_shadows.comp writes, scene_rt.frag RM_TRACED reads):
// the first kMaxTracedLights frame lights with the shadow flag, in frame order (nearest the eye first).
// A caster past them counts as lit.
const int kMaxTracedLights = 16;

// The frame light's slot among the casting lights (lightColour.w > 0.5), or -1 past kMaxTracedLights.
int rtCasterSlot(int frameLight)
{
    int slot = 0;
    for (int j = 0; j < min(frameLight, kMaxRtLights); ++j) {
        if (rtFrame.lightColour[j].w > 0.5) {
            ++slot;
        }
    }
    return slot < kMaxTracedLights ? slot : -1;
}
