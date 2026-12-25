// Leaves out the patches that nobody sees: beside the screen, or far from any water.
#include "water/surface.hlsli"

groupshared Payload payload;
groupshared uint count;

bool is_visible(Body body, Patch patch)
{
    const Ground ground = ground_at(body, patch.corner + patch.size * 0.5);
    const float radius = patch.size * 0.7072;
    // The highest wave and the longest way up the shore.
    const float above = 1.5 + body.surf + body.run_up;
    const float3 middle = float3(patch.corner + patch.size * 0.5, body.level + ground.level);
    bool visible = ground.edge > -radius - 0.5;
    for (uint i = 0; i < 6; ++i) {
        visible = visible && dot(water.planes[i], float4(middle, 1)) >= -(radius + above);
    }
    return visible;
}

[numthreads(TASK_PATCHES, 1, 1)]
void main(uint thread : SV_GroupIndex, uint index : SV_DispatchThreadID)
{
    if (thread == 0) {
        count = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    if (index < push.patch_count) {
        if (is_visible(this_body(), load_patch(index))) {
            uint place;
            InterlockedAdd(count, 1, place);
            payload.patches[place] = index;
        }
    }
    GroupMemoryBarrierWithGroupSync();
    DispatchMesh(count, 1, 1, payload);
}
