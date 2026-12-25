// The colour of a blade of grass in Classic: its texture times the light of the ground it stands on, and fog.
#include "effects/grass/blades.hlsli"
#include "scene/view.hlsli"

float4 main(Vertex vertex) : SV_Target
{
    const Blade blade = blade_at(vertex);
    const float distance = dot(vertex.world - view.eye, view.forward);
    const float fog = saturate((distance - view.fog_near) * view.fog_density);
    return float4(lerp(blade.texel * blade.light, view.fog_color, fog) * blade.alpha, blade.alpha);
}
