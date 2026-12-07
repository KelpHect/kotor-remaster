// Ray-traced reflections per surface material (docs/remaster/raytracing.md "Reflections"): how strongly and
// how sharply a surface reflects, from its surface material record (surface_material.glsl) and retail's
// environment-map weight. rt_reflections.comp uses it to pick and aim the ray, scene_rt.frag RM_TRACED to
// lay the result on the surface. Include after surface_material.glsl.

#ifndef RT_SPECULAR_GLSL
#define RT_SPECULAR_GLSL

// Below this reflectance (the largest channel, at the pixel's view angle) no ray is traced.
const float kSpecularNegligible = 0.03;
// Below this roughness the ray is the mirror direction; above it a GGX sample.
const float kSpecularSharp = 0.1;
// The GGX lobe is sampled at most this rough: one ray per pixel through a wider lobe is noise.
const float kSpecularSampleRoughness = 0.6;

struct SurfaceSpecular {
    vec3 f0;          // reflectance at normal incidence (albedo for metal)
    float roughness;  // perceptual
    float strength;   // the class's scale on the Fresnel term (1 for mirrors, small for matte surfaces)
};

// The class's strength. Metal, water and glass reflect fully; a polished floor clearly but weaker; matte
// surfaces only a faint sheen; the sky never.
float surfaceClassStrength(uint kind)
{
    if (kind == kSurfMetal || kind == kSurfWater || kind == kSurfGlass) {
        return 1.0;
    }
    if (kind == kSurfPolished) {
        return 0.6;
    }
    if (kind == kSurfSky || kind == kSurfEmissive) {
        return 0.0;
    }
    return 0.3; // stone, wood, fabric, skin, foliage, unknown
}

// `albedo`: the texel (metal tints by it); `texelAlpha`: the texel's alpha, retail's env mask (0046ff70: the
// env map at 1 - alpha). A retail env-masked texel reflects at that weight at most, so the artist's mask stays.
SurfaceSpecular surfaceSpecular(SurfaceMaterial m, vec3 albedo, float texelAlpha)
{
    SurfaceSpecular s;
    float metal = clamp(m.metalness, 0.0, 1.0);
    // Metal: F0 is the albedo's hue. KotOR's textures hold baked shading, so a dark texel is not a dark metal: the
    // strength runs 0.55 to 0.9 with the texel's brightness instead of the texel itself.
    vec3 tint = clamp(albedo, 0.0, 1.0);
    float peak = max(tint.r, max(tint.g, tint.b));
    vec3 metalF0 = tint / max(peak, 1e-3) * mix(0.55, 0.9, peak);
    s.f0 = mix(vec3(clamp(m.f0, 0.0, 1.0)), metalF0, metal);
    s.roughness = clamp(m.roughness, 0.0, 1.0);
    s.strength = surfaceClassStrength(m.kind);
    bool retailShiny = (m.flags & (kSurfEnvMasked | kSurfEnvOnly)) != 0u;
    if ((m.flags & kSurfEnvMasked) != 0u) {
        float retail = clamp(1.0 - texelAlpha, 0.0, 1.0);
        s.strength *= retail;
        // A retail-shiny dielectric (a polished floor, a helmet's visor) keeps some of the reflection retail
        // showed head-on: its F0 rises with the env weight, up to 0.15.
        if (m.kind != kSurfWater && m.kind != kSurfGlass) {
            s.f0 = max(s.f0, vec3(0.15 * retail * (1.0 - metal)));
        }
    }
    if (m.kind == kSurfMetal && !retailShiny) {
        // Metal retail drew without an environment map (the Endar Spire's walls): brushed, a sheen, not a mirror;
        // weak, so the retail colour (which the reflection takes its share from) mostly stays.
        s.strength *= 0.25;
        s.roughness = max(s.roughness, 0.4);
    }
    // A rough surface reflects nothing a ray can show (lane blacks): the class strength's faint sheen on stone, wood,
    // skin, cloth and paint, through Schlick's grazing term, read as every texture trying to reflect. Fade from
    // roughness 0.35 to nothing at kSpecularSampleRoughness.
    s.strength *= 1.0 - smoothstep(0.35, kSpecularSampleRoughness, s.roughness);
    return s;
}

// Schlick's Fresnel with the roughness-limited grazing term (Lagarde 2014): a rough surface never turns
// into a mirror at grazing angles. Times the class strength.
vec3 specularWeight(SurfaceSpecular s, float cosView)
{
    float c = clamp(cosView, 0.0, 1.0);
    float k = pow(1.0 - c, 5.0);
    vec3 grazing = max(vec3(1.0 - s.roughness), s.f0);
    return (s.f0 + (grazing - s.f0) * k) * s.strength;
}

float maxComponent(vec3 v) { return max(v.r, max(v.g, v.b)); }

#endif
