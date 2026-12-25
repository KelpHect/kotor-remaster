// The volume of darkness behind a caster: a wall for every edge between its bright and its dark side, and a fan at each end
// that closes it (K1 0x00474220, 0x004269f0, 0x00426660).
#include "scene/scene.hlsli"
#include "scene/view.hlsli"

// `Volumes` in shadows.rs.
struct Push {
    // Buffers, and where the rows of the casters and the tasks start in them.
    uint casters;
    uint first_caster;
    uint tasks;
    uint first_task;
    // Where the volumes start from, how far they reach, and the height at which they end.
    float reach;
    float3 lamp;
    float bottom;
};
ConstantBuffer<Push> push : register(b0);

// `CasterRow` in shadows.rs.
struct Caster {
    float4 world[3];
    // The lamp in the space of the triangles.
    float3 lamp;
    uint geometry;
    uint positions;
    uint faces;
};

// As `write_caster` in models.rs writes it.
struct Face {
    float4 plane;
    // 16 bits each: the three vertices, then the triangles behind the edges.
    uint pairs[3];

    uint vertex(uint number) { return pairs[number / 2] >> number % 2 * 16 & 0xffff; }
    uint neighbour(uint edge) { return vertex(edge + 3); }
};

static const uint NOBODY = 0xffff;

// How many triangles a group looks at. The same in shadows.rs.
static const uint FACES = 21;

// The edges of the walls: the vertices, 16 bits each.
groupshared uint edges[3 * FACES];
groupshared uint edge_count;

// Where a volume begins and ends on the line from the lamp through a point.
void ends_at(float3 at, out float4 near, out float4 far)
{
    const float3 way = normalize(at - push.lamp);
    // A triangle may lie farther away than the darkness reaches.
    float3 end = push.lamp + way * max(push.reach, distance(at, push.lamp));
    if (end.z < push.bottom) {
        end = lerp(push.lamp, end, (push.lamp.z - push.bottom) / (push.lamp.z - end.z));
        at.z = max(at.z, push.bottom);
    }
    near = mul(view.clip_from_world, float4(at, 1));
    far = mul(view.clip_from_world, float4(end, 1));
}

[outputtopology("triangle")]
[numthreads(FACES, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    out vertices float4 corners[2 + 4 * 3 * FACES] : SV_Position,
    out indices uint3 triangles[4 * 3 * FACES])
{
    // The number of the caster, then its first triangle and how many there are for this group.
    ByteAddressBuffer tasks = ResourceDescriptorHeap[push.tasks];
    const uint2 task = tasks.Load2(push.first_task + group * 8);
    ByteAddressBuffer casters = ResourceDescriptorHeap[push.casters];
    const Caster caster = casters.Load<Caster>(push.first_caster + task.x * sizeof(Caster));
    ByteAddressBuffer geometry = ResourceDescriptorHeap[NonUniformResourceIndex(caster.geometry)];
    if (thread == 0) {
        edge_count = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    if (thread < task.y >> 24) {
        const Face face = geometry.Load<Face>(caster.faces + ((task.y & 0xffffff) + thread) * sizeof(Face));
        const float side = dot(face.plane, float4(caster.lamp, 1));
        for (uint edge = 0; edge < 3 && side >= 0; ++edge) {
            const uint neighbour = face.neighbour(edge);
            if (neighbour != NOBODY) {
                const float4 plane = geometry.Load<float4>(caster.faces + neighbour * sizeof(Face));
                if (dot(plane, float4(caster.lamp, 1)) * side > 0) {
                    continue;
                }
            }
            uint place;
            InterlockedAdd(edge_count, 1, place);
            edges[place] = face.vertex(edge) | face.vertex((edge + 1) % 3) << 16;
        }
    }
    GroupMemoryBarrierWithGroupSync();
    SetMeshOutputCounts(edge_count == 0 ? 0 : 2 + 4 * edge_count, 4 * edge_count);
    if (thread == 0 && edge_count > 0) {
        ends_at(transform_point(caster.world, 0), corners[0], corners[1]);
    }
    for (uint i = thread; i < edge_count; i += FACES) {
        const uint first = 2 + 4 * i;
        for (uint end = 0; end < 2; ++end) {
            const uint vertex = edges[i] >> 16 * end & 0xffff;
            const float3 at = geometry.Load<float3>(caster.positions + vertex * 12);
            ends_at(transform_point(caster.world, at), corners[first + end], corners[first + 2 + end]);
        }
        triangles[4 * i] = uint3(0, first, first + 1);
        triangles[4 * i + 1] = first + uint3(1, 0, 2);
        triangles[4 * i + 2] = first + uint3(1, 2, 3);
        triangles[4 * i + 3] = uint3(first + 3, first + 2, 1);
    }
}
