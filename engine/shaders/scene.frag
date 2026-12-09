#version 450
#ifdef RELIGHT
// Remaster relight mode (lane relight): scene_relight.frag, the REMASTER variant lit live (relight.glsl, set 5).
#extension GL_GOOGLE_include_directive : require
#endif
#ifdef NATURE
// Lane nature (docs/remaster/nature.md): scene_rm_nature.frag / scene_relight_nature.frag, the foliage and grass
// light terms (nature_shade.glsl) at three hooks.
#extension GL_GOOGLE_include_directive : require
#include "nature_frame.glsl"
layout(location = 8) in vec2 vNature;
#endif

layout(location = 0) in vec3 vWorld;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec2 vTexCoord;
layout(location = 3) in vec2 vTexCoord1;
layout(location = 4) in vec4 vTint;
layout(location = 5) in vec3 vLit; // scene.vert: lit per vertex, as retail's fixed-function GL
#ifdef REMASTER
layout(location = 6) in vec4 vClip;
layout(location = 7) in vec4 vPreviousClip;
#endif

layout(location = 0) out vec4 fragColor;
#ifdef REMASTER
// Remaster frame targets (docs/remaster/frame.md): the motion to the last frame in UV units (previous - current),
// and FSR's reactive value. Blended pipelines blend the motion by its w (SRC_ALPHA, ONE_MINUS_SRC_ALPHA: 1 where
// the texel is solid, 0 where the surface behind keeps its motion) and take the reactive one with MAX.
layout(location = 1) out vec4 fragMotion;
layout(location = 2) out float fragReactive;
#endif

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
#ifdef REMASTER
    vec4 previousModelRows[3];
    vec4 motion;            // x: binding 1 kind, y: reactive class (0 solid, 1 alpha blend, 2 additive), z: seconds
#else
    mat4 viewProjection;
#endif
    vec4 ambient;           // rgb, w = fog far
    vec4 lightPositions[3]; // xyz, w = quadratic attenuation (< 0: a direction)
    uint lightColours[4];   // RGB8 of colour / 4; the last: bump cells x, y, cell x, y (5 bits each; 0 = none), specular (8 bits)
    vec4 fogColor;          // rgb, w = fog on
    vec4 eye;               // xyz, w = fog near
    vec4 uv;                // scale u v, offset u v
    vec4 params;            // alpha reference, lightmap, environment map (2 + a: map only, at alpha a),
                            // unlit (2: also output alpha 1, 3: force shell)
} pc;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
layout(set = 1, binding = 0) uniform sampler2D lightmapTexture;
layout(set = 2, binding = 0) uniform sampler2D envTexture;
layout(set = 3, binding = 0) uniform sampler2D bumpTexture;
#ifdef REMASTER
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams; // w: the texture mip bias for the temporal upscaler (log2(render / output) - 1; 0 without)
#ifdef NATURE
    NATURE_FRAME_FIELDS
#endif
} frame;
#endif
#ifdef RELIGHT
#include "relight.glsl"
// Lane pbr (docs/remaster/pbr.md, VulkanScene::loadPbrMaps): the batch's generated material maps. Set 6: rgb the
// tangent-space normal (128 = 0; +x along +u, +y along +v), a the height (1 high). Set 7: r roughness (0: the
// material table's), g ambient occlusion, b cavity, a the parallax depth / 0.1 m (0 on entities: no parallax).
// Without maps both are flat and change nothing.
layout(set = 6, binding = 0) uniform sampler2D pbrNormalHeight;
layout(set = 7, binding = 0) uniform sampler2D pbrSurface;

// The surface's frame at this fragment from the screen derivatives (the vertices carry no tangents): t and b the
// unit directions of +u and +v in the surface plane, lu and lv the metres per unit of u and v.
struct PbrFrame {
    float detail; // 1 where the maps' texels are at least ~pixel sized; toward 0 where they are magnified
    vec3 t;
    vec3 b;
    vec3 n;
    float lu;
    float lv;
    bool ok;
    vec2 du1;
    vec2 du2;
};
PbrFrame pbrFrame(vec3 n, vec2 uv)
{
    PbrFrame f;
    f.du1 = dFdx(uv);
    f.du2 = dFdy(uv);
    vec3 dp1 = dFdx(vWorld);
    vec3 dp2 = dFdy(vWorld);
    float det = f.du1.x * f.du2.y - f.du2.x * f.du1.y;
    f.ok = abs(det) > 1e-14;
    float inv = f.ok ? 1.0 / det : 0.0;
    vec3 dpdu = (dp1 * f.du2.y - dp2 * f.du1.y) * inv;
    vec3 dpdv = (dp2 * f.du1.x - dp1 * f.du2.x) * inv;
    dpdu -= n * dot(n, dpdu);
    dpdv -= n * dot(n, dpdv);
    f.lu = length(dpdu);
    f.lv = length(dpdv);
    f.ok = f.ok && f.lu > 1e-6 && f.lv > 1e-6;
    f.t = f.ok ? dpdu / f.lu : vec3(1.0, 0.0, 0.0);
    f.b = f.ok ? dpdv / f.lv : vec3(0.0, 1.0, 0.0);
    f.n = n;
    // A magnified texture (a texel over several pixels) has no relief finer than its texels to show: bumps made
    // from its texels turn into soft blobs. Its normal and parallax fade out.
    vec2 texels = vec2(textureSize(pbrNormalHeight, 0));
    float perPixel = max(length(f.du1 * texels), length(f.du2 * texels));
    f.detail = smoothstep(0.2, 0.8, perPixel);
    return f;
}

float pbrHeight(vec2 uv, PbrFrame f)
{
    return textureGrad(pbrNormalHeight, uv, f.du1, f.du2).a;
}

// Parallax occlusion mapping: where the eye's ray meets the height field under `uv`, `depth` metres deep at
// height 0. Faded out with distance (no shimmer far off) and limited at grazing angles (no swimming). Also the
// self-shadow toward the key light from the point it found (gRelightKeyShadow).
vec2 pbrParallax(vec2 uv, PbrFrame f, float depth, out bool moved)
{
    moved = false;
    vec3 toEye = pc.eye.xyz - vWorld;
    float distanceToEye = length(toEye);
    depth *= (1.0 - smoothstep(6.0, 18.0, distanceToEye)) * f.detail;
    vec3 v = toEye / max(distanceToEye, 1e-4);
    vec3 vt = vec3(dot(v, f.t), dot(v, f.b), dot(v, f.n));
    if (depth < 1e-4 || vt.z < 0.05) {
        return uv;
    }
    // The uv shift at full depth: along the view's horizontal part, in each axis' own metres per unit.
    vec2 shift = -vec2(vt.x / f.lu, vt.y / f.lv) / max(vt.z, 0.35) * depth;
    int steps = int(mix(24.0, 8.0, clamp(vt.z, 0.0, 1.0)));
    float stepSize = 1.0 / float(steps);
    vec2 p = uv;
    float ray = 0.0;
    float surface = 1.0 - pbrHeight(p, f);
    vec2 previousP = p;
    float previousRay = 0.0;
    float previousSurface = surface;
    for (int i = 0; i < 24; ++i) {
        if (i >= steps || ray >= surface) {
            break;
        }
        previousP = p;
        previousRay = ray;
        previousSurface = surface;
        p += shift * stepSize;
        ray += stepSize;
        surface = 1.0 - pbrHeight(p, f);
    }
    // Between the last step above the surface and the first below it.
    float after = surface - ray;
    float before = previousSurface - previousRay;
    float w = abs(after - before) > 1e-5 ? clamp(after / (after - before), 0.0, 1.0) : 0.0;
    vec2 hit = mix(p, previousP, w);
    float hitDepth = mix(ray, previousRay, w);
    moved = true;
    if (rl.keyDirection.w > 0.5 && hitDepth > 0.02) {
        vec3 l = rl.keyDirection.xyz;
        vec3 lt = vec3(dot(l, f.t), dot(l, f.b), dot(l, f.n));
        if (lt.z > 0.0) {
            vec2 rise = vec2(lt.x / f.lu, lt.y / f.lv) / max(lt.z, 0.2) * depth;
            float blocked = 0.0;
            for (int j = 1; j <= 6; ++j) {
                float s = hitDepth * float(j) / 6.0;
                float above = (hitDepth - s) - (1.0 - pbrHeight(hit + rise * s, f));
                blocked = max(blocked, above);
            }
            gRelightKeyShadow = 1.0 - 0.85 * smoothstep(0.02, 0.2, blocked);
        }
    }
    return hit;
}
#include "thin_card.glsl"
// lightColours[3] bit 31: a relit object (a creature, door or placeable: VulkanScene::drawBatch, relight "creatures");
// bit 30: a relit windscreen (VulkanScene::relitGlass, relight.glsl relightGlass); the bump fields stay in bits 0..27.
const uint kRelitObjectBit = 0x80000000u;
const uint kRelitGlassBit = 0x40000000u;
#define BUMP_FIELD (pc.lightColours[3] & ~(kRelitObjectBit | kRelitGlassBit))
#else
#define BUMP_FIELD pc.lightColours[3]
#endif
#ifdef NATURE
#include "nature_shade.glsl"
#endif

#ifdef REMASTER
// Surface materials (surface_material.glsl, docs/remaster/materials.md): this draw's record is pc.motion.w.
#include "surface_material.glsl"
layout(set = 4, binding = 1, std430) readonly buffer SurfaceMaterials { SURFACE_TABLE_BODY; };
SurfaceMaterial drawSurface()
{
    uint index = uint(max(pc.motion.w, 0.0));
    return surfaceRecords[index < surfaceHeader.x ? index : 0u];
}
#endif

// ProgFX 1800 distortion (params.w 4), same maths as the GLSL in GlScene.cpp. The ring texture
// (distortiontex.txi: ringtexdistort 32 x 32, built by 00460a90): texel (x, y) holds
// 255 x (0.5 + 0.03 x cos32(25 phase + 60 r)), r the distance of ((x + 1) / 32 - 0.5, (y + 1) / 32 - 0.5)
// from 0, cos32 the 32-step table 004aadf0 / 00743fe8; red and green alike, blue 255. Its 32 bytes:
const float kRingBytes[32] = float[32](135.0, 135.0, 134.0, 133.0, 132.0, 131.0, 130.0, 128.0, 127.0, 126.0,
                                       124.0, 123.0, 122.0, 121.0, 120.0, 119.0, 119.0, 119.0, 120.0, 121.0, 122.0, 123.0, 124.0, 126.0, 127.0,
                                       128.0, 130.0, 131.0, 132.0, 133.0, 134.0, 135.0);
float ringTexel(ivec2 p, float phase)
{
    vec2 f = vec2(p + 1) / 32.0 - 0.5;
    float a = 25.0 * phase + 60.0 * sqrt(f.x * f.x + f.y * f.y);
    return kRingBytes[int(roundEven(a * 5.09295797)) & 31] / 255.0;
}
// GL_LINEAR, clamped (RenderForceDistortion sets GL_CLAMP on the unit; drivers clamp to the edge).
float ringSample(vec2 st, float phase)
{
    vec2 p = st * 32.0 - 0.5;
    vec2 f = p - floor(p);
    ivec2 a = clamp(ivec2(floor(p)), ivec2(0), ivec2(31));
    ivec2 b = clamp(ivec2(floor(p)) + 1, ivec2(0), ivec2(31));
    float near = mix(ringTexel(a, phase), ringTexel(ivec2(b.x, a.y), phase), f.x);
    float far = mix(ringTexel(ivec2(a.x, b.y), phase), ringTexel(b, phase), f.x);
    return mix(near, far, f.y);
}

#ifdef REMASTER
// The output alpha from which a blended texel counts as solid (8-bit textures: 253/255 and up).
const float kSolidAlpha = 0.99;
void writeRemasterTargets(vec4 colour)
{
    // Vulkan NDC and UV both run top-down here (the projection's Y is flipped), so UV = NDC / 2.
    vec2 current = vClip.xy / vClip.w;
    vec2 previous = vPreviousClip.xy / max(vPreviousClip.w, 1e-6);
    // Retail blends most default-state surfaces (walls, characters) at alpha 1: a texel of a blended batch at
    // full alpha hides what is behind it, so it is solid to the upscaler: its own motion, nothing reactive. Only
    // the see-through texels (glass, smoke, leaf edges) keep the motion behind them and turn reactive.
    bool solid = pc.motion.y < 0.5 || (pc.motion.y < 1.5 && colour.a >= kSolidAlpha);
    fragMotion = vec4(vPreviousClip.w > 1e-6 ? (previous - current) * 0.5 : vec2(0.0), 0.0, solid ? 1.0 : 0.0);
    float strength = pc.motion.y > 1.5 ? max(colour.r, max(colour.g, colour.b)) * colour.a : colour.a;
    fragReactive = solid ? 0.0 : clamp(strength * 0.9, 0.0, 0.9);
    if (pc.motion.y < 0.5) {
        // An opaque batch covers its pixel whole: the HDR alpha holds the cover of what is drawn (frame.md "HDR
        // alpha"), and the texel's own alpha (an env mask, a cutout's reference) is not cover. Without this a blended
        // leaf over an opaque texel of alpha < 1 left a part uncovered and the procedural sky showed through.
        fragColor.a = 1.0;
    }
}
#endif

#ifdef RELIGHT
// The relit object's fill (docs/remaster/relight.md "Characters"): Classic's object light, ambient plus the three
// object lights as scene.vert evaluates them (per fragment here), taken as a floor under the relight: where the
// relight is weak (night, away from the lamps) the object keeps Classic's level and colour, where it is strong its
// key and falloff show and the retail share drops to a soft fill. Plus a rim from the light around the object
// (the traced bounce, else the sky hemisphere, and the retail fill) so a figure separates from its background.
struct RelightObjectFill {
    vec3 light; // linear irradiance added to the relit result (times the albedo)
};
const float kObjectSky = 0.2;  // the share of the sky hemisphere or traced bounce a relit object takes
const float kObjectRim = 0.12; // lane blacks: 0.45 lit every grazing edge of a dark suit or hair like a sheen
// retailNormal: the vertex normal as scene.vert has it (one sided: a back face keeps its front normal, no normal map).
RelightObjectFill relightObjectFill(vec3 world, vec3 normal, vec3 retailNormal, vec3 relit, vec4 indirect)
{
    vec3 light = pc.ambient.rgb;
    for (int i = 0; i < 3; ++i) {
        vec3 toLight = pc.lightPositions[i].xyz;
        float attenuation = 1.0;
        if (pc.lightPositions[i].w >= 0.0) {
            toLight -= world;
            attenuation = 1.0 / (1.0 + pc.lightPositions[i].w * dot(toLight, toLight));
            toLight = normalize(toLight);
        }
        light += unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * max(dot(retailNormal, toLight), 0.0);
    }
    // Classic's level on screen: the scene file's exposure (applied after, to everything) is undone here.
    // Lane worlds: rl.gi.w fades it at night (Relight.h Night::objectFloor): Classic's area light is daytime.
    vec3 retail = pow(min(light, vec3(1.0)), vec3(2.2)) * rl.cascadeTexel.w * rl.gi.w;
    RelightObjectFill fill;
    // Lane blacks: a floor, not an extra light. The fill tops the relight up to Classic's level where it falls short
    // and adds nothing where the relight already reaches it; adding at least 0.6 of Classic's object light on top of
    // the relight lit suits, hair and plates twice (grey, silvery, a sheen at night).
    // By luminance, not per channel: a per-channel max took the lamps' red from the relight and the moonlit blue and
    // green from Classic, a hue in neither (kas_m23aa's grey-brown Wookiees read teal).
    const vec3 kLuma = vec3(0.2126, 0.7152, 0.0722);
    float retailLuma = dot(retail, kLuma);
    fill.light = retail * (retailLuma > 1e-5 ? max(1.0 - dot(relit, kLuma) / retailLuma, 0.0) : 0.0);
    // Rim: grazing view angles take the surrounding light (no shadowing: a soft wrap, not a lamp), at the object's
    // share of the sky (kObjectSky) like the rest of its ambient. A face turned away (a fur or hair card seen from
    // behind) is not grazing: |n.v|. Unoccluded, on Kashyyyk's sky x3.5, the rim on every fur card made the Wookiees
    // a bright teal (KOTOR_RELIGHT_DEBUG=fill).
    float nv = clamp(abs(dot(normal, normalize(rl.eye.xyz - world))), 0.0, 1.0);
    vec3 around = (indirect.w > 0.5 ? indirect.rgb : mix(rl.groundRadiance.rgb, rl.skyRadiance.rgb, 0.5 + 0.5 * normal.z))
        * kObjectSky;
    fill.light += pow(1.0 - nv, 3.0) * kObjectRim * (around + retail);
    return fill;
}
#endif

// Same maths as the GLSL in GlScene.cpp.
void main()
{
#if defined(RELIGHT)
    // Lane pbr: the surface frame (derivatives: before any discard), then parallax on relit batches.
    vec3 pbrGeometric = normalize(vNormal);
    if (!gl_FrontFacing) {
        pbrGeometric = -pbrGeometric;
    }
    vec2 pbrUv = vTexCoord * pc.uv.xy + pc.uv.zw;
    PbrFrame pbr = pbrFrame(pbrGeometric, pbrUv);
    bool relitBatch = pc.motion.w < -0.5 && pc.params.w < 0.5 && pc.params.z < 0.5;
    bool parallaxMoved = false;
    if (relitBatch && pbr.ok) {
        float depth = textureGrad(pbrSurface, pbrUv, pbr.du1, pbr.du2).a * 0.1;
        if (depth > 1e-4) {
            pbrUv = pbrParallax(pbrUv, pbr, depth, parallaxMoved);
        }
    }
    vec4 texel = parallaxMoved
        ? textureGrad(sceneTexture, pbrUv, pbr.du1 * exp2(frame.frameParams.w), pbr.du2 * exp2(frame.frameParams.w))
        : texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w);
#elif defined(REMASTER)
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w);
#else
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw);
#endif
#ifdef NATURE
    texel.a = natureGrassAlpha(texel.a, vTexCoord * pc.uv.xy + pc.uv.zw); // hook 0: smooth cutout of near blades
#endif
    if (pc.params.x >= 0.0 && texel.a <= pc.params.x) {
        discard;
        return; // SPIR-V 1.6 discard demotes to a helper that would run on: end it here
    }
#ifdef NATURE
    texel.rgb = natureGrassTexel(texel.rgb, vTexCoord * pc.uv.xy + pc.uv.zw); // hook 1: grass ground and roots
#endif
    if (pc.params.w > 3.5) {
        // Vertex program 0078de48 and the texture shader / ATI shader of 004331d0 / 00432d70: the frame
        // (set 2 here) is read at the pixel moved by 0.1 x the expanded ring texel, x right and y up
        // (nz = 1), the ring stretched once over the screen from its top left. Vulkan's frame copy and
        // gl_FragCoord run top-down. lightPositions[0] = 1/w, 1/h, phase.
        vec2 uv = gl_FragCoord.xy * pc.lightPositions[0].xy;
        float n = ringSample(uv, pc.lightPositions[0].z) * 2.0 - 1.0;
        fragColor = vec4(texture(envTexture, vec2(uv.x + 0.1 * n, uv.y - 0.1 * n)).rgb, 1.0);
#ifdef REMASTER
        writeRemasterTargets(fragColor);
#endif
        return;
    }
    vec3 normal = normalize(vNormal);
    if (!gl_FrontFacing) {
        normal = -normal;
    }
    if (BUMP_FIELD != 0u) {
        // Program 83025c dots the map's normal with the mesh's frame; here the frame comes from the
        // screen derivatives (engine choice). Same maths as the GLSL in GlScene.cpp.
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
            t -= normal * dot(normal, t);
            b -= normal * dot(normal, b);
            if (dot(t, t) > 0.0 && dot(b, b) > 0.0) {
                normal = normalize(normalize(t) * mapNormal.x + normalize(b) * mapNormal.y + normal * mapNormal.z);
            }
        }
    }
    vec3 color;
    vec3 litTerm = vec3(1.0);
#ifdef RELIGHT
    float gRelitEnvWeight = -1.0; // >= 0: a relit fragment's weight for retail's env map
#endif
    float alpha = texel.a * vTint.a;
    if (pc.params.w > 2.5) {
        // Force shell: the program's colour is env[12].w = 1, so the pass is the texel, unlit, at its own alpha.
        color = texel.rgb;
        alpha = texel.a;
    } else if (pc.params.w > 0.5) {
        litTerm = vTint.rgb;
        color = texel.rgb * vTint.rgb;
#ifdef RELIGHT
    } else if (pc.motion.w < -0.5) {
        // Relight (relight.glsl): the texel as albedo; the lightmap kept only as an occlusion term (motion.w:
        // -(1 + roughness x 255 + 256 x metalness x 255 + 65536 x emitter slot), VulkanScene::relightMaterial; >= 0 is
        // the texture index).
        float packed = -pc.motion.w - 1.0;
        float roughness = clamp(mod(packed, 256.0) / 255.0, 0.02, 1.0);
        float metalness = clamp(mod(floor(packed / 256.0), 256.0) / 255.0, 0.0, 1.0);
        // The retail env map below: only on room surfaces the table calls metal. Not on relit objects: their metal
        // texels (the env mask) take the relight's own specular; retail's chrome cube map, lit by the relit
        // irradiance, turned armour plates white (kas_m23aa at night).
        gRelitEnvWeight = (pc.lightColours[3] & kRelitObjectBit) != 0u ? 0.0 : metalness;
        int emitterSlot = int(floor(packed / 65536.0));
        // Lane worlds (relight.sand): the sand slot marks a sand texture, not a lamp (relight.glsl grain shading).
        gRelightSand = emitterSlot == kRelightSandSlot ? 1.0 : 0.0;
        gRelightFootprint = max(length(dFdx(vWorld)), length(dFdy(vWorld)));
        if (pc.params.z > 0.5 && pc.params.z < 1.5) {
            // Retail's env mask (0046ff70: the env map at 1 - texel alpha) says which texels are the bare metal; the
            // rest of the texture (paint, decals, grime) is not.
            metalness *= 1.0 - texel.a;
            // Nor are they smooth: only the masked texels keep the record's roughness (an armour plate, a floor's
            // polished inlay); cloth, skin and paint around them are matte.
            roughness = mix(max(roughness, 0.7), roughness, 1.0 - texel.a);
        }
        vec3 albedo = pow(texel.rgb, vec3(2.2));
        // Lane pbr: the maps' normal (its shortening in the mips widens the lobe: Toksvig), roughness (never
        // glossier than the table), AO and cavity.
        vec4 pbrNh = textureGrad(pbrNormalHeight, pbrUv, pbr.du1, pbr.du2);
        vec4 pbrSf = textureGrad(pbrSurface, pbrUv, pbr.du1, pbr.du2);
        vec3 pbrN = (pbrNh.xyz * 255.0 - 128.0) / 127.0;
        if (pbr.ok && (pbrN.x != 0.0 || pbrN.y != 0.0)) {
            float pbrLength = max(length(pbrN), 1e-3);
            pbrN /= pbrLength;
            // Seen at a grazing angle the map's tilt fades out: its texel-sized relief would sparkle there.
            // Far off it fades to 40 % (no distant shimmer under the upscaler).
            float viewCos = abs(dot(pbrGeometric, normalize(pc.eye.xyz - vWorld)));
            float far = mix(1.0, 0.4, smoothstep(25.0, 60.0, length(pc.eye.xyz - vWorld)));
            pbrN = normalize(vec3(pbrN.xy * smoothstep(0.03, 0.3, viewCos) * pbr.detail * far, pbrN.z));
            gRelightShadowNormal = normal;
            vec3 mapped = normalize(pbr.t * pbrN.x + pbr.b * pbrN.y + normal * pbrN.z);
            // Keep it facing the eye (a tilt past the silhouette would light the back).
            vec3 toEye = normalize(pc.eye.xyz - vWorld);
            float facing = dot(mapped, toEye);
            if (facing < 0.02) {
                mapped = normalize(mapped + toEye * (0.02 - facing));
            }
            normal = mapped;
            float variance = clamp((1.0 - pbrLength) / pbrLength, 0.0, 1.0);
            if (variance > 0.0) {
                roughness = sqrt(min(roughness * roughness + variance, 1.0));
            }
        }
        roughness = max(roughness, pbrSf.r);
        // The AO relative to the texture's mean (its last mip): the crevices darker, the rest a little lighter, the
        // light it receives on average unchanged. As an absolute factor it dimmed every bounce of the traced GI, which
        // feeds on this light: kas_m23aa's GI-lit night went 36% darker from a mean AO of 0.9.
        float pbrMeanAo = textureLod(pbrSurface, pbrUv, 16.0).g;
        gRelightAo = clamp(pbrSf.g / max(pbrMeanAo, 0.25), 0.0, 1.15);
        gRelightCavity = pbrSf.b;
        float occlusion = 1.0;
        if (pc.params.y > 0.5) {
            vec3 bakedRgb = texture(lightmapTexture, vTexCoord1).rgb;
            float baked = dot(bakedRgb, vec3(0.2126, 0.7152, 0.0722));
            occlusion = mix(1.0, clamp(baked * 1.4, 0.0, 1.0), rl.skyRadiance.w);
            if (rl.gi.z > 0.0) {
                // Lane worlds (relight lightmap_tint): retail colours sand and rock through the bake; keep its chroma
                // (linear, luminance 1) on the albedo, so a relit dune keeps its gold.
                vec3 bakedLinear = pow(bakedRgb, vec3(2.2));
                float bakedLum = dot(bakedLinear, vec3(0.2126, 0.7152, 0.0722));
                vec3 chroma = bakedLum > 1e-3 ? clamp(bakedLinear / bakedLum, vec3(0.0), vec3(3.0)) : vec3(1.0);
                albedo *= mix(vec3(1.0), chroma, rl.gi.z);
            }
        }
        // Leaf, grass and fence cards: two-sided, little specular (relight.glsl gRelightThin).
        bool cutout = pc.params.x >= 0.0 || abs(pc.motion.y - 1.0) < 0.5;
        // Not on a relit object: a creature's fur or hair (n_wookiem*, mean alpha 0.87) is a cutout on a closed body,
        // lit one-sided as retail does; as a card the lamps behind a Wookiee lit its front at 0.6.
        bool relitObject = (pc.lightColours[3] & kRelitObjectBit) != 0u;
        bool card = !relitObject && thinCard(vTexCoord * pc.uv.xy + pc.uv.zw, cutout, pc.params.z > 0.5);
        gRelightThin = card ? 1.0 : 0.0;
#ifdef NATURE
        natureRough(roughness, metalness); // hook 3: grass blades fully rough, no highlight; foliage at least 0.9
#endif
        vec4 indirect = relightIndirect(gl_FragCoord);
        if ((pc.lightColours[3] & kRelitObjectBit) != 0u) {
            // A relit object has no lightmap to say how much sky it sees: the full hemisphere (sky x3.5 on Kashyyyk at
            // night), or the traced bounce that sees the same sky (gi_strength 1.5), lit figures near white under a canopy
            // whose floor its lightmap keeps dark, and the smooth shape shading read as a sheen. It takes a fifth of either;
            // Classic's object light (relightObjectFill) stays the floor, so it is never darker than Classic.
            occlusion = kObjectSky;
        }
        RelightResult lit = relightShade(vWorld, normal, albedo, occlusion, roughness, metalness, gl_FragCoord.xy,
                                         indirect);
        // The mesh's self illumination (only meshes without a lightmap carry one). Lane worlds: it is retail's stand-in
        // for daylight (danm14aa's tree leaves and the Enclave's hanging ivy), so it fades with Classic's object light
        // at night (rl.gi.w, Relight.h Night::objectFloor); a lamp, window or screen glows through its emitter slot.
        float selfIllum = emitterSlot > 0 && emitterSlot <= kRelightEmitters ? 1.0 : rl.gi.w;
        vec3 radiance = lit.radiance + albedo * pow(vTint.rgb, vec3(2.2)) * selfIllum;
        if ((pc.lightColours[3] & kRelitObjectBit) != 0u) {
            // A relit creature, door or placeable: retail lights it per vertex from the area's ambient and its three
            // nearest object lights (the Classic route), which carries the area's level and colour; the relight
            // alone (a dim night hemisphere, falloff points, GI) left faces near black and armour grey.
            RelightObjectFill fill = relightObjectFill(vWorld, normal, normalize(vNormal), lit.irradiance, indirect);
            radiance += albedo * fill.light;
            if (rl.params.y > 3.5) { // KOTOR_RELIGHT_DEBUG relit (4): the relight alone; fill (5): the object fill alone
                lit.irradiance = rl.params.y > 4.5 ? fill.light : lit.irradiance;
            } else {
                lit.irradiance += fill.light;
            }
        }
        if (emitterSlot > 0 && emitterSlot <= kRelightEmitters) {
            // Its own glow (a light, a screen, a lamp's bulb or window as the lamp switches: docs/remaster/relight.md).
            vec4 emitter = rl.emitters[emitterSlot - 1];
            radiance += albedo * (emitter.x * surfaceEmissionMask(emitter.z > 0.5 ? kSurfEmitChroma : 0u, emitter.xy, texel.rgb));
        }
        if ((pc.lightColours[3] & kRelitGlassBit) != 0u) {
            // A vehicle's windscreen (lane saber): tinted, glossy glass in place of its texture lit as a pale albedo
            // (relight.glsl relightGlass). Its own smooth face, not the lane pbr map's relief; an emitter (the cockpit's
            // systems coming on) is a faint glow inside it.
            vec3 face = dot(gRelightShadowNormal, gRelightShadowNormal) > 0.5 ? gRelightShadowNormal : normal;
            float inside = emitterSlot > 0 && emitterSlot <= kRelightEmitters ? rl.emitters[emitterSlot - 1].x : 0.0;
            radiance = relightGlass(vWorld, face, texel.rgb, lit.irradiance, inside, gl_FragCoord.xy);
            gRelitEnvWeight = 0.0;
        }
#ifdef NATURE
        radiance += natureRelight(vWorld, normal, albedo, gl_FragCoord.xy); // hook 2: sun through leaves, sheen
#endif
        if (rl.params.y > 0.5) {
            radiance = relightDebug(vWorld, normal, lit, gl_FragCoord.xy);
        }
        litTerm = pow(min(lit.irradiance, vec3(1.0)), vec3(1.0 / 2.2));
        color = pow(max(radiance, vec3(0.0)), vec3(1.0 / 2.2));
#endif
    } else if (pc.params.y < 0.5 && pc.lightColours[3] == 0u) {
        litTerm = vLit;
        color = texel.rgb * vLit;
    } else {
        vec3 light;
        vec3 specular = vec3(0.0);
        if (pc.params.y > 0.5) {
            light = texture(lightmapTexture, vTexCoord1).rgb;
        } else {
            light = pc.ambient.rgb;
            float bumpSpecular = float((pc.lightColours[3] >> 20u) & 255u) / 255.0;
            for (int i = 0; i < 3; ++i) {
                vec3 toLight = pc.lightPositions[i].xyz;
                float attenuation = 1.0;
                if (pc.lightPositions[i].w >= 0.0) {
                    toLight -= vWorld;
                    attenuation = 1.0 / (1.0 + pc.lightPositions[i].w * dot(toLight, toLight));
                    toLight = normalize(toLight);
                }
                light += unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * max(dot(normal, toLight), 0.0);
                if (bumpSpecular > 0.0) {
                    // Program 830250: attenuation * con0 * (N.H)^8 * (1 - texel alpha).
                    float nh = max(dot(normal, normalize(toLight + normalize(pc.eye.xyz - vWorld))), 0.0);
                    specular += unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * bumpSpecular * pow(nh, 8.0);
                }
            }
        }
        // The exe sets no colour scale (no RGB_SCALE push), so a lit colour tops out at the texel.
        litTerm = min(light + vTint.rgb, vec3(1.0));
        color = texel.rgb * litTerm + specular * (1.0 - texel.a);
#ifdef NATURE
        // Hook 3: the sun through the foliage, by the share of light the bake gives here.
        color += natureTranslucency(vWorld, normal, texel.rgb, clamp(dot(litTerm, vec3(0.299, 0.587, 0.114)) * 1.5, 0.0, 1.0));
#endif
    }
    if (pc.params.z > 0.5) {
        vec3 r = reflect(normalize(vWorld - pc.eye.xyz), normal);
        vec2 ll = vec2(atan(r.y, r.x) / 6.2831853 + 0.5, acos(clamp(r.z, -1.0, 1.0)) / 3.14159265);
        vec3 env = texture(envTexture, ll).rgb;
        if (pc.params.z > 1.5) {
            color = env;
            alpha = vTint.a * (pc.params.z - 2.0);
        } else {
            // A relit fragment shades its own specular (relight.glsl, the material's roughness and metalness, the env
            // mask): retail's env map on top doubled it, and on skin, cloth, wood and paint whose TXI names an env
            // map (cm_specmap, cm_baremetal on pfbd01, cm_kashyyyk) it was the plastic and wet look. It stays only on
            // what the material table calls metal (gRelitEnvWeight; -1 outside relight: retail's maths).
            // Retail ATI program 830258 with a lightmap adds the environment. The bump route 00470860 adds with or
            // without a lightmap. Without a lightmap, retail's route without fragment shaders (0046ff70, the one
            // the retail captures take) draws the cube map alone under the vertex lighting (texture env MODULATE),
            // then the texture over it with SRC_ALPHA / ONE_MINUS_SRC_ALPHA (0073f270): the reflection is lit.
#ifdef RELIGHT
            if (gRelitEnvWeight >= 0.0) {
                color += env * (pc.params.y > 0.5 ? vec3(1.0) : litTerm) * ((1.0 - texel.a) * gRelitEnvWeight);
            } else
#endif
            {
                color = pc.params.y > 0.5 || BUMP_FIELD != 0u ? color + env * (1.0 - texel.a) : mix(env * (pc.params.z > 1.1 ? vec3(1.0) : litTerm), color, texel.a);
            }
            alpha = vTint.a;
        }
    }
    if (pc.params.w > 1.5 && pc.params.w < 2.5) {
        alpha = 1.0;
    }
#ifdef REMASTER
    if (surfaceHeader.y != 0u) {
        // --remaster-debug-materials: the class colour, shaded by the facing so shapes still read.
        float facing = abs(dot(normal, normalize(pc.eye.xyz - vWorld)));
        // Blended surfaces (water at wateralpha 0.3, panes) show their class at full strength; additive ones add.
        fragColor = vec4(surfaceDebugColour(drawSurface().kind) * (0.35 + 0.65 * facing), pc.motion.y > 1.5 ? alpha : 1.0);
        writeRemasterTargets(fragColor);
        return;
    }
#endif
#if defined(REMASTER) && !defined(RELIGHT)
    // Remaster emission (surface_material.glsl, docs/remaster/materials.md "Emission"): a light, sign or screen
    // adds its own light in linear HDR, above SDR white, so bloom, the tone map and FSR see it glow. Opaque and
    // alpha-blended batches (an additive one adds its light already), not the force shell.
    if (pc.params.w < 2.5 && pc.motion.y < 1.5 && pc.motion.w >= 0.0) {
        vec3 emitted = surfaceEmission(drawSurface(), texel.rgb);
        if (max(emitted.r, max(emitted.g, emitted.b)) > 0.0) {
            color = pow(pow(max(color, vec3(0.0)), vec3(2.2)) + emitted, vec3(1.0 / 2.2));
        }
    }
#endif
    if (pc.fogColor.w > 0.5) {
        float fog = clamp((length(vWorld - pc.eye.xyz) - pc.eye.w) / max(pc.ambient.w - pc.eye.w, 1.0), 0.0, 1.0);
        color = mix(color, pc.fogColor.rgb, fog);
    }
    fragColor = vec4(color, alpha);
#ifdef REMASTER
    writeRemasterTargets(fragColor);
#endif
}
