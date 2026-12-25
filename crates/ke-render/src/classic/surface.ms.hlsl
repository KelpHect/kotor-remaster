// The triangles of one meshlet, lit at the vertices.
#include "classic/surface.hlsli"
#include "classic/light.hlsli"
#include "scene/vertex.hlsli"

// Where a vertex reflects the light from, as OpenGL's reflection and sphere maps have it (K1 0x0046ff70, 0x0046f780).
float3 reflection_at(PartVertex vertex, Material material)
{
    const float3 way = normalize(vertex.world - view.eye);
    const float3 mirrored = way - 2 * dot(vertex.normal, way) * vertex.normal;
    if ((material.flags & MATERIAL_BALL) == 0) {
        return mirrored;
    }
    const float3 seen = float3(dot(mirrored, view.right), dot(mirrored, view.up), 1 - dot(mirrored, view.forward));
    return float3(seen.xy / (2 * length(seen)) + 0.5, 0);
}

[outputtopology("triangle")]
[numthreads(64, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    in payload Payload payload,
    out vertices Vertex vertices[64],
    out indices uint3 triangles[126])
{
    const Part part = load_part(payload.part);
    const Mesh mesh = load_mesh(part.mesh);
    ByteAddressBuffer geometry = ResourceDescriptorHeap[NonUniformResourceIndex(mesh.geometry)];
    const Meshlet meshlet = geometry.Load<Meshlet>(mesh.meshlets + payload.meshlets[group] * sizeof(Meshlet));
    SetMeshOutputCounts(meshlet.vertex_count(), meshlet.triangle_count());

    for (uint i = thread; i < meshlet.triangle_count(); i += 64) {
        const uint corners = geometry.Load(mesh.triangles + (meshlet.first_triangle + i) * 4);
        triangles[i] = uint3(corners, corners >> 8, corners >> 16) & 0xff;
    }
    if (thread < meshlet.vertex_count()) {
        const PartVertex vertex = load_vertex(part, mesh, meshlet.first_vertex + thread);
        const Material material = load_material(part.material);
        vertices[thread].position = mul(view.clip_from_world, float4(vertex.world, 1));
        vertices[thread].light = light_surface(vertex.world, vertex.normal, view.eye, part, material).color;
        vertices[thread].uv = vertex.uv + frac(material.scroll * frame.seconds);
        vertices[thread].lightmap_uv = vertex.lightmap_uv;
        vertices[thread].world = vertex.world;
        vertices[thread].reflection = reflection_at(vertex, material);
        vertices[thread].along_v = vertex.along_v;
        vertices[thread].against_u = vertex.against_u;
        vertices[thread].normal = vertex.normal;
        vertices[thread].part = payload.part;
    }
}
