// A surface that lets something shine through, with its light and the air before it, as the colour that is stored for it.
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
    const float alpha = alpha_of(material, texel) * (material.lightmap == NONE ? part.alpha : 1);
    // The solid part of a surface with holes is there already.
    if (alpha <= 0 || ((material.flags & MATERIAL_HOLES) != 0 && part.alpha >= 1 && alpha >= FULL_COVER)) {
        discard;
    }
    const float3 way = vertex.world - pass.view.eye;
    const Shown shown = show(vertex, part, material, texel);
    const Surface surface = shown.surface;
    float3 color = shown.glow;
    if (surface.kind == KIND_HOLOGRAM) {
        color += surface.albedo * shown.baked;
    } else {
        color += light_surface(
            pass.light, pass.view, surface, shown.glow, shown.baked, shown.is_lightmap, way, uint2(vertex.position.xy));
    }
    const float fog = surface.has_fog ? fog_share(pass.light, pass.view, way) : 0;
    // What is added to the picture leaves the fog as it is. Under a lightmap and with a bump map nothing is added (K1
    // 0x00470d30).
    const bool adds = (material.flags & MATERIAL_ADDS) != 0 && !shown.is_lightmap && material.bump == NONE;
    color = lerp(to_stored(color), adds ? 0 : pass.light.fog, fog);

    Blended blended;
    // The rest is mixed as: colour + what is behind * (1 - alpha).
    blended.picture = float4(color * alpha, adds ? 0 : alpha);
    // The motion of what is behind it counts, unless it is hidden.
    blended.motion = float4(motion_of(pass.view, vertex.position.xy, vertex.before), 0, 1) * (alpha > 0.99 && !adds ? 1 : 0);
    return blended;
}
