// Fills a texture or buffer with nonsense, for a test that finds passes which rely on what they find there.
struct Push { uint target; uint kind; uint width; uint height; float number; uint first; };
ConstantBuffer<Push> push : register(b0);

// The same as in scramble.rs.
static const uint TEXTURE = 0;
static const uint ARRAY = 1;
static const uint INTEGERS = 2;
static const uint INTEGER_ARRAY = 3;
static const uint BUFFER = 4;

// As a float it is no number, and as an index it leads nowhere.
static const uint NONSENSE = 0x7fc0dead;

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    if (any(at.xy >= uint2(push.width, push.height))) {
        return;
    }
    if (push.kind == TEXTURE) {
        RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
        target[at.xy] = push.number;
    } else if (push.kind == ARRAY) {
        RWTexture2DArray<float4> target = ResourceDescriptorHeap[push.target];
        target[at] = push.number;
    } else if (push.kind == INTEGERS) {
        RWTexture2D<uint> target = ResourceDescriptorHeap[push.target];
        target[at.xy] = NONSENSE;
    } else if (push.kind == INTEGER_ARRAY) {
        RWTexture2DArray<uint> target = ResourceDescriptorHeap[push.target];
        target[at] = NONSENSE;
    } else {
        RWByteAddressBuffer target = ResourceDescriptorHeap[push.target];
        target.Store((push.first + at.y * push.width + at.x) * 4, NONSENSE);
    }
}
