// Mixes a texture into another one, which is read and written through the same view.
struct Push { uint source; uint target; uint2 size; float share; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID)
{
    if (all(at < push.size)) {
        Texture2D<float4> source = ResourceDescriptorHeap[push.source];
        RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
        // A share of 1 starts anew: what is in the target then may be anything, even no number at all.
        const float4 old = push.share < 1 ? target[at] : 0;
        precise float4 mixed = old + (source[at] - old) * push.share;
        target[at] = mixed;
    }
}
