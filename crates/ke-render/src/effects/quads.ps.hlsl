// The colour of a quad: its texture times the colours of its corners, and fog.
#include "effects/quads.hlsli"

float4 main(Vertex vertex) : SV_Target
{
    float4 color = vertex.color;
    if (push.texture != 0xffffffff) {
        Texture2D<float4> texels = ResourceDescriptorHeap[push.texture];
        SamplerState how = SamplerDescriptorHeap[push.texture_sampler];
        color *= texels.Sample(how, vertex.uv);
    }
    if (color.a <= push.alpha_limit) {
        discard;
    }
    if ((push.flags & HAS_FOG) != 0) {
        color.rgb = lerp(color.rgb, view.fog_color, saturate((vertex.distance - view.fog_near) * view.fog_density));
    }
    // The rest is mixed as: colour + background * (1 - alpha).
    if ((push.flags & REPLACES) != 0) {
        return float4(color.rgb, 1);
    }
    if ((push.flags & FLARE) != 0) {
        return float4(color.rgb, 0);
    }
    return float4(color.rgb * color.a, (push.flags & ADDS) != 0 ? 0 : color.a);
}
