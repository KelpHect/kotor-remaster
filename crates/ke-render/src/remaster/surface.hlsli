// What the shaders that draw the parts of models hand to each other.
#ifndef KE_REMASTER_SURFACE_HLSLI
#define KE_REMASTER_SURFACE_HLSLI

#include "remaster/pass.hlsli"
#include "scene/vertex.hlsli"

// The same as in classic/surface.hlsli, whose shader leaves out what the camera doesn't see.
struct Payload {
    uint part;
    uint meshlets[32];
};

// From this alpha on, a surface with holes hides what is behind it. Its edges, where alpha is lower, are mixed with that later,
// so they are smooth without anti-aliasing, and leaves that are smaller than a pixel don't vanish.
static const float FULL_COVER = 0.9;

struct SurfaceVertex {
    float4 position : SV_Position;
    float2 uv : UV;
    float2 lightmap_uv : LIGHTMAP_UV;
    float3 world : WORLD;
    float3 normal : NORMAL;
    // Where the point was in the clip space of the last frame, without z.
    float3 before : BEFORE;
    nointerpolation uint part : PART;
};

float4 sample_texture(uint image, uint filter, float2 uv, float4 without)
{
    if (image == NONE) {
        return without;
    }
    Texture2D<float4> texels = ResourceDescriptorHeap[NonUniformResourceIndex(image)];
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(filter)];
    return texels.Sample(how, uv);
}

// The light from all around on a pixel, as a white matte surface gives it back, and whether a lightmap says it. Lamps that
// shine on all sides of a thing belong to it.
float3 light_around(SurfaceVertex vertex, Part part, Material material, out bool is_lightmap)
{
    is_lightmap = material.lightmap != NONE;
    if (is_lightmap) {
        return to_light(sample_texture(material.lightmap, material.lightmap_sampler, vertex.lightmap_uv, 1).rgb);
    }
    const Lights lights = load_lights(part.lights);
    float3 stored = lights.ambient;
    for (uint i = 0; i < lights.count; ++i) {
        const float3 way = lights.lamps[i].position - vertex.world;
        stored += lights.lamps[i].is_ambient * lights.lamps[i].color / (1 + lights.lamps[i].quadratic * dot(way, way));
    }
    return to_light(saturate(stored * ((part.flags & PART_PLAIN) != 0 ? 1 : material.ambient)));
}

// What a surface mirrors in the original, on average: the smallest size of the picture of its surroundings.
float3 mean_environment(Material material, float3 normal)
{
    static const float SMALLEST = 16;
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(material.environment_sampler)];
    if ((material.flags & MATERIAL_BALL) != 0) {
        Texture2D<float4> ball = ResourceDescriptorHeap[NonUniformResourceIndex(material.environment)];
        return ball.SampleLevel(how, 0.5, SMALLEST).rgb;
    }
    TextureCubeArray<float4> cube = ResourceDescriptorHeap[NonUniformResourceIndex(material.environment)];
    return cube.SampleLevel(how, float4(normal, 0), SMALLEST).rgb;
}

// Makes the parts shiny that mirror something in the original: as much as alpha is below 1. On average they stay as bright as
// they are there. The textures were painted for that, and the pictures that they mirror are dark for the most part.
void add_shine(inout Surface surface, Look look, float4 texel, float3 around, bool is_lightmap)
{
    const float shiny = 1 - texel.a;
    surface.roughness = lerp(look.roughness, look.shiny_roughness, shiny);
    if (!is_lightmap) {
        // The texture lies over the picture.
        surface.albedo = to_light(lerp(around, texel.rgb, texel.a));
        surface.metalness = lerp(look.metalness, look.shiny_metalness, shiny);
        return;
    }
    // The picture is added to the texture, however dark it is there. So much of a room that is half lit is as bright.
    static const float HALF = 0.5;
    const float3 more = to_light(texel.rgb * HALF + around * shiny) - to_light(texel.rgb * HALF);
    const float mirrored = min(luminance(more) / to_light(HALF).r, 0.5);
    const float before = luminance(surface.albedo);
    surface.albedo = saturate(surface.albedo + mirrored);
    surface.metalness = (look.metalness * before + mirrored) / max(before + mirrored, 1e-4);
}

// What a pixel of a part is made of, and the light that it gives off by itself.
Surface surface_at(SurfaceVertex vertex, Material material, Look look, float4 texel, out float3 glow)
{
    // Some files have no direction for a surface; then its triangle says it.
    const float3 normal =
        dot(vertex.normal, vertex.normal) > 0 ? vertex.normal : cross(ddy(vertex.world), ddx(vertex.world));
    Surface surface;
    surface.albedo = saturate(to_light(texel.rgb));
    surface.occlusion = 1;
    surface.normal = normalize(normal);
    surface.roughness = look.roughness;
    surface.metalness = look.metalness;
    surface.mirrored = look.mirrored;
    surface.kind = look.kind & LOOK_KIND;
    surface.has_fog = (load_part(vertex.part).flags & PART_NO_FOG) == 0;
    // A lamp shines most where it is painted brightest.
    const float3 light = surface.albedo;
    const float high = max(light.r, max(light.g, light.b));
    const float low = min(light.r, min(light.g, light.b));
    float bright = look.glow * high * smoothstep(look.glow_from, look.glow_from + 0.15, luminance(texel.rgb));
    if ((look.kind & LOOK_GLOWS_IN_COLOR) != 0) {
        bright *= smoothstep(0.6, 0.85, (high - low) / max(high, 0.001));
    }
    glow = light * bright;
    if (material.environment != NONE) {
        const float3 around = mean_environment(material, surface.normal);
        add_shine(surface, look, texel, around, material.lightmap != NONE);
    }
    return surface;
}

// How much a pixel hides of what is behind it. Some textures are cut out where alpha falls below 0.35 (K1 0x0047af70); this
// makes that edge smooth.
float alpha_of(Material material, float4 texel)
{
    if (material.environment != NONE || material.bump != NONE) {
        return 1;
    }
    return (material.flags & MATERIAL_SOLID) != 0 ? saturate((texel.a - 0.35) * 2.5 + 0.5) : texel.a;
}

// The alpha of the games was painted for mixing colours as they are stored. This much gives nearly the same with light, where
// what is bright counts for more: exactly for black before anything, and for white before black.
float cover_of(float alpha, float3 stored)
{
    const float2 ends = pow(saturate(float2(1 - alpha, alpha)), 2.2);
    return lerp(1 - ends.x, ends.y, saturate(luminance(stored)));
}

// How much of its light a lamp gives. The light in the lightmaps came from the lamps of the area, so one that was off or dim
// when they were made is dark in its own lightmap.
float lamp_level(float3 around, bool is_lightmap) { return is_lightmap ? saturate(luminance(around) * 3 + 0.1) : 1; }

// The share of the light on a surface that its model replaces by its own colour at full brightness. The original shows
// nothing brighter than the texture, so the rest of the light only fills up what is missing.
float3 light_of_model(Part part, Material material, bool is_lightmap)
{
    return is_lightmap ? 0 : (material.flags & MATERIAL_DECAL) != 0 ? 1 : saturate(to_light(part.glow));
}

#endif
