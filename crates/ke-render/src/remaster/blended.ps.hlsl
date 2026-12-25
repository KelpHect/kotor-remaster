// A surface that lets something shine through, with its light and the air before it.
#include "remaster/surface.hlsli"

struct Blended {
    float4 picture : SV_Target0;
    float4 motion : SV_Target1;
};

Blended main(SurfaceVertex vertex)
{
    const Part part = load_part(vertex.part);
    const Material material = load_material(part.material);
    const float4 texel = sample_texture(material.texture, material.texture_sampler, vertex.uv, 1);
    const float alpha = texel.a * part.alpha;
    if (alpha <= material.alpha_limit) {
        discard;
    }
    const float3 way = vertex.world - pass.view.eye;
    Surface surface = surface_at(vertex, part, material, texel.rgb);
    bool is_lightmap;
    const float3 around = light_around(vertex, part, material, is_lightmap);
    const float3 glow = is_lightmap ? 0 : (material.flags & MATERIAL_DECAL) != 0 ? 1 : saturate(to_light(part.glow));
    float3 color = surface.albedo * glow;
    color += light_surface(pass.light, pass.view, surface, around * (1 - glow), is_lightmap, way);
    const float4 fog = fog_at(pass.light, pass.view, way);
    const bool adds = (material.flags & MATERIAL_ADDS) != 0;

    Blended blended;
    // The rest is mixed as: colour + what is behind * (1 - alpha). What is added to the picture leaves the fog as it is.
    blended.picture = float4((color * fog.a + (adds ? 0 : fog.rgb)) * alpha, adds ? 0 : alpha);
    // The motion of what is behind it counts, unless it is hidden.
    blended.motion = float4(motion_of(pass.view, vertex.position.xy, vertex.before), 0, 1) * (alpha > 0.99 && !adds ? 1 : 0);
    return blended;
}
