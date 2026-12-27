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

// What the mask says about a surface whose texture moves over it or changes. The motion of the surface isn't that of its picture.
static const float CHANGING = 0.6;

struct SurfaceVertex {
    float4 position : SV_Position;
    float2 uv : UV;
    float2 lightmap_uv : LIGHTMAP_UV;
    float3 world : WORLD;
    float3 normal : NORMAL;
    // For bump maps: along V and against U.
    float3 along_v : ALONG_V;
    float3 against_u : AGAINST_U;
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
    return texels.SampleBias(how, uv, pass.view.mip_bias);
}

// The light that the game gives a thing without a lightmap, as in classic/light.hlsli: what it adds to `glow`, which the thing
// gives off, without what `light_of_lamps` adds.
float3 light_in_game(SurfaceVertex vertex, float3 normal, float3 glow, Part part, Material material)
{
    const Lights lights = load_lights(part.lights);
    const float3 ambient = (part.flags & PART_PLAIN) != 0 ? 1 : material.ambient;
    const float3 diffuse = material.diffuse * part.tint;
    float3 stored = glow + lights.ambient * ambient;
    for (uint i = 0; i < lights.count; ++i) {
        const Lamp lamp = lights.lamps[i];
        if ((lamp.flags & LAMP_CAME) == 0) {
            const float3 way = lamp.position - vertex.world;
            const float square = max(dot(way, way), 1e-6);
            const float facing = saturate(dot(normal, way * rsqrt(square)));
            const float3 share = (lamp.flags & LAMP_AMBIENT) != 0 ? ambient : diffuse * facing;
            stored += lamp.color * share / (1 + lamp.quadratic * square);
        }
    }
    return max(to_light(saturate(stored)) - to_light(glow), 0);
}

// What a surface mirrors in the original: a picture of surroundings somewhere else. A high `level` asks for a small
// size of the picture, which has what comes from that direction on average; below 0 it is as sharp as in the original.
float3 sample_environment(Material material, float3 way, float level)
{
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(material.environment_sampler)];
    if ((material.flags & MATERIAL_BALL) != 0) {
        // Where the ball mirrors that way (OpenGL's sphere map).
        const View view = pass.view;
        const float3 seen = float3(dot(way, view.right), dot(way, view.up), 1 - dot(way, view.forward));
        Texture2D<float4> ball = ResourceDescriptorHeap[NonUniformResourceIndex(material.environment)];
        const float2 uv = seen.xy / (2 * max(length(seen), 1e-3)) + 0.5;
        return (level < 0 ? ball.Sample(how, uv) : ball.SampleLevel(how, uv, level)).rgb;
    }
    TextureCubeArray<float4> cube = ResourceDescriptorHeap[NonUniformResourceIndex(material.environment)];
    return (level < 0 ? cube.Sample(how, float4(way, 0)) : cube.SampleLevel(how, float4(way, 0), level)).rgb;
}

// What a pixel shows before the light of the frame falls on it.
struct Shown {
    Surface surface;
    // The light that it gives off by itself, and what it mirrors in the original where that is added to its lit texture.
    float3 glow;
    // The light from all around that the lightmap says, as a white matte surface gives it back. Without a lightmap it is the
    // light that the game gives the thing.
    float3 baked;
    bool is_lightmap;
};

// Makes the parts shiny that mirror a picture in the original: as much as alpha is below 1. On average they stay as bright
// as they are there, because the textures were painted for that, and most of those pictures are dark.
void add_shine(inout Shown shown, Part part, Material material, Look look, float4 texel, float3 way)
{
    // The largest share of light that such a surface mirrors besides what its texture shows.
    static const float MOST = 0.7;
    static const float MOST_OF_THING = 0.4;
    static const float SMALLEST = 16;
    const float shiny = 1 - texel.a;
    const float3 back = reflect(normalize(way), shown.surface.normal);
    const float3 picture = sample_environment(material, back, -1);
    shown.surface.roughness = lerp(look.roughness, look.shiny_roughness, shiny);
    if (!shown.is_lightmap && material.bump == NONE) {
        // The texture lies over the picture, and both are lit. What is really around shows only where it is brighter.
        shown.surface.has_shine = true;
        shown.surface.albedo = to_light(lerp(picture, texel.rgb, texel.a));
        shown.surface.mirrored = MOST_OF_THING * shiny;
        shown.surface.metalness = 0;
        return;
    }
    const float3 mean = sample_environment(material, back, SMALLEST);
    // The picture is added to the lit texture, however dark it is at the place. That stays the least that is seen, and the
    // surface mirrors the share of the light there that is as bright on average, so that lamps show in it. Nobody knows here
    // how much shines on a thing that can move.
    const float3 light = shown.is_lightmap ? shown.baked : part.lights == ROOM_LIGHTS ? 0 : to_light(0.5);
    const float3 lit = texel.rgb * to_stored(light);
    const float needed = luminance(to_light(lit + mean * shiny) - to_light(lit));
    const float mirrored = min(needed / max(luminance(light), 1e-4), MOST * shiny);
    // The texture itself is lit as in the original, even where it shows metal.
    shown.surface.has_shine = true;
    shown.surface.mirrored = mirrored;
    shown.surface.metalness = 0;
    shown.glow += to_light(lit + picture * shiny) - to_light(lit);
}

// The light of lamps and screens: more where they are painted brighter. `around` is the texture near by: what is darker than
// that, such as a wire before a lamp, stays dark, or it would be lost in the light.
float3 glow_of(Look look, float3 stored, float3 around, float3 light)
{
    const float high = max(light.r, max(light.g, light.b));
    const float low = min(light.r, min(light.g, light.b));
    float bright = look.glow * high * smoothstep(look.glow_from - 0.15, look.glow_from + 0.25, luminance(stored));
    bright *= saturate(1 + 8 * (luminance(stored) - luminance(around)));
    if ((look.kind & LOOK_GLOWS_IN_COLOR) != 0) {
        bright *= smoothstep(0.6, 0.85, (high - low) / max(high, 0.001));
    }
    return light * bright;
}

float3 normal_at(SurfaceVertex vertex, Material material)
{
    // Some files have no direction for a surface; then its triangle says it.
    float3 normal = dot(vertex.normal, vertex.normal) > 0 ? vertex.normal : cross(ddy(vertex.world), ddx(vertex.world));
    if (material.bump != NONE) {
        const float3 bump = sample_texture(material.bump, material.bump_sampler, vertex.uv, 0).rgb * 2 - 1;
        normal = vertex.along_v * bump.x + vertex.against_u * bump.y + normalize(normal) * bump.z;
    }
    return normalize(normal);
}

// `texel` is the pixel of the texture.
Shown show(SurfaceVertex vertex, Part part, Material material, float4 texel)
{
    const Look look = load_look(material.look);
    Shown shown;
    shown.surface.albedo = saturate(to_light(texel.rgb));
    shown.surface.occlusion = 1;
    shown.surface.normal = normal_at(vertex, material);
    shown.surface.roughness = look.roughness;
    shown.surface.metalness = look.metalness;
    shown.surface.mirrored = look.mirrored;
    shown.surface.kind = look.kind & LOOK_KIND;
    shown.surface.has_fog = (part.flags & PART_NO_FOG) == 0;
    shown.surface.has_shine = false;
    shown.is_lightmap = material.lightmap != NONE;
    shown.glow = 0;
    if (look.glow > 0 && material.texture != NONE) {
        Texture2D<float4> texels = ResourceDescriptorHeap[NonUniformResourceIndex(material.texture)];
        SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(material.texture_sampler)];
        shown.glow = glow_of(look, texel.rgb, texels.SampleBias(how, vertex.uv, 4).rgb, shown.surface.albedo);
    }
    if (shown.is_lightmap) {
        const float4 light = sample_texture(material.lightmap, material.lightmap_sampler, vertex.lightmap_uv, 1);
        shown.baked = to_light(light.rgb);
        // The light in the lightmaps came from the lamps of the area. One that was off or dim is dark in its own lightmap.
        shown.glow *= saturate(luminance(shown.baked) * 3 + 0.1);
    } else {
        // The model can replace the light by its own colour at full brightness. The original shows nothing brighter than the
        // texture, so other light only fills up what is missing.
        const float3 full = (material.flags & MATERIAL_DECAL) != 0 ? 1 : saturate(part.glow);
        shown.glow += shown.surface.albedo * to_light(full);
        shown.baked = light_in_game(vertex, shown.surface.normal, full, part, material);
    }
    if (material.environment != NONE) {
        add_shine(shown, part, material, look, texel, vertex.world - pass.view.eye);
    } else if (material.bump != NONE) {
        // The alpha of a texture with a bump map says where it has no highlights.
        const float shiny = (1 - texel.a) * any(material.specular > 0);
        shown.surface.roughness = lerp(look.roughness, look.shiny_roughness, shiny);
    }
    return shown;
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

#endif
