// Draws the triangles of a fall.
#include "water/fall.hlsli"

struct Push { uint corners; uint triangles; };
ConstantBuffer<Push> push : register(b0);

// `Corner` in falls.rs.
struct Corner {
    float3 place;
    float across;
    float3 normal;
    float falls_for;
    float drop;
};

static const uint GROUP = 42;

[outputtopology("triangle")]
[numthreads(126, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    out vertices FallVertex vertices[GROUP * 3],
    out indices uint3 triangles[GROUP])
{
    const uint count = min(push.triangles - group * GROUP, GROUP);
    SetMeshOutputCounts(count * 3, count);
    if (thread < count) {
        triangles[thread] = uint3(0, 1, 2) + thread * 3;
    }
    if (thread < count * 3) {
        ByteAddressBuffer rows = ResourceDescriptorHeap[push.corners];
        const Corner corner = rows.Load<Corner>((group * GROUP * 3 + thread) * sizeof(Corner));
        FallVertex vertex;
        vertex.position = mul(pass.view.clip_from_world, float4(corner.place, 1));
        vertex.world = corner.place;
        vertex.normal = corner.normal;
        vertex.across_and_time = float2(corner.across, corner.falls_for);
        vertex.drop = corner.drop;
        vertices[thread] = vertex;
    }
}
