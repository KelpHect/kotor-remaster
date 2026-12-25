// The pixels of solid surfaces: what they are made of, for the passes that light them.
#include "remaster/surface.hlsli"

struct Solid {
    // What the surface gives off by itself. The light that falls on it is added later.
    float4 picture : SV_Target0;
    float4 albedo : SV_Target1;
    float4 normal : SV_Target2;
    float2 matter : SV_Target3;
    float4 baked : SV_Target4;
    float2 motion : SV_Target5;
};

Solid solid_pixel(SurfaceVertex vertex, bool has_holes)
{
    const Part part = load_part(vertex.part);
    const Material material = load_material(part.material);
    const float4 texel = sample_texture(material.texture, material.texture_sampler, vertex.uv, 1);
    if (has_holes && alpha_of(material, texel) * part.alpha < FULL_COVER) {
        discard;
    }
    bool is_lightmap;
    const float3 around = light_around(vertex, part, material, is_lightmap);
    float3 glow;
    const Surface surface = surface_at(vertex, material, load_look(material.look), texel, around, is_lightmap, glow);
    const float3 full = light_of_model(part, material, is_lightmap);

    Solid solid;
    solid.picture = float4(surface.albedo * full + glow * lamp_level(around, is_lightmap), 1);
    solid.albedo = pack_albedo(surface);
    solid.normal = pack_normal(surface);
    solid.matter = pack_matter(surface);
    solid.baked = pack_baked(around * (1 - full), is_lightmap);
    solid.motion = motion_of(pass.view, vertex.position.xy, vertex.before);
    return solid;
}
