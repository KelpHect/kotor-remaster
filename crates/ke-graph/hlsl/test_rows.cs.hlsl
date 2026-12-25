// Adds up every row of a texture into a buffer. The test shaders compute with `precise`: the software adapter compiles them
// again while they run, and could otherwise change the order of a sum between two frames.
struct Push { uint source; uint target; uint2 size; };
ConstantBuffer<Push> push : register(b0);

[numthreads(1, 1, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    Texture2D<float4> source = ResourceDescriptorHeap[push.source];
    RWByteAddressBuffer target = ResourceDescriptorHeap[push.target];
    precise float sum = 0;
    for (uint x = 0; x < push.size.x; ++x) {
        const float4 texel = source[uint2(x, at.x)];
        sum += texel.x + texel.y + texel.z + texel.w;
    }
    target.Store(at.x * 4, sum);
}
