// Puts pictures that lie side by side behind each other, so that each can repeat.
struct Push {
    uint source;
    uint target;
    uint size;
    uint columns;
};
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    Texture2D<float> source = ResourceDescriptorHeap[push.source];
    RWTexture2DArray<float> target = ResourceDescriptorHeap[push.target];
    target[at] = source[uint2(at.z % push.columns, at.z / push.columns) * push.size + at.xy];
}
