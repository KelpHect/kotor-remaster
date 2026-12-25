// Writes numbers made from a source into a texture or buffer, or mixes them into what is there.
#include "test_mix.hlsli"

static const uint TO_BUFFER = 1;
static const uint KEEP = 2;
struct Mode { uint flags; };
ConstantBuffer<Mode> mode : register(b2);

[numthreads(8, 8, 1)]
void main(uint2 at : SV_DispatchThreadID)
{
    if (any(at >= push.size)) {
        return;
    }
    const uint number = from_source(at);
    const bool keep = mode.flags & KEEP;
    if (mode.flags & TO_BUFFER) {
        RWByteAddressBuffer target = ResourceDescriptorHeap[push.target];
        const uint place = (at.y * push.size.x + at.x) * 4;
        target.Store(place, keep ? mix(target.Load(place), number) : number);
    } else {
        RWTexture2D<uint> target = ResourceDescriptorHeap[push.target];
        if (keep) {
            target[at] = mix(target[at], number);
        } else {
            target[at] = number;
        }
    }
}
