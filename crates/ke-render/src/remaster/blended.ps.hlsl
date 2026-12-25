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
    const bool adds = (material.flags & MATERIAL_ADDS) != 0;
    const float hides = alpha_of(material, texel) * part.alpha;
    // The solid part of a surface with holes is there already.
    if (hides <= 0 || ((material.flags & MATERIAL_HOLES) != 0 && hides >= FULL_COVER)) {
        discard;
    }
    const float alpha = adds ? hides : cover_of(hides, texel.rgb);
    const float3 way = vertex.world - pass.view.eye;
    float3 glow;
    const Surface surface = surface_at(vertex, material, load_look(material.look), texel, glow);
    bool is_lightmap;
    const float3 around = light_around(vertex, part, material, is_lightmap);
    const float3 full = light_of_model(part, material, is_lightmap);
    float3 color = surface.albedo * full + glow * lamp_level(around, is_lightmap);
    if (surface.kind == KIND_HOLOGRAM) {
        color += surface.albedo * around * (1 - full);
    } else {
        color += light_surface(
            pass.light, pass.view, surface, around * (1 - full), is_lightmap, way, uint2(vertex.position.xy));
    }
    const float4 fog = surface.has_fog ? fog_at(pass.light, pass.view, way) : float4(0, 0, 0, 1);

    Blended blended;
    // The rest is mixed as: colour + what is behind * (1 - alpha). What is added to the picture leaves the fog as it is.
    blended.picture = float4((color * fog.a + (adds ? 0 : fog.rgb)) * alpha, adds ? 0 : alpha);
    // The motion of what is behind it counts, unless it is hidden.
    blended.motion = float4(motion_of(pass.view, vertex.position.xy, vertex.before), 0, 1) * (alpha > 0.99 && !adds ? 1 : 0);
    return blended;
}
