// Makes the pictures that the surface is drawn from: how far each point moves, how steep the water is there, and where foam
// is.
#include "water/waves.hlsli"

struct Push {
    uint first;
    uint second;
    uint moves;
    uint slopes;
    // How far the waves of each square run in a second, in points along its axes.
    float4 speed_x;
    float4 speed_y;
    // How long the foam of each square lives, in seconds. 0 for squares whose waves are too short to break.
    float4 life;
};
ConstantBuffer<Push> push : register(b0);

static const uint STEPS = 8;

// A crest breaks where the water around it has drawn together to this share of its area at rest.
static const float BREAKS_AT = 0.45;

// How strongly the water breaks at a point: 0 not at all.
float breaking(RWTexture2DArray<float4> first, RWTexture2DArray<float4> second, uint3 at)
{
    const float2 draw = second[at].zw;
    const float across = first[at].w;
    const float area = (1 + draw.x) * (1 + draw.y) - across * across;
    return saturate((BREAKS_AT - area) * 4);
}

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    RWTexture2DArray<float4> first = ResourceDescriptorHeap[push.first];
    RWTexture2DArray<float4> second = ResourceDescriptorHeap[push.second];
    RWTexture2DArray<float4> moves = ResourceDescriptorHeap[push.moves];
    RWTexture2DArray<float4> slopes = ResourceDescriptorHeap[push.slopes];

    // Foam stays where a crest broke while the crest runs on. So the foam that is here now comes from the crest that is now
    // further along its way. That needs no memory, and the same clock always gives the same foam.
    const float life = push.life[at.z];
    float foam = 0;
    if (life > 0) {
        const float2 speed = float2(push.speed_x[at.z], push.speed_y[at.z]);
        for (uint step = 0; step < STEPS; ++step) {
            const float age = float(step * step) / float((STEPS - 1) * (STEPS - 1));
            const uint2 there = uint2(int2(at.xy) + int2(round(speed * age * life))) & (POINTS - 1);
            foam = max(foam, breaking(first, second, uint3(there, at.z)) * (1 - age));
        }
    }
    const float4 move = first[at];
    const float4 slope = second[at];
    moves[at] = float4(move.xyz, foam);
    // Where points draw together the same rise takes a shorter way.
    slopes[at] = float4(slope.xy / max(1 + slope.zw, 0.25), foam, move.z);
}
