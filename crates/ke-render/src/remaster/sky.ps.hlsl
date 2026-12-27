// The sky as an area has it: pictures on domes and planes that shine at their own colour, whatever the light.
#include "remaster/surface.hlsli"

struct Sky {
    float4 picture : SV_Target0;
    float4 motion : SV_Target1;
};

Sky main(SurfaceVertex vertex)
{
    const Part part = load_part(vertex.part);
    const Material material = load_material(part.material);
    const float4 texel = sample_texture(material.texture, material.texture_sampler, vertex.uv, 1);
    float alpha = (material.flags & MATERIAL_SOLID) != 0 ? 1 : texel.a * part.alpha;
    if (alpha <= material.alpha_limit) {
        discard;
    }
    const float4 land = pass.light.land;
    alpha *= saturate((land.a - normalize(vertex.world - pass.view.eye).z) / pass.light.land_fade);
    const Shown shown = show(vertex, part, material, texel);
    const float3 color = (shown.glow + shown.surface.albedo * shown.baked) * land.rgb;

    Sky sky;
    // The rest is mixed as: colour + what is behind * (1 - alpha).
    sky.picture = float4(color * alpha, (material.flags & MATERIAL_ADDS) != 0 ? 0 : alpha);
    sky.motion = float4(motion_of(pass.view, vertex.position.xy, vertex.before), 0, 1);
    return sky;
}
