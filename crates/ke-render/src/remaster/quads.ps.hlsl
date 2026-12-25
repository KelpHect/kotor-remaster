// The colour of a quad in the Remaster, as it is stored: that of Classic, but in the Remaster's air, and what adds light is
// brighter than a white wall.
#include "effects/quads.hlsli"
#include "remaster/pass.hlsli"

// By how much. A display then shows the core of a blade in white, and light around it.
static const float GLOW = 1.4;

float4 main(Vertex vertex) : SV_Target
{
    float4 color = color_of(vertex);
    const bool adds = (push.flags & (ADDS | FLARE)) != 0;
    if ((push.flags & HAS_FOG) != 0) {
        const float fog = fog_share(pass.light, pass.view, vertex.world - pass.view.eye);
        color.rgb = lerp(color.rgb, adds ? 0 : pass.light.fog, fog);
    }
    return mixed(adds ? color * float4(GLOW.xxx, 1) : color);
}
