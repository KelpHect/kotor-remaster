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

// What a pixel of a part is made of.
Surface surface_at(SurfaceVertex vertex, Part part, Material material, float3 color)
{
    // Some files have no direction for a surface; then its triangle says it.
    float3 normal = dot(vertex.normal, vertex.normal) > 0 ? vertex.normal : cross(ddy(vertex.world), ddx(vertex.world));
    Surface surface;
    surface.albedo = saturate(to_light(color));
    surface.occlusion = 1;
    surface.normal = normalize(normal);
    surface.roughness = 0.8;
    surface.metalness = 0;
    surface.kind = KIND_PLAIN;
    return surface;
}

#endif
