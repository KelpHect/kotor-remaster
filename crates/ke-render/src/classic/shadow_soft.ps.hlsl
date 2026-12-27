// The small picture with soft shadows, over the whole display.
struct Push { uint shadows; uint ends; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> shadows = ResourceDescriptorHeap[push.shadows];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    return shadows.SampleLevel(ends, uv, 0);
}
