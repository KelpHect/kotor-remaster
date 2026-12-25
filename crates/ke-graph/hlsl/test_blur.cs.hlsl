// The mean of each texel and its eight neighbours, where nearer ones count more. At the edges the texture goes on with its
// last texel. The weights add up to 16, because Direct3D leaves the last bit of other divisions open.
struct Push { uint source; uint target; uint2 size; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID)
{
    if (any(at >= push.size)) {
        return;
    }
    Texture2D<float4> source = ResourceDescriptorHeap[push.source];
    RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
    precise float4 sum = 0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            const float weight = (2 - abs(x)) * (2 - abs(y));
            sum += source[clamp(int2(at) + int2(x, y), 0, int2(push.size) - 1)] * weight;
        }
    }
    precise float4 mean = sum * 0.0625;
    target[at] = mean;
}
