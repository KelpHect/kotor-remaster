// From light to what the display shows.
#include "remaster/color.hlsli"

struct Push { uint picture; uint ends; float exposure; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    const float3 light = picture.SampleLevel(ends, uv, 0).rgb * push.exposure;
    return float4(saturate(to_stored(light)), 1);
}
