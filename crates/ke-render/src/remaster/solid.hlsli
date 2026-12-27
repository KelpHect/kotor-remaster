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
    // How little the last frame says about the pixel.
    float mask : SV_Target6;
};

Solid solid_pixel(SurfaceVertex vertex, bool has_holes)
{
    const Part part = load_part(vertex.part);
    const Material material = load_material(part.material);
    const float4 texel = sample_texture(material.texture, material.texture_sampler, vertex.uv, 1);
    if (has_holes && alpha_of(material, texel) * part.alpha < FULL_COVER) {
        discard;
    }
    const Shown shown = show(vertex, part, material, texel);
    Solid solid;
    solid.picture = float4(shown.glow, 1);
    solid.albedo = pack_albedo(shown.surface);
    solid.normal = pack_normal(shown.surface);
    solid.matter = pack_matter(shown.surface);
    solid.baked = pack_baked(shown.baked, shown.is_lightmap);
    solid.motion = motion_of(pass.view, vertex.position.xy, vertex.before);
    solid.mask = (material.flags & MATERIAL_CHANGES) != 0 ? CHANGING : 0;
    return solid;
}
