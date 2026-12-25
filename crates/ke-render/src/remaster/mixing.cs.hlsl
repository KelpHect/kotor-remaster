// Turns the light of a picture into colours as they are stored, or back.
#include "remaster/color.hlsli"

struct Push { uint picture; uint2 size; uint starts; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    if (any(pixel >= push.size)) {
        return;
    }
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    const float3 color = picture[pixel].rgb;
    picture[pixel] = float4(push.starts != 0 ? to_stored(color) : to_light(color), 1);
}
