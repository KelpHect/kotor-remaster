// The next smaller size of a cube: each pixel is the mean of four.
struct Push { uint from; uint to; uint size; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint3 texel : SV_DispatchThreadID)
{
    if (any(texel.xy >= push.size)) {
        return;
    }
    RWTexture2DArray<float4> from = ResourceDescriptorHeap[push.from];
    RWTexture2DArray<float4> to = ResourceDescriptorHeap[push.to];
    const uint3 first = uint3(texel.xy * 2, texel.z);
    to[texel] = (from[first] + from[first + uint3(1, 0, 0)] + from[first + uint3(0, 1, 0)] + from[first + uint3(1, 1, 0)])
        / 4;
}
