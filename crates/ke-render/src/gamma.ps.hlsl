// The finished picture as the table of the display shows it that the original sets (K1 0x0044d990).
struct Push { uint picture; float exponent; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    const float3 color = picture[uint2(position.xy)].rgb;
    // Each entry has its value in the upper byte and its place in the table in the lower one.
    return float4((floor(pow(color, push.exponent) * 255) * 256 + color * 255) / 65535, 1);
}
