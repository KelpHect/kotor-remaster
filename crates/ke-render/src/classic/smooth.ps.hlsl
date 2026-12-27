// The middle of all samples of a pixel.
struct Push { uint picture; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2DMS<float4> picture = ResourceDescriptorHeap[push.picture];
    uint2 size;
    uint samples;
    picture.GetDimensions(size.x, size.y, samples);
    float4 sum = 0;
    for (uint number = 0; number < samples; ++number) {
        sum += picture.Load(uint2(position.xy), number);
    }
    return sum / samples;
}
