// Darkness where something throws a shadow.
#include "classic/shadow.hlsli"

float4 main(Corner corner) : SV_Target
{
    Texture2D<float> counts = ResourceDescriptorHeap[push.counts];
    return darken(corner, counts[uint2(corner.position.xy)] < 0.5 ? 0 : 1);
}
