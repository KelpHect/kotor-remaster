// Adds the next smaller picture, smoothed, so that the light falls off gently from near to far.
struct Push { uint from; uint to; uint2 size; uint ends; };
ConstantBuffer<Push> push : register(b0);

// The share of the wider light.
static const float WIDER = 0.6;

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    if (any(pixel >= push.size)) {
        return;
    }
    Texture2D<float4> from = ResourceDescriptorHeap[push.from];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    RWTexture2D<float3> to = ResourceDescriptorHeap[push.to];
    const float2 step = 2.0 / push.size;
    const float2 uv = (pixel + 0.5) / push.size;
    float3 wide = 0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            const float weight = (2 - abs(x)) * (2 - abs(y)) / 16.0;
            wide += from.SampleLevel(ends, uv + float2(x, y) * step, 0).rgb * weight;
        }
    }
    to[pixel] = lerp(to[pixel], wide, WIDER);
}
