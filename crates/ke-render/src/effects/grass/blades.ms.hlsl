// Grows blades of grass on a face of the ground (K1 0x004a87c0). A face always has the same ones.
#include "effects/grass/blades.hlsli"
#include "scene/view.hlsli"

// The random numbers of the original's C library.
static const uint FACTOR = 214013;
static const uint STEP = 2531011;

// The state after some numbers.
uint skip(uint state, uint numbers)
{
    uint factor = FACTOR;
    uint step = STEP;
    uint all_factor = 1;
    uint all_step = 0;
    for (; numbers != 0; numbers >>= 1) {
        if ((numbers & 1) != 0) {
            all_factor *= factor;
            all_step = all_step * factor + step;
        }
        step *= factor + 1;
        factor *= factor;
    }
    return state * all_factor + all_step;
}

// A number from 0 to 0.9999.
float next(inout uint state)
{
    state = state * FACTOR + STEP;
    return ((state >> 16 & 0x7fff) % 10000) * 0.0001;
}

// How far the gusts push the top of a blade, now and in the last picture.
float4 bend(float3 foot, Grass grass)
{
    float2 way = 0;
    float2 way_before = 0;
    for (uint i = 0; i < grass.gust_count; ++i) {
        const Gust gust = load<Gust>(grass.gusts + i * sizeof(Gust));
        const float3 offset = foot - gust.position;
        const float3 along = abs(offset);
        const float distance = max(along.x, max(along.y, along.z));
        const float size = length(offset);
        if (distance < gust.radius && size > 0) {
            way += offset.xy / size * ((gust.radius - distance) / gust.radius * gust.strength);
            way_before += offset.xy / size * ((gust.radius - distance) / gust.radius * gust.strength_before);
        }
    }
    return float4(way, way_before);
}

[outputtopology("triangle")]
[numthreads(GROUP_BLADES, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint number : SV_GroupID,
    out vertices Vertex vertices[GROUP_BLADES * 4],
    out indices uint3 triangles[GROUP_BLADES * 2])
{
    const Grass grass = load<Grass>(0);
    const Group group = load<Group>(grass.groups + number * sizeof(Group));
    const Patch patch = load<Patch>(grass.patches + group.patch * sizeof(Patch));
    const uint count = is_in_view(patch.middle, patch.radius) ? group.blades : 0;
    SetMeshOutputCounts(count * 4, count * 2);
    if (thread >= count) {
        return;
    }
    ByteAddressBuffer faces = ResourceDescriptorHeap[grass.faces];
    const Face face = faces.Load<Face>(group.face * sizeof(Face));

    uint state = skip(face.seed, (group.first_blade + thread) * 6);
    float3 weights;
    weights.x = next(state);
    weights.y = next(state);
    weights.z = next(state);
    const float sum = weights.x + weights.y + weights.z;
    if (sum != 0) {
        weights /= sum;
    }
    const float3 foot = weights.x * face.a + weights.y * face.b + weights.z * face.c;
    const float2 light_uv = weights.x * face.light_a + weights.y * face.light_b + weights.z * face.light_c;
    const float angle = next(state) * 6.2831855;
    float pick = next(state);
    uint quarter = 0;
    for (uint i = 0; i < 4; ++i) {
        if (pick < grass.chances[i]) {
            quarter = i;
            break;
        }
        pick -= grass.chances[i];
    }
    const float2 corner = float2(quarter & 1, quarter >> 1) * 0.5;
    const float top_size = (next(state) - 0.5) * 0.4 + 1;

    const uint2 square = abs(int2(foot.xy)) & 3;
    const uint cell = square.x * 4 + square.y;
    const float2 lean = (cell & 1) == 0 ? patch.tops[cell / 2].xy : patch.tops[cell / 2].zw;
    const float2 side = float2(cos(angle), sin(angle)) * (grass.size * 0.5);
    const float4 bent = bend(foot, grass);
    const float2 left = foot.xy - side * (1 + (top_size - 1) * patch.grown) + lean + bent.xy;
    // Once it has moved, the top is as wide as the foot.
    const float2 right = patch.grown == 1 ? foot.xy + side * top_size : left + side * 2;
    const float2 lean_before = (cell & 1) == 0 ? patch.tops_before[cell / 2].xy : patch.tops_before[cell / 2].zw;
    const float2 left_before = foot.xy - side * (1 + (top_size - 1) * patch.grown_before) + lean_before + bent.zw;
    const float2 right_before = patch.grown_before == 1 ? foot.xy + side * top_size : left_before + side * 2;
    const float top = foot.z + grass.size * top_size;

    const float3 places[4] = {
        float3(foot.xy - side, foot.z), float3(foot.xy + side, foot.z), float3(right, top), float3(left, top)
    };
    const float3 places_before[4] = {
        places[0], places[1], float3(right_before, top), float3(left_before, top)
    };
    // V goes up in the picture as in the files, from the foot of the blade to its top.
    const float2 uvs[4] = { float2(0, 0), float2(0.5, 0), float2(0.5, 0.5), float2(0, 0.5) };
    for (uint vertex = 0; vertex < 4; ++vertex) {
        const uint index = thread * 4 + vertex;
        vertices[index].position = mul(view.clip_from_world, float4(places[vertex], 1));
        vertices[index].uv = corner + uvs[vertex];
        vertices[index].light_uv = light_uv;
        vertices[index].world = places[vertex];
        vertices[index].patch = group.patch;
        vertices[index].before = places_before[vertex];
    }
    triangles[thread * 2] = thread * 4 + uint3(0, 1, 2);
    triangles[thread * 2 + 1] = thread * 4 + uint3(0, 2, 3);
}
