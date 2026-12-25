// Copies numbers from the memory that the processor writes into a texture, for pictures that are made there once.
struct Push {
    uint numbers;
    uint offset;
    uint target;
    // Columns, rows and layers.
    uint columns;
    uint rows;
    uint layers;
};
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    ByteAddressBuffer numbers = ResourceDescriptorHeap[push.numbers];
    RWTexture2DArray<float4> target = ResourceDescriptorHeap[push.target];
    if (all(at < uint3(push.columns, push.rows, push.layers))) {
        const uint index = (at.z * push.rows + at.y) * push.columns + at.x;
        target[at] = numbers.Load<float4>(push.offset + index * 16);
    }
}
