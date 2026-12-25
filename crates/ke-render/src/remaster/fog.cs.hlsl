// Lays the air between the eye and the solid surfaces over the picture. The sky is behind all air that is drawn.
#include "remaster/pass.hlsli"

struct Push { uint picture; uint depth; uint matter; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    Texture2D<float2> matter = ResourceDescriptorHeap[push.matter];
    // Half of the numbers there belong to surfaces that fog doesn't cover.
    if (any(pixel >= pass.view.size) || depths[pixel] == 0 || matter[pixel].y > 0.5) {
        return;
    }
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    const float4 fog = fog_at(pass.light, pass.view, way_to(pass.view, uv_of(pass.view, pixel), depths[pixel]));
    picture[pixel] = float4(picture[pixel].rgb * fog.a + fog.rgb, 1);
}
