// What the shaders that draw the surface of water hand to each other.
#include "water/water.hlsli"

struct Push {
    // The buffer with the patches, and where they start in it.
    uint table;
    uint patches;
    uint body;
    uint patch_count;
};
ConstantBuffer<Push> push : register(b0);

// How many patches an amplification shader group looks at.
static const uint TASK_PATCHES = 32;
// Squares along a side of a patch.
static const uint SIDE = 8;

// A square piece of the surface. `Patch` in grid.rs.
struct Patch {
    float2 corner;
    float size;
};

struct Payload {
    uint patches[TASK_PATCHES];
};

struct Vertex {
    float4 position : SV_Position;
    // Where the point is, and where it would be on still water.
    float3 at : AT;
    float2 rest : REST;
    // Where the point was in the clip space of the last frame, without z.
    float3 before : BEFORE;
};

Body this_body()
{
    return load_body(water.around.table, water.around.bodies, push.body);
}

Patch load_patch(uint index)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[push.table];
    return rows.Load<Patch>(push.patches + index * sizeof(Patch));
}
