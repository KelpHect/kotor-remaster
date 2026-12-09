#version 460
#extension GL_GOOGLE_include_directive : require

// Remaster G-buffer prepass (VulkanRemaster): the solid surfaces' normal and albedo for the
// screen-space ray passes (AO, GI). Drawn with shaders/scene.vert and the Classic push block.
// Built twice: plain (AO / GI / emissive), and RM_TRACED, which also writes what the traced shadow and
// reflection passes (rt_shadows.comp, rt_reflections.comp) need of each pixel: the scene shader's own
// shading normal and the triangle's geometric normal (docs/remaster/raytracing.md "Rays from compute").
// RM_MIRROR: the RM_TRACED build for the mirror layer (VulkanRemaster::beginMirror), its two targets only.
#ifdef RM_MIRROR
#define RM_TRACED 1
#endif

layout(location = 0) in vec3 vWorld;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec2 vTexCoord;
layout(location = 3) in vec2 vTexCoord1;
layout(location = 4) in vec4 vTint;
layout(location = 5) in vec3 vLit;

#include "rt_kind.glsl"

#ifdef RM_MIRROR
layout(location = 0) out vec4 outShade;
layout(location = 1) out vec4 outGeometry;
#else
layout(location = 0) out vec4 outNormal; // xyz world normal facing the eye, w = 1 lightmapped, 0.5 lit, 0.25 unlit
// rgb texel x material; a: the surface's cover, the alpha scene_rt.frag blends a blended batch with (1 for the
// others): composite.frag lays AO / GI / emissive light on the pixel by it, so a leaf card's see-through texels
// do not take light the pixel does not show.
layout(location = 1) out vec4 outAlbedo;
#ifdef RM_TRACED
// xyz: scene_rt.frag's `normal` (front-facing, bump-mapped), w: kTraced* flags (rt_traced.glsl); 0 = no surface.
layout(location = 2) out vec4 outShade;
// xyz: the triangle's geometric normal facing the eye (scene_rt.frag geometricNormal); w: 1 + the batch's surface
// material record (its scene texture index, the remaster push block's motion.w) + the texel's alpha / 2, for
// rt_reflections.comp (RGBA32F: exact past 16384 records).
layout(location = 3) out vec4 outGeometry;
#endif
#endif

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
    mat4 viewProjection;
    vec4 ambient;
    vec4 lightPositions[3];
    uint lightColours[4];
    vec4 fogColor;
    vec4 eye;
    vec4 uv;
    vec4 params;
} pc;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
#include "../thin_card.glsl"
#ifdef RM_TRACED
layout(set = 3, binding = 0) uniform sampler2D bumpTexture;
// rm-frame's frame block (scene.vert): the scene pass's texture mip bias, so the alpha test keeps exactly the
// fragments the scene pass keeps (a hole here that the scene draws would leave its fragment untraced).
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams; // w: the texture mip bias for the temporal upscaler
} frame;
// Lane pbr (docs/remaster/pbr.md, VulkanScene::gbufferPipelineLayout): the batch's material maps; set 7 r is the
// roughness (0: the material table's), which rt_reflections.comp takes as a floor (never glossier). The flat pair
// without maps.
layout(set = 7, binding = 0) uniform sampler2D pbrSurface;
#endif

// A blended texel at or below this cover is a hole to the G-buffer, as to the rays (kotor::matterAlphaRef).
const float kMatterCover = 0.5;

void main()
{
#ifdef RM_TRACED
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w);
#else
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw);
#endif
    if (pc.params.x >= 0.0 && texel.a <= pc.params.x) {
        // SPIR-V 1.6: demoted to a helper, which runs on so its quad's derivatives below stay defined.
        discard;
    }
#ifndef RM_MIRROR
    // scene_rt.frag's output alpha; only a blended batch (VulkanScene's reactive class 1 in viewProjection[13])
    // blends with it.
    float cover = pc.params.w > 2.5 ? texel.a : texel.a * vTint.a;
    if (pc.params.z > 0.5) {
        cover = pc.params.z > 1.5 ? vTint.a * (pc.params.z - 2.0) : vTint.a;
    }
    if (pc.params.w > 1.5 && pc.params.w < 2.5) {
        cover = 1.0;
    }
    bool blended = abs(pc.viewProjection[3][1] - 1.0) < 0.5;
    if (blended && pc.params.z < 1.5 && cover <= kMatterCover) {
        // A mostly see-through texel of a blended batch (a leaf card's clear part, a pane) is not the pixel's
        // surface: the one behind it keeps the pixel, so its traced shadows, AO and GI are not lost behind the
        // card's rectangle. The rays treat these texels as holes too (kotor::matterAlphaRef). Water keeps its
        // pixel (lane water).
        discard;
    }
#endif
    vec3 normal = normalize(vNormal);
    if (!gl_FrontFacing) {
        normal = -normal;
    }
    vec3 toEye = pc.eye.xyz - vWorld;
    vec3 geometric = normalize(cross(dFdx(vWorld), dFdy(vWorld)));
    if (dot(geometric, toEye) < 0.0) {
        geometric = -geometric;
    }
#ifdef RM_TRACED
    // scene_rt.frag's shading normal, the same steps in the same order: front-facing, then the bump map.
    vec3 shade = normal;
    if (pc.lightColours[3] != 0u) {
        vec2 cells = vec2(float(pc.lightColours[3] & 31u), float((pc.lightColours[3] >> 5u) & 31u));
        vec2 cell = vec2(float((pc.lightColours[3] >> 10u) & 31u), float((pc.lightColours[3] >> 15u) & 31u));
        vec3 mapNormal = textureGrad(bumpTexture, (fract(vTexCoord) + cell) / cells, dFdx(vTexCoord) / cells, dFdy(vTexCoord) / cells).rgb * 2.0 - 1.0;
        vec3 dp1 = dFdx(vWorld);
        vec3 dp2 = dFdy(vWorld);
        vec2 d1 = dFdx(vTexCoord);
        vec2 d2 = dFdy(vTexCoord);
        float det = d1.x * d2.y - d2.x * d1.y;
        if (det != 0.0) {
            float s = det < 0.0 ? -1.0 : 1.0;
            vec3 t = (dp1 * d2.y - dp2 * d1.y) * s;
            vec3 b = (dp2 * d1.x - dp1 * d2.x) * s;
            t -= shade * dot(shade, t);
            b -= shade * dot(shade, b);
            if (dot(t, t) > 0.0 && dot(b, b) > 0.0) {
                shade = normalize(normalize(t) * mapNormal.x + normalize(b) * mapNormal.y + shade * mapNormal.z);
            }
        }
    }
    // rt_traced.glsl kTraced*: 1 a shadow receiver (scene_rt.frag lights it: shade mode 0), 2 lightmapped
    // (its shadows come from dynamic casters only), 4 environment mapped (a mirror ray).
    float flags = (pc.params.w < 0.5 ? 1.0 : 0.0) + (pc.params.y > 0.5 ? 2.0 : 0.0) + (pc.params.z > 0.5 ? 4.0 : 0.0);
    // Above the flags, x 16: the material map's roughness in 63 steps (rt_traced.glsl kTracedRoughnessSteps; 0 = no
    // map). At most 8 + 7 + 16 x 63 = 1023: exact in the RGBA16F target.
    float mapRoughness = texture(pbrSurface, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w).r;
    flags += 16.0 * floor(clamp(mapRoughness, 0.0, 1.0) * 63.0 + 0.5);
    outShade = vec4(shade, flags + 8.0); // 8: a surface is here (0 is the clear value)
    // pc.viewProjection[3] is the remaster push block's motion (this pipeline's layout): w the material record.
    float record = floor(max(pc.viewProjection[3][3], 0.0));
    outGeometry = vec4(geometric, 1.0 + record + clamp(texel.a, 0.0, 1.0) * 0.499);
#endif
    if (dot(normal, toEye) < 0.0) {
        normal = geometric;
    }
    // A self-illuminated surface (a lamp, a light panel: vertex self-illumination at or above half, the
    // emissive list's default threshold) glows by itself, so it counts as unlit: no AO, GI or emissive light.
    bool glowing = max(vTint.r, max(vTint.g, vTint.b)) >= 0.5;
    float kind = pc.params.w > 0.5 || glowing ? 0.25 : (pc.params.y > 0.5 ? 1.0 : 0.5);
    bool cutout = pc.params.x >= 0.0 || abs(pc.viewProjection[3][1] - 1.0) < 0.5;
    if (kind > 0.3 && (pc.viewProjection[3][3] < -0.5 || thinCard(vTexCoord * pc.uv.xy + pc.uv.zw, cutout, pc.params.z > 0.5))) {
        // A grass card (VulkanScene::drawBatch) or another thin card (leaves, fences): GI and emissive light, no AO
        // (rt_screen.glsl). The cards of a bush or a canopy hide each other's hemisphere, and the traced AO turned
        // whole bushes black (kas_m23aa lka_tree05 / lka_leaf03).
        kind += kKindNoAo;
    }
#ifndef RM_MIRROR
    outNormal = vec4(normal, kind);
    outAlbedo = vec4(texel.rgb, blended ? clamp(cover, 0.0, 1.0) : 1.0);
#endif
}
