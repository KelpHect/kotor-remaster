// What a blade of grass is made of, for the passes that light it. Its edges come later (grass_edges.ps.hlsl).
#include "remaster/solid.hlsli"
#define MIP_BIAS pass.view.mip_bias
#include "effects/grass/blades.hlsli"

Solid main(Vertex vertex)
{
    const Blade blade = blade_at(vertex);
    if (blade.alpha < FULL_COVER) {
        discard;
    }
    Surface surface;
    surface.albedo = to_light(blade.texel);
    surface.occlusion = 1;
    // It has the light of the ground, so it faces the same way.
    surface.normal = float3(0, 0, 1);
    surface.roughness = 0.9;
    surface.metalness = 0;
    surface.mirrored = 0.02;
    surface.kind = KIND_LEAVES;
    surface.has_fog = true;
    surface.has_shine = false;

    Solid solid;
    solid.picture = float4(0, 0, 0, 1);
    solid.albedo = pack_albedo(surface);
    solid.normal = pack_normal(surface);
    solid.matter = pack_matter(surface);
    solid.baked = pack_baked(to_light(blade.light), blade.has_lightmap);
    const float3 before = mul(pass.view.clip_before, float4(vertex.before, 1)).xyw;
    solid.motion = motion_of(pass.view, vertex.position.xy, before);
    solid.mask = 0;
    return solid;
}
