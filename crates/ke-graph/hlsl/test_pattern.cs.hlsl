// Fills a texture with numbers that differ for every texel and seed.
struct Push { uint target; uint seed; uint2 size; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID)
{
    if (all(at < push.size)) {
        RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
        target[at] = float4(at.x, at.y, push.seed, at.x * at.y % 7);
    }
}
