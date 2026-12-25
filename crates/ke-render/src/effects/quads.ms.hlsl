// Quads whose corners the processor has worked out.
#include "effects/quads.hlsli"

// `Corner` in quad.rs.
struct Corner {
    float3 position;
    uint color;
    float2 uv;
};

[outputtopology("triangle")]
[numthreads(GROUP_QUADS, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    out vertices Vertex vertices[GROUP_QUADS * 4],
    out indices uint3 triangles[GROUP_QUADS * 2])
{
    const uint count = min(push.count - group * GROUP_QUADS, GROUP_QUADS);
    SetMeshOutputCounts(count * 4, count * 2);
    if (thread >= count) {
        return;
    }
    ByteAddressBuffer corners = ResourceDescriptorHeap[push.corners];
    const uint first = push.first + (group * GROUP_QUADS + thread) * 4 * sizeof(Corner);
    for (uint i = 0; i < 4; ++i) {
        const Corner corner = corners.Load<Corner>(first + i * sizeof(Corner));
        const uint vertex = thread * 4 + i;
        float4 position = mul(view.clip_from_world, float4(corner.position, 1));
        if ((push.flags & FLARE) != 0) {
            // As near as anything can be, because depth is reversed.
            position.z = position.w;
        }
        vertices[vertex].position = position;
        vertices[vertex].color = float4(uint4(corner.color, corner.color >> 8, corner.color >> 16, corner.color >> 24) & 0xff) / 255;
        vertices[vertex].uv = corner.uv;
        vertices[vertex].distance = dot(corner.position - view.eye, view.forward);
    }
    triangles[thread * 2] = thread * 4 + uint3(0, 1, 2);
    triangles[thread * 2 + 1] = thread * 4 + uint3(0, 2, 3);
}
