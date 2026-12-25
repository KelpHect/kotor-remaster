// The vertices of parts, for every shader that draws them.
#ifndef KE_VERTEX_HLSLI
#define KE_VERTEX_HLSLI
#include "scene/scene.hlsli"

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
    const float3 position = geometry.Load<float3>(mesh.positions + index * 12);
    const uint3 surface = geometry.Load3(mesh.surfaces + index * 12);
    PartVertex vertex;
    vertex.world = transform_point(part.world, position);
    vertex.world_before = transform_point(part.world_before, position);
    vertex.normal = unit(transform_direction(part.world, unpack_direction(surface.x)));
    vertex.along_v = 0;
    vertex.against_u = 0;
    if (mesh.tangents != NONE) {
        const uint2 tangents = geometry.Load2(mesh.tangents + index * 12);
        vertex.along_v = unit(transform_direction(part.world, unpack_direction(tangents.x)));
        vertex.against_u = unit(transform_direction(part.world, unpack_direction(tangents.y)));
    }
    vertex.uv = asfloat(surface.yz);
    vertex.lightmap_uv = mesh.lightmap == NONE ? 0 : geometry.Load<float2>(mesh.lightmap + index * 8);
    return vertex;
}

#endif
