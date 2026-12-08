// Remaster relight mode (lane relight, docs/remaster/relight.md): the world lit live instead of by its lightmaps.
// Included by scene.frag when RELIGHT is defined (scene_relight.frag); set 5 is render/VulkanRelight.cpp's.
//
// Light: the key light (the sun, or the moon at night) through cascaded shadow maps with PCSS soft shadows, a sky /
// ground hemisphere, and the scene file's and the area's point and spot lights. Material: the texel as albedo, a GGX
// lobe with the material's roughness and metalness. All in linear light, in units where a white Lambert surface
// facing a light reflects its radiance (the 1 / pi folded in); scene.frag encodes the result with the target's 2.2.

const int kRelightLights = 32;
const int kRelightCascades = 3;
const int kRelightEmitters = 128; // VulkanScene::kRelightEmitters
const int kRelightSandSlot = 255; // VulkanScene::kRelightSandSlot: the emitter slot that marks a relight sand texture

layout(set = 5, binding = 0, std140) uniform RelightFrame {
    mat4 cascadeViewProj[4]; // world -> shadow clip (xy -1..1, depth 0..1)
    vec4 cascadeSplit;       // view distance where each cascade ends; w: where the shadows end
    vec4 cascadeTexel;       // metres per texel of each cascade; w: 2^-exposure of the scene file (object fill)
    vec4 cascadeDepth;       // metres per unit of shadow depth, per cascade; w: the key light's size (tan)
    vec4 keyDirection;       // xyz toward the key light, w: 1 when it lights
    vec4 keyRadiance;        // rgb, w: 1 with shadows
    vec4 skyRadiance;        // rgb from above, w: the lightmap's share (lightmap_ao)
    vec4 groundRadiance;     // rgb from below, w: specular scale
    vec4 eye;                // xyz, w: light count
    vec4 params;             // x: 1 / shadow map size, y: debug view, z: frame index, w: shadow strength
    vec4 lightPosition[kRelightLights]; // xyz, w: radius (metres)
    vec4 lightColour[kRelightLights];   // rgb linear, w: 1 spot
    vec4 lightSpot[kRelightLights];     // xyz the direction a spot points, w: cos of the outer cone (a point: its size)
    vec4 lightCone[kRelightLights];     // x: cos of the inner cone
    vec4 gi;                 // x: 1 when the ray-traced GI is bound (bindings 3, 4), y: its strength, z lightmap_tint
    // Glowing batches (VulkanScene::updateLampGlow; slot = the emitter in motion.w - 1): x strength now (a lamp's
    // level applied), y luminance threshold, z 1 = only saturated texels (surface_material.glsl surfaceEmissionMask).
    vec4 emitters[kRelightEmitters];
    // Lane worlds (relight.second_sun, VulkanRelight::FrameBlock): toward the second sun (w 1 when it lights), its
    // radiance (w metres per texel of its shadow map: layer kRelightCascades, transform cascadeViewProj[3]), x metres
    // per unit of that map's depth, y the view distance it covers, z the light's size (PCF width).
    vec4 key2Direction;
    vec4 key2Radiance;
    vec4 key2Shadow;
    // Lane worlds (relight.sand): x back-scatter, y glint brightness, z glint density, w 1 when any texture is sand.
    vec4 sand;
} rl;
layout(set = 5, binding = 1) uniform sampler2DArrayShadow relightShadow;
layout(set = 5, binding = 2) uniform sampler2DArray relightShadowDepth;
// The ray-traced GI of this frame (rt_gi.comp, denoised: the light arriving, irradiance / pi, linear) and the depth
// of the G-buffer it was traced from (VulkanRelight::attachGi). Bound to placeholders while rl.gi.x is 0.
layout(set = 5, binding = 3) uniform sampler2D relightGi;
layout(set = 5, binding = 4) uniform sampler2D relightGiDepth;

const float kRelightPi = 3.14159265;

// Lane pbr (docs/remaster/pbr.md): the material maps' terms at this fragment, set by scene.frag before relightShade.
// Their defaults leave the shading as without maps.
float gRelightAo = 1.0;               // the texture's ambient occlusion: the sky / ground hemisphere and the GI
float gRelightCavity = 1.0;           // its cavity: the specular lobes (no shine inside cracks)
float gRelightKeyShadow = 1.0;        // the parallax self-shadow toward the key light
vec3 gRelightShadowNormal = vec3(0.0); // the surface's own normal for the shadow lookup (0: the shading normal)
// Lane worlds (relight.sand): 1 on a sand texture (scene.frag: emitter slot kRelightSandSlot), and the pixel's
// footprint on the surface in metres (the grain glints' cell size never drops below it).
float gRelightSand = 0.0;
float gRelightFootprint = 0.01;
const vec2 kPoisson[16] = vec2[16](vec2(-0.94201624, -0.39906216), vec2(0.94558609, -0.76890725), vec2(-0.09418410, -0.92938870),
                                   vec2(0.34495938, 0.29387760), vec2(-0.91588581, 0.45771432), vec2(-0.81544232, -0.87912464),
                                   vec2(-0.38277543, 0.27676845), vec2(0.97484398, 0.75648379), vec2(0.44323325, -0.97511554),
                                   vec2(0.53742981, -0.47373420), vec2(-0.26496911, -0.41893023), vec2(0.79197514, 0.19090188),
                                   vec2(-0.24188840, 0.99706507), vec2(-0.81409955, 0.91437590), vec2(0.19984126, 0.78641367),
                                   vec2(0.14383161, -0.14100790));

float relightNoise(vec2 pixel)
{
    return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}

// The key light's visibility at a surface: the cascade that holds it, a blocker search, then a filter as wide as
// the penumbra the blockers' distance makes (PCSS: hard at contact, softer further from the caster).
float relightShadowAt(vec3 world, vec3 normal, float nl, vec2 pixel)
{
    if (rl.keyRadiance.w < 0.5) {
        return 1.0;
    }
    float distanceToEye = length(world - rl.eye.xyz);
    if (distanceToEye >= rl.cascadeSplit.w) {
        return 1.0;
    }
    int cascade = distanceToEye < rl.cascadeSplit.x ? 0 : distanceToEye < rl.cascadeSplit.y ? 1
                                                                                            : 2;
    float texel = rl.cascadeTexel[cascade];
    float depthMetres = rl.cascadeDepth[cascade];
    // Normal offset (more at grazing light) plus a step toward the light: no acne, no peter-panning at contact.
    vec3 offset = normal * texel * (1.0 + 1.5 * (1.0 - nl)) + rl.keyDirection.xyz * texel * 0.5;
    vec4 s = rl.cascadeViewProj[cascade] * vec4(world + offset, 1.0);
    vec2 uv = s.xy * 0.5 + 0.5;
    float z = s.z;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0))) || z >= 1.0) {
        return 1.0;
    }
    float bias = 0.5 * texel / depthMetres;
    float angle = 6.2831853 * relightNoise(pixel);
    mat2 spin = mat2(cos(angle), sin(angle), -sin(angle), cos(angle));
    float metresToUv = rl.params.x / texel; // one texel in uv is params.x
    float lightSize = rl.cascadeDepth.w;

    // Blockers within the cone a 6 m tall caster could shadow this point from.
    float searchUv = clamp(lightSize * 6.0 * metresToUv, 2.0 * rl.params.x, 24.0 * rl.params.x);
    float blockers = 0.0;
    float blockerDepth = 0.0;
    for (int i = 0; i < 16; i += 2) {
        float d = textureLod(relightShadowDepth, vec3(uv + spin * kPoisson[i] * searchUv, float(cascade)), 0.0).r;
        if (d < z - bias) {
            blockers += 1.0;
            blockerDepth += d;
        }
    }
    if (blockers < 0.5) {
        return 1.0;
    }
    float gap = max(z - blockerDepth / blockers, 0.0) * depthMetres;
    float penumbraUv = clamp(lightSize * gap * metresToUv, 1.2 * rl.params.x, 24.0 * rl.params.x);
    float lit = 0.0;
    for (int i = 0; i < 16; ++i) {
        lit += texture(relightShadow, vec4(uv + spin * kPoisson[i] * penumbraUv, float(cascade), z - bias));
    }
    return mix(1.0, lit / 16.0, rl.params.w);
}

// Lane worlds: the second sun's visibility (relight.second_sun) from its own map (layer kRelightCascades), a fixed
// soft PCF; past the map's reach it fades to `far` (the key light's visibility there: the suns stand close).
float relightKey2ShadowAt(vec3 world, vec3 normal, float nl, vec2 pixel, float far)
{
    vec3 l = rl.key2Direction.xyz;
    float distanceToEye = length(world - rl.eye.xyz);
    float fade = smoothstep(0.8 * rl.key2Shadow.y, rl.key2Shadow.y, distanceToEye);
    if (fade >= 1.0) {
        return far;
    }
    float texel = rl.key2Radiance.w;
    vec3 offset = normal * texel * (1.0 + 1.5 * (1.0 - nl)) + l * texel * 0.5;
    vec4 s = rl.cascadeViewProj[kRelightCascades] * vec4(world + offset, 1.0);
    vec2 uv = s.xy * 0.5 + 0.5;
    float z = s.z;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThan(uv, vec2(1.0))) || z >= 1.0) {
        return far;
    }
    float bias = 0.5 * texel / rl.key2Shadow.x;
    float angle = 6.2831853 * relightNoise(pixel + vec2(17.0, 5.0));
    mat2 spin = mat2(cos(angle), sin(angle), -sin(angle), cos(angle));
    // A penumbra as a 2 m tall caster's, at least a texel and a fifth.
    float penumbraUv = clamp(rl.key2Shadow.z * 2.0 * rl.params.x / texel, 1.2 * rl.params.x, 6.0 * rl.params.x);
    float lit = 0.0;
    for (int i = 0; i < 16; i += 2) {
        lit += texture(relightShadow, vec4(uv + spin * kPoisson[i] * penumbraUv, float(kRelightCascades), z - bias));
    }
    return mix(mix(1.0, lit / 8.0, rl.params.w), far, fade);
}

// Lane worlds (relight.sand): wind-sorted sand is a rough, porous diffuser: Oren-Nayar (sigma 0.5) flattens the
// shading toward the light like a dusty surface rather than a plastic Lambert one, and a back-scatter (opposition)
// lobe brightens it as the sun comes to stand behind the eye (shadow hiding between the grains). 1 off sand.
float relightSandDiffuse(vec3 n, vec3 v, vec3 l, float nl, float nv)
{
    if (gRelightSand < 0.5) {
        return 1.0;
    }
    const float s2 = 0.25;
    const float a = 1.0 - 0.5 * s2 / (s2 + 0.33);
    const float b = 0.45 * s2 / (s2 + 0.09);
    vec3 vp = v - n * nv;
    vec3 lp = l - n * nl;
    float cosPhi = dot(vp, lp) * inversesqrt(max(dot(vp, vp) * dot(lp, lp), 1e-8));
    float sinAlpha = sqrt(max(1.0 - min(nl, nv) * min(nl, nv), 0.0));
    float tanBeta = sqrt(max(1.0 - max(nl, nv) * max(nl, nv), 0.0)) / max(max(nl, nv), 1e-3);
    float orenNayar = a + b * max(cosPhi, 0.0) * sinAlpha * tanBeta;
    float back = pow(max(dot(v, l), 0.0), 4.0);
    return orenNayar * (1.0 + rl.sand.x * back);
}

float relightHash(vec2 p)
{
    vec3 q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

// Lane worlds (relight.sand): sparse glints of quartz grains, each cell of the sand (never finer than the pixel's
// footprint) holding one facet tilted at random; it flashes where its facet mirrors the light `l` into the eye.
// World-anchored, so the glints stay on the sand and twinkle as the eye moves. Close range only (full to 4 m, gone
// by 10 m): further out a lone grain glint read as a fleck of white paint on the dune (tat_m18aa).
// Returns the glint's share of the light's radiance (Fresnel applied).
float relightSandGlint(vec3 world, vec3 n, vec3 v, vec3 l)
{
    if (gRelightSand < 0.5 || rl.sand.y <= 0.0) {
        return 0.0;
    }
    float distanceToEye = length(world - rl.eye.xyz);
    float fade = 1.0 - smoothstep(4.0, 10.0, distanceToEye);
    if (fade <= 0.0) {
        return 0.0;
    }
    // Cells on the surface's plane (sand lies near flat: the world xy, else the tangent axes).
    vec3 t = normalize(abs(n.z) < 0.9 ? cross(n, vec3(0.0, 0.0, 1.0)) : cross(n, vec3(1.0, 0.0, 0.0)));
    vec3 b = cross(n, t);
    float cell = max(0.004, gRelightFootprint * 1.2);
    cell = exp2(ceil(log2(cell))); // power of two steps: the grid does not swim as the distance changes
    vec2 p = vec2(dot(world, t), dot(world, b)) / cell;
    vec2 base = floor(p - 0.5); // the 2 x 2 cells nearest the fragment (a glint may reach over its cell's edge)
    float glint = 0.0;
    vec3 h = normalize(v + l);
    for (int k = 0; k < 4; ++k) {
        vec2 c = base + vec2(float(k & 1), float(k >> 1));
        float present = relightHash(c + 3.7);
        if (present > 0.08 * rl.sand.z) {
            continue;
        }
        // The grain's facet: within ~25 degrees of the surface normal.
        vec2 tilt = (vec2(relightHash(c + 11.1), relightHash(c + 29.3)) * 2.0 - 1.0) * 0.45;
        vec3 facet = normalize(n + t * tilt.x + b * tilt.y);
        float align = dot(facet, h);
        // Its centre inside the cell, a round footprint (no square glints).
        vec2 centre = c + vec2(relightHash(c + 5.9), relightHash(c + 7.3)) * 0.6 + 0.2;
        float disc = 1.0 - smoothstep(0.25, 0.6, length(p - centre));
        glint += smoothstep(0.9985, 0.99985, align) * disc;
    }
    float vh = clamp(dot(v, h), 0.0, 1.0);
    float fresnel = 0.045 + 0.955 * pow(1.0 - vh, 5.0);
    return glint * fresnel * rl.sand.y * fade * 12.0;
}

#ifdef NATURE
// Lane nature (nature_shade.glsl): the specular share of the surface being shaded; scene.frag sets 0 for a grass
// blade, so it takes no highlight or sky reflection. Without NATURE the specular is as the uniform says.
float gNatureSpecular = 1.0;
#define RELIGHT_SPECULAR (rl.groundRadiance.w * gNatureSpecular)
#else
#define RELIGHT_SPECULAR rl.groundRadiance.w
#endif
// A thin card (a leaf, a grass blade, a fence: a cutout texture drawn blended or alpha tested; scene.frag sets it per
// fragment, relightThinCard): lit from both sides, the far side's light passing through at kRelightThrough, and
// little specular. Leaf cards are dark textures facing every way; one-sided lighting left most of a bush black, and
// the sky's specular on the few facing ones read as cyan speckles (kas_m23aa at night).
float gRelightThin = 0.0;
const float kRelightThrough = 0.6;
const float kRelightThinSpecular = 0.2;

// GGX / Smith (height-correlated) / Schlick, times pi (the units above); with the diffuse lobe.
// `widen`: a sphere light's size over twice its distance (Karis 2013, "Real Shading in UE4"): the lobe widened to
// the light's apparent size and renormalised, so a light hugging a smooth surface reads as a soft highlight, not a
// blown point (tar_m02aa: the area's ceiling lights over metal panels at roughness 0.25).
vec3 relightBrdfSized(vec3 n, vec3 v, vec3 l, vec3 diffuse, vec3 f0, float roughness, float widen)
{
    vec3 h = normalize(v + l);
    float nl = max(dot(n, l), 0.0);
    float nv = max(dot(n, v), 1e-4);
    float nh = max(dot(n, h), 0.0);
    float vh = max(dot(v, h), 0.0);
    float a = roughness * roughness;
    float a2 = a * a;
    float wide = clamp(a + widen, a, 1.0);
    float wide2 = wide * wide;
    float dd = nh * nh * (wide2 - 1.0) + 1.0;
    float d = wide2 / (kRelightPi * dd * dd) * (a2 / wide2);
    float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
    float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
    float vis = 0.5 / max(gv + gl, 1e-5);
    vec3 f = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    float specularScale = mix(1.0, kRelightThinSpecular, gRelightThin);
    return (diffuse * (1.0 - f) * relightSandDiffuse(n, v, l, nl, nv) + kRelightPi * d * vis * f * RELIGHT_SPECULAR * specularScale * gRelightCavity) * nl;
}

vec3 relightBrdf(vec3 n, vec3 v, vec3 l, vec3 diffuse, vec3 f0, float roughness)
{
    return relightBrdfSized(n, v, l, diffuse, f0, roughness, 0.0);
}

// A thin card's side toward `l`: the lit side as it is, the far side flipped and dimmed to the light passing through.
// Returns the normal to shade with and the weight (1 lit side, kRelightThrough through the card, 0 not lit).
vec3 relightThinNormal(vec3 n, vec3 l, out float weight)
{
    weight = 1.0;
    if (gRelightThin > 0.5 && dot(n, l) <= 0.0) {
        weight = kRelightThrough;
        return -n;
    }
    return n;
}

struct RelightResult {
    vec3 radiance;   // light leaving the surface (linear)
    vec3 irradiance; // the light falling on it (for retail's environment map mix)
};

// The ray-traced indirect light at this fragment (rgb, w = 1), or w = 0 where there is none: no GI this frame, or
// the G-buffer holds another surface at the pixel (one behind a blended surface).
vec4 relightIndirect(vec4 fragCoord)
{
    if (rl.gi.x < 0.5) {
        return vec4(0.0);
    }
    ivec2 pixel = ivec2(fragCoord.xy);
    float depth = texelFetch(relightGiDepth, pixel, 0).r;
    if (depth >= 1.0 || abs(depth - fragCoord.z) > 2e-5) {
        return vec4(0.0);
    }
    return vec4(max(texelFetch(relightGi, pixel, 0).rgb, vec3(0.0)) * rl.gi.y, 1.0);
}

// `indirect` (relightIndirect): where w is 1, the traced bounce replaces the sky hemisphere (the rays see the sky
// where it is open, and walls where it is not), for the diffuse lobe and, as the light a rough surface reflects, for
// the specular one. The kept lightmap occlusion dims it as it dims the hemisphere: one denoised ray per pixel
// cannot see a crevice, a corner or the space under a ledge, which the lightmap baked at texel scale.
RelightResult relightShade(vec3 world, vec3 normal, vec3 albedo, float occlusion, float roughness, float metalness, vec2 pixel,
                           vec4 indirect)
{
    vec3 v = normalize(rl.eye.xyz - world);
    vec3 n = normal;
    vec3 diffuse = albedo * (1.0 - metalness);
    vec3 f0 = mix(vec3(0.04), albedo, metalness);
    RelightResult result;
    result.radiance = vec3(0.0);
    result.irradiance = vec3(0.0);

    // Key light.
    float keyShadow = 1.0; // its visibility here (the second sun's past its own map)
    if (rl.keyDirection.w > 0.5) {
        vec3 l = rl.keyDirection.xyz;
        float through;
        vec3 side = relightThinNormal(n, l, through);
        float nl = dot(side, l);
        if (nl > 0.0) {
            vec3 geometric = dot(gRelightShadowNormal, gRelightShadowNormal) > 0.5 ? gRelightShadowNormal : side;
            if (gRelightThin > 0.5 && dot(geometric, l) <= 0.0) {
                geometric = -geometric;
            }
            float shadow = relightShadowAt(world, geometric, max(dot(geometric, l), 0.0), pixel) * through * gRelightKeyShadow;
            if (dot(gRelightShadowNormal, gRelightShadowNormal) > 0.5) {
                // A face turned away from the light stays dark: the map's bumps may not catch light it cannot see
                // (lit speckles on a shadowed wall).
                shadow *= smoothstep(0.0, 0.2, dot(geometric, l));
            }
            result.radiance += relightBrdf(side, v, l, diffuse, f0, roughness) * rl.keyRadiance.rgb * shadow;
            result.irradiance += rl.keyRadiance.rgb * nl * shadow;
            result.radiance += relightSandGlint(world, geometric, v, l) * rl.keyRadiance.rgb * shadow;
            keyShadow = shadow;
        }
    }

    // Lane worlds (relight.second_sun): the second sun, as the key light with its own shadow map.
    if (rl.key2Direction.w > 0.5) {
        vec3 l = rl.key2Direction.xyz;
        float through;
        vec3 side = relightThinNormal(n, l, through);
        float nl = dot(side, l);
        if (nl > 0.0) {
            vec3 geometric = dot(gRelightShadowNormal, gRelightShadowNormal) > 0.5 ? gRelightShadowNormal : side;
            if (gRelightThin > 0.5 && dot(geometric, l) <= 0.0) {
                geometric = -geometric;
            }
            float shadow = relightKey2ShadowAt(world, geometric, max(dot(geometric, l), 0.0), pixel, keyShadow) * through;
            if (dot(gRelightShadowNormal, gRelightShadowNormal) > 0.5) {
                shadow *= smoothstep(0.0, 0.2, dot(geometric, l));
            }
            result.radiance += relightBrdf(side, v, l, diffuse, f0, roughness) * rl.key2Radiance.rgb * shadow;
            result.irradiance += rl.key2Radiance.rgb * nl * shadow;
            result.radiance += relightSandGlint(world, geometric, v, l) * rl.key2Radiance.rgb * shadow;
        }
    }

    // Sky and ground: the hemisphere above and below the normal, dimmed by the kept lightmap occlusion.
    vec3 hemisphere = mix(rl.groundRadiance.rgb, rl.skyRadiance.rgb, n.z * 0.5 + 0.5) * occlusion;
    if (gRelightThin > 0.5) {
        // Both faces take the hemisphere they see, the far one through the card.
        vec3 back = mix(rl.groundRadiance.rgb, rl.skyRadiance.rgb, -n.z * 0.5 + 0.5) * occlusion;
        hemisphere += back * kRelightThrough;
    }
    vec3 r = reflect(-v, n);
    vec3 reflected = mix(rl.groundRadiance.rgb, rl.skyRadiance.rgb, smoothstep(-0.2, 0.2, r.z)) * occlusion;
    float nv = max(dot(n, v), 0.0);
    vec3 fresnel = (f0 + (max(vec3(1.0 - roughness), f0) - f0) * pow(1.0 - nv, 5.0)) * mix(1.0, kRelightThinSpecular, gRelightThin);
    if (indirect.w > 0.5) {
        vec3 bounce = indirect.rgb * occlusion * gRelightAo;
        result.radiance += (diffuse + fresnel * RELIGHT_SPECULAR * gRelightCavity) * bounce;
        result.irradiance += bounce;
    } else {
        result.radiance += diffuse * hemisphere * gRelightAo
            + reflected * fresnel * (1.0 - roughness) * RELIGHT_SPECULAR * gRelightAo * gRelightCavity;
        result.irradiance += hemisphere * gRelightAo;
    }

    // Point and spot lights: a smooth window to the radius, the spot's cone.
    int count = int(rl.eye.w);
    for (int i = 0; i < min(count, kRelightLights); ++i) {
        vec3 toLight = rl.lightPosition[i].xyz - world;
        float radius = rl.lightPosition[i].w;
        float d2 = dot(toLight, toLight);
        if (d2 >= radius * radius) {
            continue;
        }
        vec3 l = toLight * inversesqrt(max(d2, 1e-6));
        float through;
        vec3 side = relightThinNormal(n, l, through);
        float nl = dot(side, l);
        if (nl <= 0.0) {
            continue;
        }
        float x = d2 / (radius * radius);
        float falloff = (1.0 - x) * (1.0 - x) / (1.0 + 4.0 * x);
        float widen = 0.0;
        if (rl.lightColour[i].w > 0.5) {
            falloff *= smoothstep(rl.lightSpot[i].w, rl.lightCone[i].x, dot(-l, rl.lightSpot[i].xyz));
        } else {
            // A point light's source size (lightSpot.w, metres; the area's own lights): a soft near field and a
            // highlight as wide as the light looks.
            float size = rl.lightSpot[i].w;
            falloff *= d2 / (d2 + size * size);
            widen = size * 0.5 * inversesqrt(max(d2, 1e-6));
        }
        vec3 c = rl.lightColour[i].rgb * falloff * through;
        result.radiance += relightBrdfSized(side, v, l, diffuse, f0, roughness, widen) * c;
        result.irradiance += c * nl;
    }
    return result;
}

// A vehicle's windscreen (lane saber, docs/remaster/relight.md "Glass"; VulkanScene::relitGlass): retail paints its
// texture as a pale reflection (plc_spdrwin01: grey-white streaks) over a weak env map, so lit as an albedo it read as
// a milky slab by day and glowed white at night. Here it is glass: what lies behind it, seen through a teal tint and
// only dimly lit (the painted streaks kept faint, as grime), under a mirror of the sky and ground at the Fresnel
// weight (4 % face-on, all of it at grazing), detailed by the painted streaks, and a sharp glint of the key light (the
// sun, or the moon at night) where its shadow allows. Its own reflection: the scene's specular scale (often 0 on matte worlds) is for rough surfaces.
// `inside` is an emitter's strength: the cockpit's systems as a faint glow behind the glass. Linear light.
vec3 relightGlass(vec3 world, vec3 n, vec3 texel, vec3 irradiance, float inside, vec2 pixel)
{
    const vec3 kGlassTint = vec3(0.32, 0.50, 0.48);
    const float kGlassRoughness = 0.12;
    vec3 v = normalize(rl.eye.xyz - world);
    if (dot(n, v) < 0.0) {
        n = -n;
    }
    float nv = clamp(dot(n, v), 1e-3, 1.0);
    float fresnel = 0.04 + 0.96 * pow(1.0 - nv, 5.0);
    vec3 r = reflect(-v, n);
    // The sky: deeper toward the zenith, paler and brighter at the horizon, a haze around the key light (the sun's
    // aureole, the moon's halo); the ground below the horizon.
    float up = clamp(r.z, 0.0, 1.0);
    vec3 skyMean = rl.skyRadiance.rgb;
    vec3 horizon = mix(skyMean, vec3(dot(skyMean, vec3(0.2126, 0.7152, 0.0722))), 0.35) * 1.2;
    vec3 sky = mix(horizon, skyMean * 0.6, sqrt(up));
    if (rl.keyDirection.w > 0.5) {
        float toKey = max(dot(r, rl.keyDirection.xyz), 0.0);
        sky += rl.keyRadiance.rgb * (0.03 * pow(toKey, 8.0) + 0.12 * pow(toKey, 96.0));
    }
    // Retail's texture is a painted reflection (streaks of a sky and a frame): it stays as the reflection's detail.
    float painted = dot(texel, vec3(0.2126, 0.7152, 0.0722));
    vec3 reflected = mix(rl.groundRadiance.rgb, sky, smoothstep(-0.1, 0.12, r.z)) * fresnel * mix(0.5, 1.1, painted);
    if (rl.keyDirection.w > 0.5) {
        vec3 l = rl.keyDirection.xyz;
        float nl = dot(n, l);
        if (nl > 0.0) {
            vec3 hv = normalize(l + v);
            float nh = max(dot(n, hv), 0.0);
            float a2 = kGlassRoughness * kGlassRoughness * kGlassRoughness * kGlassRoughness;
            float q = nh * nh * (a2 - 1.0) + 1.0;
            float distribution = a2 / (kRelightPi * q * q);
            float fh = 0.04 + 0.96 * pow(1.0 - max(dot(hv, v), 0.0), 5.0);
            float shadow = relightShadowAt(world, n, nl, pixel);
            // A mirror of a small bright source: bright enough for the bloom, never a firefly the size of the sun.
            reflected += min(rl.keyRadiance.rgb * distribution * fh / (4.0 * nv), vec3(16.0)) * shadow;
        }
    }
    vec3 through = irradiance * (kGlassTint * 0.02 + pow(texel, vec3(2.2)) * 0.015) + kGlassTint * inside * 0.06;
    return through * (1.0 - fresnel) + reflected;
}

// Debug views (KOTOR_RELIGHT_DEBUG): 1 the key light's shadow, 2 the cascades, 3 the light without the albedo.
vec3 relightDebug(vec3 world, vec3 normal, RelightResult lit, vec2 pixel)
{
    int view = int(rl.params.y + 0.5);
    if (view == 1) {
        return vec3(relightShadowAt(world, normal, max(dot(normal, rl.keyDirection.xyz), 0.0), pixel));
    }
    if (view == 2) {
        float distanceToEye = length(world - rl.eye.xyz);
        return distanceToEye < rl.cascadeSplit.x ? vec3(1.0, 0.3, 0.3) : distanceToEye < rl.cascadeSplit.y ? vec3(0.3, 1.0, 0.3)
            : distanceToEye < rl.cascadeSplit.w                                                            ? vec3(0.3, 0.3, 1.0)
                                                                                                           : vec3(0.5);
    }
    return lit.irradiance * 0.5;
}
