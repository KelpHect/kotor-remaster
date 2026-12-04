// The traced scene passes (rt_shadows.comp, rt_reflections.comp; docs/remaster/raytracing.md "Rays from
// compute"): ray-traced shadows and reflections run here, after the G-buffer, and the scene shader
// (scene_rt.frag RM_TRACED) only reads what they wrote. No fragment shader runs a ray query.
// Include after rt_common.glsl. Set 1 holds the pass's images (VulkanRemaster tracedSetLayout_).

layout(set = 1, binding = 0) uniform sampler2D gDepth;    // the G-buffer depth
layout(set = 1, binding = 1) uniform sampler2D gShade;    // gbuffer.frag RM_TRACED outShade
layout(set = 1, binding = 2) uniform sampler2D gGeometry; // gbuffer.frag RM_TRACED outGeometry
// 4 bits per casting light (kMaxTracedLights), four per channel: 15 = fully lit, 0 = fully blocked. RGBA16UI:
// a storage format every device supports (RG32UI would need shaderStorageImageExtendedFormats).
layout(set = 1, binding = 3, rgba16ui) uniform writeonly uimage2D outShadow;
// rt_reflections.comp: rgb the reflection ray's shaded hit (0 on a miss), a = 1 hit, 0 miss. The reflection
// denoiser (rt_refl_denoise.glsl) then writes the target the scene pass reads: a = layer + hit fraction x 0.499.
layout(set = 1, binding = 4, rgba16f) uniform writeonly image2D outReflection;
// The mirror layer (VulkanRemaster::beginMirror): the same targets for the nearest environment-mapped surface
// only, so a mirror floor seen through a blended surface (which holds the G-buffer pixel) gets its ray.
layout(set = 1, binding = 5) uniform sampler2D mirrorDepth;
layout(set = 1, binding = 6) uniform sampler2D mirrorShade;
layout(set = 1, binding = 7) uniform sampler2D mirrorGeometry;
// rt_reflections.comp: the traced surface per pixel for the reflection denoiser (this frame's of two): xyz its
// position, w = layer (1 the mirror layer, 2 the G-buffer, 0 no ray) + roughness x 0.49.
layout(set = 1, binding = 8, rgba32f) uniform writeonly image2D outSurface;

// gbuffer.frag outShade.w - 8 (8 marks a surface).
const uint kTracedReceiver = 1u;   // scene_rt.frag lights it (shade mode 0): its lights can be blocked
const uint kTracedLightmapped = 2u; // its shadows come from dynamic casters only (the lightmap holds the rest)
const uint kTracedEnvMapped = 4u;   // environment mapped: a mirror ray

struct TracedSurface {
    vec3 position;
    vec3 shade;    // scene_rt.frag's shading normal
    vec3 geometry; // the triangle's normal, facing the eye
    uint flags;
    float offset;  // scene_rt.frag gRayOffset
    float material; // gbuffer.frag outGeometry.w: 1 + the surface material record + texel alpha / 2; 0 = none
};

// The surface a layer (the G-buffer, or the mirror layer) holds at `pixel`, from its depth, shade and
// geometry texels; false where it holds none.
bool loadLayerSurface(float depth, vec4 shade, vec4 geometry, ivec2 pixel, out TracedSurface s)
{
    s.position = vec3(0.0);
    s.shade = vec3(0.0, 0.0, 1.0);
    s.geometry = vec3(0.0, 0.0, 1.0);
    s.flags = 0u;
    s.offset = 0.02;
    s.material = 0.0;
    if (depth >= 1.0 || shade.w < 7.5) {
        return false;
    }
    vec2 ndc = (vec2(pixel) + 0.5) / vec2(rtFrame.frame.zw) * 2.0 - 1.0;
    vec4 world = rtFrame.invViewProj * vec4(ndc, depth, 1.0);
    s.position = world.xyz / world.w;
    s.shade = normalize(shade.xyz);
    s.geometry = normalize(geometry.xyz);
    s.material = geometry.w;
    s.flags = uint(shade.w - 8.0 + 0.5);
    s.offset = max(length(s.position - rtFrame.eye.xyz) * 0.002, 0.02);
    return rtFinite(s.position) && rtFinite(s.shade) && rtFinite(s.geometry);
}

bool loadTracedSurface(ivec2 pixel, out TracedSurface s)
{
    return loadLayerSurface(texelFetch(gDepth, pixel, 0).r, texelFetch(gShade, pixel, 0),
                            texelFetch(gGeometry, pixel, 0), pixel, s);
}

bool loadMirrorSurface(ivec2 pixel, out TracedSurface s)
{
    return loadLayerSurface(texelFetch(mirrorDepth, pixel, 0).r, texelFetch(mirrorShade, pixel, 0),
                            texelFetch(mirrorGeometry, pixel, 0), pixel, s);
}

// The traced passes' rays are bounded twice, as the scene shader's were: per pixel (kShadowRayBudget),
// and all pixels together: invocations reserve rays from this frame's counter (rtFrame.budget.xy, zeroed
// at the frame's start) in chunks of kRayChunk, and a reservation that starts at or past the frame's
// budget (rtFrame.budget.z, scaled down by the canary) gets none. So both passes together trace at most
// budget.z + kRayChunk x invocations rays, far under the Windows watchdog at any resolution.
layout(buffer_reference, std430, buffer_reference_align = 4) buffer RayCounter { uint used; };
const int kRayChunk = 8;
int gRaysReserved = 0;

bool reserveRay()
{
    if (gRaysReserved > 0) {
        --gRaysReserved;
        return true;
    }
    if (rtFrame.budget.x == 0u && rtFrame.budget.y == 0u) {
        return false; // no counter this frame: no rays
    }
    uint before = atomicAdd(RayCounter(rtFrame.budget.xy).used, uint(kRayChunk));
    if (before >= rtFrame.budget.z) {
        return false;
    }
    gRaysReserved = kRayChunk - 1;
    return true;
}

// KOTOR_RT_PHASE=norays: the passes run and write "lit" / "no hit", no ray reserves or starts.
// KOTOR_RT_PHASE=counter: a ray reserves from the counter (the atomic), then starts no query.
bool tracedRaysOff() { return (rtFrame.frame.x & kFeatureNoRays) != 0u; }
bool tracedCounterOnly() { return (rtFrame.frame.x & kFeatureCounterOnly) != 0u; }
