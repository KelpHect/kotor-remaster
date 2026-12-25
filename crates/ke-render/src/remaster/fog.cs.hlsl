// Lays the air between the eye and the solid surfaces over the picture. The sky is behind all air that is drawn.
#include "remaster/pass.hlsli"

struct Push { uint picture; uint depth; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    if (any(pixel >= pass.view.size) || depths[pixel] == 0) {
        return;
    }
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    const float4 fog = fog_at(pass.light, pass.view, way_to(pass.view, uv_of(pass.view, pixel), depths[pixel]));
    picture[pixel] = float4(picture[pixel].rgb * fog.a + fog.rgb, 1);
}
