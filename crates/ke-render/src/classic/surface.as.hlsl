// Leaves out what the camera doesn't see: whole parts, then meshlets.
#include "classic/surface.hlsli"

struct Push { uint tasks; uint first_task; };
ConstantBuffer<Push> push : register(b0);

groupshared Payload payload;
groupshared bool is_seen[TASK_MESHLETS];
groupshared uint seen_count;

// Whether every triangle of a meshlet turns its back to the eye. ke-assets says how the cone is meant. It holds in the space
// of the mesh, where nothing is stretched.
bool faces_away(Meshlet meshlet, Part part)
{
    const int4 cone = int4(meshlet.cone << 24, meshlet.cone << 16, meshlet.cone << 8, meshlet.cone) >> 24;
    if (cone.w == 127) {
        return false;
    }
    const float3 way = transform_point(part.world, meshlet.sphere.xyz) - view.eye;
    // A turn and an even scale: the transposed matrix undoes the turn.
    const float scale = scale_of(part.world);
    const float3 way_in_mesh = float3(
        dot(float3(part.world[0].x, part.world[1].x, part.world[2].x), way),
        dot(float3(part.world[0].y, part.world[1].y, part.world[2].y), way),
        dot(float3(part.world[0].z, part.world[1].z, part.world[2].z), way)) / (scale * scale);
    const float4 limits = cone / 127.0;
    return dot(way_in_mesh, limits.xyz) >= limits.w * length(way_in_mesh) + meshlet.sphere.w;
}

[numthreads(TASK_MESHLETS, 1, 1)]
void main(uint thread : SV_GroupIndex, uint group : SV_GroupID)
{
    ByteAddressBuffer tasks = ResourceDescriptorHeap[push.tasks];
    const uint2 task = tasks.Load2(push.first_task + group * 8);
    const uint first = task.y & 0xffffff;
    const uint count = task.y >> 24;
    const Part part = load_part(task.x);
    const Mesh mesh = load_mesh(part.mesh);
    const float scale = scale_of(part.world);

    is_seen[thread] = thread < count && is_in_view(part.sphere.xyz, part.sphere.w);
    // The spheres and cones of meshlets hold for vertices that stay where they were made.
    if (is_seen[thread] && part.moved == NONE) {
        ByteAddressBuffer geometry = ResourceDescriptorHeap[NonUniformResourceIndex(mesh.geometry)];
        const Meshlet meshlet = geometry.Load<Meshlet>(mesh.meshlets + (first + thread) * sizeof(Meshlet));
        const Material material = load_material(part.material);
        is_seen[thread] = is_in_view(transform_point(part.world, meshlet.sphere.xyz), meshlet.sphere.w * scale)
            && ((material.flags & MATERIAL_TWO_SIDED) != 0 || !faces_away(meshlet, part));
    }
    GroupMemoryBarrierWithGroupSync();
    if (thread == 0) {
        uint seen = 0;
        for (uint i = 0; i < count; ++i) {
            if (is_seen[i]) {
                payload.meshlets[seen++] = first + i;
            }
        }
        payload.part = task.x;
        seen_count = seen;
    }
    GroupMemoryBarrierWithGroupSync();
    DispatchMesh(seen_count, 1, 1, payload);
}
