// The colour of a quad in the Remaster, as it is stored: that of Classic, but in the Remaster's air, and what adds light is
// brighter than a white wall.
#include "effects/quads.hlsli"
#include "remaster/pass.hlsli"

// By how much. A display then shows the core of a blade in white, and light around it.
static const float GLOW = 1.4;

struct Pixel {
    float4 picture : SV_Target0;
    float4 mask : SV_Target1;
};

Pixel main(Vertex vertex)
{
    float4 color = color_of(vertex);
    const bool adds = (push.flags & (ADDS | FLARE)) != 0;
    if ((push.flags & HAS_FOG) != 0) {
        const float fog = fog_share(pass.light, pass.view, vertex.world - pass.view.eye);
        color.rgb = lerp(color.rgb, adds ? 0 : pass.light.fog, fog);
    }
    Pixel pixel;
    pixel.picture = mixed(adds ? color * float4(GLOW.xxx, 1) : color);
    // Particles, bolts and blades go their own ways, and nothing says where they were in the last frame.
    pixel.mask = saturate(max(pixel.picture.a, max(pixel.picture.r, max(pixel.picture.g, pixel.picture.b))));
    return pixel;
}
