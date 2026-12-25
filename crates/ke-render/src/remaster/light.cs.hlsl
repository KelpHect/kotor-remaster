// Lights the solid surfaces: adds what they give back to what they give off.
#include "remaster/pass.hlsli"

struct Push { uint picture; uint albedo; uint normal; uint matter; uint baked; uint depth; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    if (any(pixel >= pass.view.size) || depths[pixel] == 0) {
        return;
    }
    Texture2D<float4> albedo = ResourceDescriptorHeap[push.albedo];
    Texture2D<float4> normal = ResourceDescriptorHeap[push.normal];
    Texture2D<float2> matter = ResourceDescriptorHeap[push.matter];
    Texture2D<float4> baked = ResourceDescriptorHeap[push.baked];
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];

    const Surface surface = unpack_surface(albedo[pixel], normal[pixel], matter[pixel]);
    const float4 around = baked[pixel];
    const float3 way = way_to(pass.view, uv_of(pass.view, pixel), depths[pixel]);
    const float3 light = light_surface(pass.light, pass.view, surface, unpack_baked(around), around.a > 0.5, way, pixel);
    picture[pixel] = float4(picture[pixel].rgb + light, 1);
}
