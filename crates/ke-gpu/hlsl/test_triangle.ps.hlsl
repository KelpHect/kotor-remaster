// Samples a texture through the bindless heaps.
struct Push { uint texture; uint sampler_index; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> image = ResourceDescriptorHeap[push.texture];
    SamplerState filter = SamplerDescriptorHeap[push.sampler_index];
    return image.Sample(filter, uv);
}
