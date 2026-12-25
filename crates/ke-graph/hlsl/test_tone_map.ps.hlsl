// Fits brightness of any size between 0 and 1.
struct Push { uint source; float exposure; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> source = ResourceDescriptorHeap[push.source];
    precise float3 color = source[uint2(position.xy)].rgb * push.exposure;
    precise float3 fitted = color / (1 + color);
    return float4(fitted, 1);
}
