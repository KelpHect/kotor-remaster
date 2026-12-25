// The picture, pixel for pixel.
struct Push { uint picture; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    return float4(picture[uint2(position.xy)].rgb, 1);
}
