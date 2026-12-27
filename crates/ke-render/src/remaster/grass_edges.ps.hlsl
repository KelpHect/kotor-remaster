// The edges of blades of grass, and all of those that are far enough away to fade, as the colour that is stored for them.
#include "remaster/surface.hlsli"
#define MIP_BIAS pass.view.mip_bias
#include "effects/grass/blades.hlsli"

float4 main(Vertex vertex) : SV_Target
{
    const Blade blade = blade_at(vertex);
    if (blade.alpha >= FULL_COVER) {
        discard;
    }
    const float fog = fog_share(pass.light, pass.view, vertex.world - pass.view.eye);
    return float4(lerp(blade.texel * blade.light, pass.light.fog, fog) * blade.alpha, blade.alpha);
}
