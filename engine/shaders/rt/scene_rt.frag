#version 460
#extension GL_GOOGLE_include_directive : require

// Ray tracing variant of shaders/scene.frag in the remaster frame (docs/remaster/raytracing.md).
// The rm-frame REMASTER outputs (motion, reactive) are kept. Built twice:
//   RM_TRACED     - ray-traced shadows and reflections, read from what rt_shadows.comp and
//                   rt_reflections.comp wrote for the G-buffer's surface at this pixel. No ray query runs
//                   here (lane rm-audit, 4 Dec: any ray query in this shader hung the RX 9070 XT);
//   RM_SHADOW_MAP - the raster fallback: the shadow slot's light through a cube shadow map.
// Everything the Classic shader does is kept; a light a ray finds blocked is taken back out of the
// Classic light, so a fully lit pixel matches the Classic one.
// Set 4 is rm-frame's frame block (scene.vert); the ray tracing scene set is 5.

#define REMASTER 1
#define RT_SET 5
#include "rt_frame.glsl"
#ifdef NATURE
// Lane nature (docs/remaster/nature.md): the RM_TRACED build with the grass and foliage terms (nature_shade.glsl).
#include "../nature_frame.glsl"
layout(location = 8) in vec2 vNature;
#endif
#ifdef RM_TRACED
layout(set = RT_SET, binding = 6) uniform usampler2D tracedShadow;    // rt_shadows.comp: 4 bits per casting light
// The denoised reflection (rt_refl_denoise.glsl): rgb the reflected light x hit fraction, a = layer (1 the mirror
// layer, 2 the G-buffer, 0 none) + hit fraction x 0.499.
layout(set = RT_SET, binding = 7) uniform sampler2D tracedReflection;
layout(set = RT_SET, binding = 8) uniform sampler2D tracedDepth;      // the G-buffer depth they traced from
layout(set = RT_SET, binding = 9) uniform sampler2D mirrorDepth;      // the mirror layer's (reflections)
// Surface materials (surface_material.glsl, docs/remaster/materials.md) on rm-frame's set 4: this draw's record is
// pc.motion.w. How strongly the traced reflection shows comes from it (rt_specular.glsl).
#include "surface_material.glsl"
#include "rt_specular.glsl"
layout(set = 4, binding = 1, std430) readonly buffer SurfaceMaterials { SURFACE_TABLE_BODY; };
// Record `index`'s reflectance at the view (cosView), and whether the table holds records.
int reflectionLayer(vec4 traced) { return int(floor(traced.a + 1e-3)); }
float reflectionHit(vec4 traced) { return clamp(fract(traced.a + 1e-3) / 0.499, 0.0, 1.0); }

// Lane pbr (docs/remaster/pbr.md): the batch's material maps on set 7 (VulkanScene::drawBatch; the flat pair
// without maps): r the roughness, 0 = the table's. A floor: a map never makes a surface glossier.
layout(set = 7, binding = 0) uniform sampler2D pbrSurface;
vec3 drawSpecular(uint index, vec3 albedo, float texelAlpha, float cosView, float mapRoughness, out bool known)
{
    known = surfaceHeader.x != 0u;
    if (!known) {
        return vec3(0.0);
    }
    SurfaceMaterial m = surfaceRecords[index < surfaceHeader.x ? index : 0u];
    SurfaceSpecular spec = surfaceSpecular(m, albedo, texelAlpha);
    spec.roughness = max(spec.roughness, mapRoughness);
    return specularWeight(spec, cosView);
}
#else
layout(set = RT_SET, binding = 4) uniform samplerCube shadowCube;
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
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams; // w: the texture mip bias for the temporal upscaler (log2(render / output) - 1; 0 without)
#ifdef NATURE
    NATURE_FRAME_FIELDS
#endif
} frame;
// Surface materials (surface_material.glsl, docs/remaster/materials.md): this draw's record is pc.motion.w
// (RM_TRACED declares the table above, for the traced reflection's strength).
#include "surface_material.glsl"
#ifndef RM_TRACED
layout(set = 4, binding = 1, std430) readonly buffer SurfaceMaterials { SURFACE_TABLE_BODY; };
#endif
SurfaceMaterial drawSurface()
{
    uint index = uint(max(pc.motion.w, 0.0));
    return surfaceRecords[index < surfaceHeader.x ? index : 0u];
}
#ifdef NATURE
#include "../nature_shade.glsl"
#endif

const float kRingBytes[32] = float[32](135.0, 135.0, 134.0, 133.0, 132.0, 131.0, 130.0, 128.0, 127.0, 126.0,
                                       124.0, 123.0, 122.0, 121.0, 120.0, 119.0, 119.0, 119.0, 120.0, 121.0, 122.0, 123.0, 124.0, 126.0, 127.0,
                                       128.0, 130.0, 131.0, 132.0, 133.0, 134.0, 135.0);
float ringTexel(ivec2 p, float phase)
{
    vec2 f = vec2(p + 1) / 32.0 - 0.5;
    float a = 25.0 * phase + 60.0 * sqrt(f.x * f.x + f.y * f.y);
    return kRingBytes[int(roundEven(a * 5.09295797)) & 31] / 255.0;
}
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

// The geometric normal of the pixel's triangle, facing the eye: shadow rays leave along it so a
// smooth-shaded low-poly mesh does not shadow itself at the terminator.
vec3 geometricNormal()
{
    vec3 n = normalize(cross(dFdx(vWorld), dFdy(vWorld)));
    if (dot(n, pc.eye.xyz - vWorld) < 0.0) {
        n = -n;
    }
    return n;
}

bool shadowsOn() { return (rtFrame.frame.x & (kFeatureShadows | kFeatureShadowMap)) != 0u; }

// The triangle's own normal (main sets it in uniform control flow: derivatives).
vec3 gGeoNormal = vec3(0.0, 0.0, 1.0);

#ifdef RM_TRACED
// The traced targets hold this fragment's surface: the G-buffer's surface at this pixel lies where this
// fragment does (main sets it). A fragment the G-buffer does not hold (an additive surface, one behind a
// blended surface that holds the pixel) has no traced shadow: lit. Its reflection comes from the mirror
// layer, the nearest environment-mapped surface at the pixel; a mirror the layer does not hold either keeps
// the environment map.
bool gTraced = false;

// This fragment's texel in the traced targets, clamped inside them (layerSurfaceHere refuses a fragment past them).
ivec2 tracedPixel()
{
    return min(ivec2(gl_FragCoord.xy), ivec2(rtFrame.frame.zw) - 1);
}

// `depth`: the layer's depth at tracedPixel() (tracedDepth or mirrorDepth).
bool layerSurfaceHere(float depth)
{
    if (any(greaterThanEqual(uvec2(gl_FragCoord.xy), rtFrame.frame.zw))) {
        return false;
    }
    ivec2 pixel = ivec2(gl_FragCoord.xy);
    if (depth >= 1.0) {
        return false;
    }
    vec2 ndc = (vec2(pixel) + 0.5) / vec2(rtFrame.frame.zw) * 2.0 - 1.0;
    vec4 world = rtFrame.invViewProj * vec4(ndc, depth, 1.0);
    vec3 traced = world.xyz / world.w;
    // The same triangle drawn by the G-buffer pipeline: equal but for rounding. The tolerance is the ray
    // offset's (0.2 % of the distance, 2 cm at least), doubled.
    float tolerance = max(length(vWorld - pc.eye.xyz) * 0.004, 0.04);
    return distance(traced, vWorld) <= tolerance;
}
#endif

// How much of a light at `lightPos` reaches this pixel. `dynamicOnly`: only creatures, doors and
// placeables block it (a lightmap already holds the static shadows). `frameLight`: the light's index in
// rtFrame.lightPos, or -1.
float lightVisibility(vec3 lightPos, vec3 origin, bool dynamicOnly, int frameLight)
{
#ifdef RM_TRACED
    // rt_shadows.comp traced it for this pixel's surface, with the caster mask of the surface's kind
    // (dynamicOnly matches it: both come from the batch's lightmap).
    if ((rtFrame.frame.x & kFeatureShadows) == 0u || !gTraced || frameLight < 0) {
        return 1.0;
    }
    int slot = rtCasterSlot(frameLight);
    if (slot < 0) {
        return 1.0;
    }
    uvec4 packed = texelFetch(tracedShadow, ivec2(gl_FragCoord.xy), 0);
    uint word = slot < 8 ? (slot < 4 ? packed.x : packed.y) : (slot < 12 ? packed.z : packed.w);
    return float((word >> (uint(slot & 3) * 4u)) & 15u) / 15.0;
#else
    if ((rtFrame.frame.x & kFeatureShadowMap) == 0u || rtFrame.shadowLight.w <= 0.0
        || distance(lightPos, rtFrame.shadowLight.xyz) > 0.01) {
        return 1.0;
    }
    vec3 fromLight = origin - rtFrame.shadowLight.xyz;
    float reach = length(fromLight);
    if (reach >= rtFrame.shadowLight.w) {
        return 1.0;
    }
    // 4 taps around the direction: a softer edge than one compare (texel ~ 0.1 degree).
    vec3 dir = fromLight / reach;
    vec3 side = normalize(cross(dir, abs(dir.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)));
    vec3 up = cross(dir, side);
    float spread = 0.0025;
    float lit = 0.0;
    float bias = 0.03 + reach * 0.004;
    for (int i = 0; i < 4; ++i) {
        vec2 o = vec2((i & 1) == 0 ? -1.0 : 1.0, (i & 2) == 0 ? -1.0 : 1.0) * spread;
        float stored = texture(shadowCube, dir + side * o.x + up * o.y).r * rtFrame.shadowLight.w;
        lit += reach - bias <= stored ? 0.25 : 0.0;
    }
    return mix(1.0, lit, clamp(rtFrame.shadowParams.x, 0.0, 1.0));
#endif
}

// The frame light (rtFrame.lightPos) at this position that casts, as its rtFrame.lightPos index; -1 when
// there is none. lightColour.w holds 1 + the light's lights[] index for casters, 0 otherwise.
int castingLight(vec3 position)
{
    int count = rtFrameLightCount();
    for (int j = 0; j < count; ++j) {
        if (rtFrame.lightColour[j].w > 0.5 && distance(rtFrame.lightPos[j].xyz, position) < 0.01) {
            return j;
        }
    }
    return -1;
}

vec3 lightShare(int i, vec3 normal, out vec3 toLight)
{
    toLight = pc.lightPositions[i].xyz;
    float attenuation = 1.0;
    if (pc.lightPositions[i].w >= 0.0) {
        toLight -= vWorld;
        attenuation = 1.0 / (1.0 + pc.lightPositions[i].w * dot(toLight, toLight));
        toLight = normalize(toLight);
    }
    return unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * max(dot(normal, toLight), 0.0);
}

// The object's three lights that the pixel does not see: subtracted from the Classic light.
// An object light casts only if the area's light it came from has the shadow flag (MdlLight::shadow,
// the module author's choice). Fill lights are often placed inside rock or under the floor: tracing
// them would darken every creature in the area.
bool objectLightCasts(int i)
{
    return pc.lightPositions[i].w >= 0.0 && castingLight(pc.lightPositions[i].xyz) >= 0;
}

vec3 blockedObjectLight(vec3 normal, vec3 origin)
{
    vec3 blocked = vec3(0.0);
    if (!shadowsOn()) {
        return blocked;
    }
    for (int i = 0; i < 3; ++i) {
        if (pc.lightColours[i] == 0u || !objectLightCasts(i)) {
            continue;
        }
        vec3 toLight;
        vec3 share = lightShare(i, normal, toLight);
        if (max(share.r, max(share.g, share.b)) < 0.004) {
            continue;
        }
        vec3 lightPos = pc.lightPositions[i].w >= 0.0 ? pc.lightPositions[i].xyz : origin + pc.lightPositions[i].xyz * 1000.0;
        blocked += share * (1.0 - lightVisibility(lightPos, origin, false, castingLight(pc.lightPositions[i].xyz)));
    }
    return blocked;
}

// A lightmapped surface: the area's shadow-casting lights that a creature or object blocks.
vec3 blockedAreaLight(vec3 normal, vec3 origin)
{
    vec3 blocked = vec3(0.0);
    if (!shadowsOn()) {
        return blocked;
    }
    int count = rtFrameLightCount();
    for (int i = 0; i < count; ++i) {
        if (rtFrame.lightColour[i].w < 0.5) {
            continue;
        }
        vec3 toLight = rtFrame.lightPos[i].xyz - vWorld;
        float attenuation = 1.0 / (1.0 + rtFrame.lightPos[i].w * dot(toLight, toLight));
        vec3 share = rtFrame.lightColour[i].rgb * attenuation * max(dot(normal, normalize(toLight)), 0.0);
        if (max(share.r, max(share.g, share.b)) < 0.01) {
            continue;
        }
        blocked += share * (1.0 - lightVisibility(rtFrame.lightPos[i].xyz, origin, true, i));
    }
    return blocked * rtFrame.tuning.x;
}

void main()
{
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w);
#ifdef NATURE
    texel.a = natureGrassAlpha(texel.a, vTexCoord * pc.uv.xy + pc.uv.zw); // hook 0: smooth cutout of near blades
#endif
    if (pc.params.x >= 0.0 && texel.a <= pc.params.x) {
        // SPIR-V 1.6: demoted to a helper, which runs on so its quad's derivatives below stay defined.
        discard;
    }
#ifdef NATURE
    texel.rgb = natureGrassTexel(texel.rgb, vTexCoord * pc.uv.xy + pc.uv.zw); // hook 1: grass ground and roots
#endif
    if (pc.params.w > 3.5) {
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
    gGeoNormal = geometricNormal();
    vec3 origin = vWorld + gGeoNormal * max(length(vWorld - pc.eye.xyz) * 0.002, 0.02);
#ifdef RM_TRACED
    gTraced = layerSurfaceHere(texelFetch(tracedDepth, tracedPixel(), 0).r);
#endif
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
            t -= normal * dot(normal, t);
            b -= normal * dot(normal, b);
            if (dot(t, t) > 0.0 && dot(b, b) > 0.0) {
                normal = normalize(normalize(t) * mapNormal.x + normalize(b) * mapNormal.y + normal * mapNormal.z);
            }
        }
    }
    vec3 color;
    vec3 litTerm = vec3(1.0);
    float alpha = texel.a * vTint.a;
    if (pc.params.w > 2.5) {
        color = texel.rgb;
        alpha = texel.a;
    } else if (pc.params.w > 0.5) {
        litTerm = vTint.rgb;
        color = texel.rgb * vTint.rgb;
    } else if (pc.params.y < 0.5 && pc.lightColours[3] == 0u) {
        // Classic lights these per vertex; the share a ray finds blocked comes off per pixel.
        litTerm = max(vLit - blockedObjectLight(normal, origin), vec3(0.0));
        color = texel.rgb * litTerm;
    } else {
        vec3 light;
        vec3 specular = vec3(0.0);
        if (pc.params.y > 0.5) {
            light = texture(lightmapTexture, vTexCoord1).rgb;
            light = max(light - blockedAreaLight(normal, origin), light * (1.0 - rtFrame.tuning.x));
        } else {
            light = pc.ambient.rgb;
            float bumpSpecular = float((pc.lightColours[3] >> 20u) & 255u) / 255.0;
            for (int i = 0; i < 3; ++i) {
                vec3 toLight;
                vec3 share = lightShare(i, normal, toLight);
                float visible = 1.0;
                if (shadowsOn() && pc.lightColours[i] != 0u && max(share.r, max(share.g, share.b)) >= 0.004
                    && objectLightCasts(i)) {
                    vec3 lightPos = pc.lightPositions[i].w >= 0.0 ? pc.lightPositions[i].xyz : origin + pc.lightPositions[i].xyz * 1000.0;
                    visible = lightVisibility(lightPos, origin, false, castingLight(pc.lightPositions[i].xyz));
                }
                light += share * visible;
                if (bumpSpecular > 0.0) {
                    float attenuation = 1.0;
                    if (pc.lightPositions[i].w >= 0.0) {
                        vec3 d = pc.lightPositions[i].xyz - vWorld;
                        attenuation = 1.0 / (1.0 + pc.lightPositions[i].w * dot(d, d));
                    }
                    float nh = max(dot(normal, normalize(toLight + normalize(pc.eye.xyz - vWorld))), 0.0);
                    specular += unpackUnorm4x8(pc.lightColours[i]).rgb * 4.0 * attenuation * bumpSpecular * pow(nh, 8.0) * visible;
                }
            }
        }
        litTerm = min(light + vTint.rgb, vec3(1.0));
        color = texel.rgb * litTerm + specular * (1.0 - texel.a);
#ifdef NATURE
        // Hook 2: the sun through the foliage, by the share of light the bake (less the traced shadows) gives here.
        color += natureTranslucency(vWorld, normal, texel.rgb, clamp(dot(litTerm, vec3(0.299, 0.587, 0.114)) * 1.5, 0.0, 1.0));
#endif
    }
#ifdef RM_TRACED
    // Ray-traced reflections by material (rt_specular.glsl): the reflectance at this view.
    bool reflections = (rtFrame.frame.x & kFeatureReflections) != 0u;
    bool materialKnown = false;
    vec3 specular = vec3(0.0);
    if (reflections) {
        float cosView = dot(normal, normalize(pc.eye.xyz - vWorld));
        float mapRoughness = texture(pbrSurface, vTexCoord * pc.uv.xy + pc.uv.zw, frame.frameParams.w).r;
        specular = drawSpecular(uint(max(pc.motion.w, 0.0)), texel.rgb, texel.a, cosView, mapRoughness, materialKnown);
    }
#ifdef NATURE
    if (vNature.x > 2.5) {
        specular = vec3(0.0); // hook 3: a grass blade is matte (its ground normal at a grazing view would mirror)
    }
#endif
#endif
    if (pc.params.z > 0.5) {
        vec3 r = reflect(normalize(vWorld - pc.eye.xyz), normal);
        vec2 ll = vec2(atan(r.y, r.x) / 6.2831853 + 0.5, acos(clamp(r.z, -1.0, 1.0)) / 3.14159265);
        vec3 env = texture(envTexture, ll).rgb;
#ifdef RM_TRACED
        if (reflections && layerSurfaceHere(texelFetch(mirrorDepth, tracedPixel(), 0).r)) {
            // The mirror layer's rays (layer 1) replace the environment map by the fraction that met the area; past
            // the longest traced ray, or where the surface reflects too little to trace, the map stays.
            vec4 traced = texelFetch(tracedReflection, ivec2(gl_FragCoord.xy), 0);
            if (reflectionLayer(traced) == 1) {
                env = traced.rgb + env * (1.0 - reflectionHit(traced));
            }
        }
        bool composed = false;
        if (reflections && materialKnown) {
            composed = true;
            // The reflection at the material's Fresnel weight instead of retail's fixed one; the surface's own
            // colour gives up what it reflects (metal most: its F0 is its albedo).
            float reflected = maxComponent(specular);
            if (pc.params.z > 1.5) {
                // Water (retail: the map alone at wateralpha): faint looking down, a mirror at grazing angles.
                float retail = vTint.a * (pc.params.z - 2.0);
                color = env;
                alpha = clamp(retail * 0.35 + reflected * (1.0 - retail * 0.35), 0.0, 1.0);
            } else {
                color = color * (1.0 - reflected) + env * specular;
                alpha = vTint.a;
            }
        }
#else
        const bool composed = false;
#endif
        if (composed) {
            // Laid on above, by the material.
        } else if (pc.params.z > 1.5) {
            color = env;
            alpha = vTint.a * (pc.params.z - 2.0);
        } else {
            color = pc.params.y > 0.5 || pc.lightColours[3] != 0u ? color + env * (1.0 - texel.a) : mix(env * (pc.params.z > 1.1 ? vec3(1.0) : litTerm), color, texel.a);
            alpha = vTint.a;
        }
    }
#ifdef RM_TRACED
    if (reflections && materialKnown && pc.params.z <= 0.5 && gTraced) {
        // A surface without an environment map that its material makes reflect: the G-buffer surface's ray
        // (layer 2; a miss reflects nothing) added at the Fresnel weight, the surface's own colour giving up as much.
        vec4 traced = texelFetch(tracedReflection, ivec2(gl_FragCoord.xy), 0);
        if (reflectionLayer(traced) == 2) {
            float reflected = maxComponent(specular);
            if (pc.motion.y > 0.5 && pc.motion.y < 1.5) {
                // Alpha blended (a pane): the reflection is not see-through, so it raises the cover.
                float cover = alpha + (1.0 - alpha) * reflected;
                color = (color * alpha * (1.0 - reflected) + traced.rgb * specular) / max(cover, 1e-4);
                alpha = cover;
            } else {
                color = color * (1.0 - reflected) + traced.rgb * specular;
            }
        }
    }
#endif
    if (pc.params.w > 1.5 && pc.params.w < 2.5) {
        alpha = 1.0;
    }
    // Remaster emission (surface_material.glsl, docs/remaster/materials.md "Emission"): a light, sign or screen
    // adds its own light in linear HDR, above SDR white, so bloom, the tone map and FSR see it glow. Opaque and
    // alpha-blended batches (an additive one adds its light already), not the force shell.
    if (pc.params.w < 2.5 && pc.motion.y < 1.5 && pc.motion.w >= 0.0) {
        vec3 emitted = surfaceEmission(drawSurface(), texel.rgb);
        if (max(emitted.r, max(emitted.g, emitted.b)) > 0.0) {
            color = pow(pow(max(color, vec3(0.0)), vec3(2.2)) + emitted, vec3(1.0 / 2.2));
        }
    }
    if (pc.fogColor.w > 0.5) {
        float fog = clamp((length(vWorld - pc.eye.xyz) - pc.eye.w) / max(pc.ambient.w - pc.eye.w, 1.0), 0.0, 1.0);
        color = mix(color, pc.fogColor.rgb, fog);
    }
    fragColor = vec4(color, alpha);
#ifdef REMASTER
    writeRemasterTargets(fragColor);
#endif
}
