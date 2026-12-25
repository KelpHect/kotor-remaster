// Makes the smaller sizes of a picture of waves, six at once: each has half the points of the one before.
#include "water/waves.hlsli"

struct Push {
    // The picture in all its sizes, the largest first.
    uint4 sizes;
    uint3 more_sizes;
};
ConstantBuffer<Push> push : register(b0);

uint picture_of(uint size) { return size < 4 ? push.sizes[size] : push.more_sizes[size - 4]; }

// A group makes the part of all sizes that lies under 64 by 64 points of the largest.
static const uint SIDE = 16;
groupshared float4 values[SIDE][SIDE];

[numthreads(SIDE, SIDE, 1)]
void main(uint3 group : SV_GroupID, uint2 thread : SV_GroupThreadID)
{
    RWTexture2DArray<float4> largest = ResourceDescriptorHeap[push.sizes[0]];
    RWTexture2DArray<float4> second = ResourceDescriptorHeap[push.sizes[1]];
    RWTexture2DArray<float4> third = ResourceDescriptorHeap[push.sizes[2]];
    const uint2 place = group.xy * SIDE + thread;
    float4 sum = 0;
    for (uint i = 0; i < 4; ++i) {
        const uint2 half_place = place * 2 + uint2(i & 1, i >> 1);
        float4 part = 0;
        for (uint j = 0; j < 4; ++j) {
            part += largest[uint3(half_place * 2 + uint2(j & 1, j >> 1), group.z)];
        }
        second[uint3(half_place, group.z)] = part / 4;
        sum += part / 4;
    }
    third[uint3(place, group.z)] = sum / 4;
    values[thread.y][thread.x] = sum / 4;

    uint apart = 1;
    for (uint size = 3; size < 7; ++size) {
        GroupMemoryBarrierWithGroupSync();
        const uint wide = apart * 2;
        if (all(thread % wide == 0)) {
            const float4 mean = (values[thread.y][thread.x] + values[thread.y][thread.x + apart]
                                 + values[thread.y + apart][thread.x] + values[thread.y + apart][thread.x + apart]) / 4;
            RWTexture2DArray<float4> smaller = ResourceDescriptorHeap[picture_of(size)];
            smaller[uint3((group.xy * SIDE + thread) / wide, group.z)] = mean;
            values[thread.y][thread.x] = mean;
        }
        apart = wide;
    }
}
