// Writes index * factor + 1 into each word of a buffer.
struct Push { uint output; uint count; uint factor; };
ConstantBuffer<Push> push : register(b0);

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x < push.count) {
        RWByteAddressBuffer output = ResourceDescriptorHeap[push.output];
        output.Store(id.x * 4, id.x * push.factor + 1);
    }
}
