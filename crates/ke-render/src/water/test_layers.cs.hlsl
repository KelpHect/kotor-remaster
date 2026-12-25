// For tests: puts the layers of a picture below each other.
struct Push {
    uint source;
    uint target;
};
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    Texture2DArray<float4> source = ResourceDescriptorHeap[push.source];
    RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
    uint width, height, layers;
    source.GetDimensions(width, height, layers);
    target[uint2(at.x, at.y + at.z * height)] = source[at];
}
