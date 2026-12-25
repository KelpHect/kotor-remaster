// Darkness where something throws a shadow, with the fog of the ground over it.
#include "classic/shadow.hlsli"

float4 main(Corner corner) : SV_Target
{
    Texture2D<float> counts = ResourceDescriptorHeap[push.counts];
    if (counts[uint2(corner.position.xy)] < 0.5) {
        discard;
    }
    const float distance = dot(corner.world - view.eye, view.forward);
    const float fog = saturate((distance - view.fog_near) * view.fog_density);
    return float4(view.fog_color * fog, 1) * corner.darkness;
}
