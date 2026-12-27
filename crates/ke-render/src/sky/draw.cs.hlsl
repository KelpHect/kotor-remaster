// Draws the sky where nothing solid is.
#include "sky/heaven.hlsli"

struct Push { uint picture; uint motion; uint depth; };
ConstantBuffer<Push> push : register(b0);

struct Constants { View view; Heaven heaven; };
ConstantBuffer<Constants> pass : register(b2);

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    if (any(pixel >= pass.view.size) || depths[pixel] != 0) {
        return;
    }
    const View view = pass.view;
    // At the far end of what is seen, the way is as good as anywhere.
    const float3 way = normalize(way_to(view, uv_of(view, pixel), 0.5));
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    RWTexture2D<float2> motion = ResourceDescriptorHeap[push.motion];
    picture[pixel] = float4(light_of_sky(pass.heaven, view, way, pixel + 0.5), 1);
    // It is so far away that only a turn of the camera moves it.
    motion[pixel] = motion_of(view, pixel + 0.5, mul(view.clip_before, float4(way, 0)).xyw);
}
