// Fills every layer of a texture with a grey of its own, and its left half with black.
struct Push { uint target; uint2 size; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    if (all(at.xy < push.size)) {
        RWTexture2DArray<float4> target = ResourceDescriptorHeap[push.target];
        target[at] = at.x * 2 < push.size.x ? 0 : (at.z + 1) / 8.0;
    }
}
