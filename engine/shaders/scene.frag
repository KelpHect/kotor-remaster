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
#include "thin_card.glsl"
// lightColours[3] bit 31: a relit object (a creature, door or placeable: VulkanScene::drawBatch, relight "creatures");
// the bump fields stay in bits 0..27.
const uint kRelitObjectBit = 0x80000000u;
#define BUMP_FIELD (pc.lightColours[3] & ~kRelitObjectBit)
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
const float kObjectRim = 0.12; // lane blacks: 0.45 lit every grazing edge of a dark suit or hair like a sheen
RelightObjectFill relightObjectFill(vec3 world, vec3 normal, vec3 relit, vec4 indirect)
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
        light += unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * max(dot(normal, toLight), 0.0);
    }
    vec3 retail = pow(min(light, vec3(1.0)), vec3(2.2));
    RelightObjectFill fill;
    // Lane blacks: a floor, not an extra light. The fill tops the relight up to Classic's level where it falls short
    // and adds nothing where the relight already reaches it; adding at least 0.6 of Classic's object light on top of
    // the relight lit suits, hair and plates twice (grey, silvery, a sheen at night).
    fill.light = max(retail - relit, vec3(0.0));
    // Rim: grazing view angles take the surrounding light (no shadowing: a soft wrap, not a lamp).
    float nv = clamp(dot(normal, normalize(rl.eye.xyz - world)), 0.0, 1.0);
    vec3 around = indirect.w > 0.5 ? indirect.rgb : mix(rl.groundRadiance.rgb, rl.skyRadiance.rgb, 0.5 + 0.5 * normal.z);
    fill.light += pow(1.0 - nv, 3.0) * kObjectRim * (around + retail);
    return fill;
}
#endif

// Same maths as the GLSL in GlScene.cpp.
void main()
{
#ifdef REMASTER
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w);
#else
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw);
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
        if (pc.params.z > 0.5 && pc.params.z < 1.5) {
            // Retail's env mask (0046ff70: the env map at 1 - texel alpha) says which texels are the bare metal; the
            // rest of the texture (paint, decals, grime) is not.
            metalness *= 1.0 - texel.a;
            // Nor are they smooth: only the masked texels keep the record's roughness (an armour plate, a floor's
            // polished inlay); cloth, skin and paint around them are matte.
            roughness = mix(max(roughness, 0.7), roughness, 1.0 - texel.a);
        }
        vec3 albedo = pow(texel.rgb, vec3(2.2));
        float occlusion = 1.0;
        if (pc.params.y > 0.5) {
            float baked = dot(texture(lightmapTexture, vTexCoord1).rgb, vec3(0.2126, 0.7152, 0.0722));
            occlusion = mix(1.0, clamp(baked * 1.4, 0.0, 1.0), rl.skyRadiance.w);
        }
        // Leaf, grass and fence cards: two-sided, little specular (relight.glsl gRelightThin).
        bool cutout = pc.params.x >= 0.0 || abs(pc.motion.y - 1.0) < 0.5;
        gRelightThin = thinCard(vTexCoord * pc.uv.xy + pc.uv.zw, cutout, pc.params.z > 0.5) ? 1.0 : 0.0;
        vec4 indirect = relightIndirect(gl_FragCoord);
        RelightResult lit = relightShade(vWorld, normal, albedo, occlusion, roughness, metalness, gl_FragCoord.xy,
                                         indirect);
        vec3 radiance = lit.radiance + albedo * pow(vTint.rgb, vec3(2.2));
        if ((pc.lightColours[3] & kRelitObjectBit) != 0u) {
            // A relit creature, door or placeable: retail lights it per vertex from the area's ambient and its three
            // nearest object lights (the Classic route), which carries the area's level and colour; the relight
            // alone (a dim night hemisphere, falloff points, GI) left faces near black and armour grey.
            RelightObjectFill fill = relightObjectFill(vWorld, normal, lit.irradiance, indirect);
            radiance += albedo * fill.light;
            lit.irradiance += fill.light;
        }
        if (emitterSlot > 0 && emitterSlot <= kRelightEmitters) {
            // Its own glow (a light, a screen, a lamp's bulb or window as the lamp switches: docs/remaster/relight.md).
            vec4 emitter = rl.emitters[emitterSlot - 1];
            radiance += albedo * (emitter.x * surfaceEmissionMask(emitter.z > 0.5 ? kSurfEmitChroma : 0u, emitter.xy, texel.rgb));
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
