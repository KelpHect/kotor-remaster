// A patch of the surface: a grid of 8 by 8 squares that the waves move.
#include "water/surface.hlsli"

// How far away a patch of the size 1 begins, and how far away it ends. The same in grid.rs.
static const float REACH = 6;

// Where the surface is, for a point that rests at `at` on still water.
float3 surface_at(Body body, Ground ground, float2 at, uint moves, float seconds, float detail)
{
    const float4 share = body.share * held_by_depth(ground.depth);
    const Wave wave = wave_at(moves, at, share, detail);
    const Surf surf = surf_at(body, at, ground, seconds);
    return float3(at + wave.move.xy, body.level + ground.level + wave.move.z + surf.height);
}

[outputtopology("triangle")]
[numthreads(128, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    in payload Payload payload,
    out vertices Vertex vertices[(SIDE + 1) * (SIDE + 1)],
    out indices uint3 triangles[SIDE * SIDE * 2])
{
    SetMeshOutputCounts((SIDE + 1) * (SIDE + 1), SIDE * SIDE * 2);
    const Body body = this_body();
    const Patch patch = load_patch(payload.patches[group]);

    if (thread < SIDE * SIDE * 2) {
        const uint cell = thread / 2;
        const uint corner = cell / SIDE * (SIDE + 1) + cell % SIDE;
        const uint3 lower = uint3(corner, corner + 1, corner + SIDE + 1);
        const uint3 upper = uint3(corner + 1, corner + SIDE + 2, corner + SIDE + 1);
        triangles[thread] = (thread & 1) == 0 ? lower : upper;
    }
    if (thread < (SIDE + 1) * (SIDE + 1)) {
        const uint2 index = uint2(thread % (SIDE + 1), thread / (SIDE + 1));
        const float cell = patch.size / SIDE;
        float2 at = patch.corner + float2(index) * cell;
        // Before a patch is replaced by one of twice its size, every other point has moved to its neighbour.
        // As far as grid.rs takes it to be, which only knows between which heights the water stands.
        const float away = distance(float3(at, clamp(water.view.eye.z, body.heights.x, body.heights.y)), water.view.eye) / patch.size;
        const float gone = smoothstep(REACH + 1.5, 2 * REACH, away);
        at -= float2(index & 1) * cell * gone;
        at = clamp(at, body.bounds.xy, body.bounds.zw);

        const Ground ground = ground_at(body, at);
        const float detail = cell * (1 + gone) * 0.7;
        const float3 now = surface_at(body, ground, at, water.moves, water.around.seconds, detail);
        const float3 before = surface_at(body, ground, at, water.moves_before, water.seconds_before, detail);
        float4 clip = mul(water.view.clip_from_world, float4(now, 1));
        // Nothing cuts off a sea before the horizon.
        clip.z = max(clip.z, 1e-6 * clip.w);
        vertices[thread].position = clip;
        vertices[thread].at = now;
        vertices[thread].rest = at;
        vertices[thread].before = mul(water.view.clip_before, float4(before, 1)).xyw;
    }
}
