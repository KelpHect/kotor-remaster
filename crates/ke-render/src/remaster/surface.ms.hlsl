// The triangles of one meshlet, now and in the last frame.
#include "remaster/surface.hlsli"

[outputtopology("triangle")]
[numthreads(64, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    in payload Payload payload,
    out vertices SurfaceVertex vertices[64],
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
        vertices[thread].position = mul(pass.view.clip_from_world, float4(vertex.world, 1));
        vertices[thread].uv = vertex.uv + frac(material.scroll * frame.seconds);
        vertices[thread].lightmap_uv = vertex.lightmap_uv;
        vertices[thread].world = vertex.world;
        vertices[thread].normal = vertex.normal;
        vertices[thread].along_v = vertex.along_v;
        vertices[thread].against_u = vertex.against_u;
        vertices[thread].before = mul(pass.view.clip_before, float4(vertex.world_before, 1)).xyw;
        vertices[thread].part = payload.part;
    }
}
