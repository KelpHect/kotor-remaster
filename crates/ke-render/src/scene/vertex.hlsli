// The vertices of parts, for every shader that draws them.
#ifndef KE_VERTEX_HLSLI
#define KE_VERTEX_HLSLI
#include "scene/scene.hlsli"

// A vertex that was moved for this frame, in the space of the model for skins. moved.rs has its size.
struct MovedVertex {
    float3 position;
    // Packed directions.
    uint normal;
    uint along_v;
    uint against_u;
};

// Where a packed direction points after a move.
uint turn_direction(float4 rows[3], uint bits)
{
    return direction_bits(transform_direction(rows, unpack_direction(bits)));
}

struct PartVertex {
    float3 world;
    // Where it was in the last frame.
    float3 world_before;
    // Of length 1, like the next two, or 0 when the file has none.
    float3 normal;
    // Along V and against U, for bump maps.
    float3 along_v;
    float3 against_u;
    float2 uv;
    float2 lightmap_uv;
};

float3 unit(float3 way)
{
    const float square = dot(way, way);
    return square > 0 ? way * rsqrt(square) : 0;
}

// `index` counts from the first vertex of the mesh.
PartVertex load_vertex(Part part, Mesh mesh, uint index)
{
    ByteAddressBuffer geometry = ResourceDescriptorHeap[NonUniformResourceIndex(mesh.geometry)];
    const uint3 surface = geometry.Load3(mesh.surfaces + index * 12);
    MovedVertex here;
    float3 before;
    if (part.moved == NONE) {
        here.position = geometry.Load<float3>(mesh.positions + index * 12);
        here.normal = surface.x;
        const bool has_tangents = mesh.tangents != NONE;
        const uint2 tangents = has_tangents ? geometry.Load2(mesh.tangents + index * 12) : NO_DIRECTION;
        here.along_v = tangents.x;
        here.against_u = tangents.y;
        before = here.position;
    } else {
        const uint place = (part.moved + index) * sizeof(MovedVertex);
        ByteAddressBuffer moved = ResourceDescriptorHeap[frame.moved];
        ByteAddressBuffer moved_before = ResourceDescriptorHeap[frame.moved_before];
        here = moved.Load<MovedVertex>(place);
        before = (part.flags & PART_HAS_PAST) != 0 ? moved_before.Load<float3>(place) : here.position;
    }
    if ((part.flags & PART_SHELL) != 0) {
        // In metres (K1 0x006a1220).
        const float3 out_there = unpack_direction(here.normal) * 0.02;
        here.position += out_there;
        before += out_there;
    }
    PartVertex vertex;
    vertex.world = transform_point(part.world, here.position);
    vertex.world_before = transform_point(part.world_before, before);
    vertex.normal = unit(transform_direction(part.world, unpack_direction(here.normal)));
    vertex.along_v = unit(transform_direction(part.world, unpack_direction(here.along_v)));
    vertex.against_u = unit(transform_direction(part.world, unpack_direction(here.against_u)));
    vertex.uv = asfloat(surface.yz);
    vertex.lightmap_uv = mesh.lightmap == NONE ? 0 : geometry.Load<float2>(mesh.lightmap + index * 8);
    return vertex;
}

#endif
