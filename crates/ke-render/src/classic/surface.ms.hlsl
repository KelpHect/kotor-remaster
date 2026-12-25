// The triangles of one meshlet, lit at the vertices as the fixed functions of OpenGL do it.
#include "classic/surface.hlsli"
#include "scene/vertex.hlsli"

// The light that comes from a vertex: what the surface gives off, the light from everywhere, and at most three lamps, which
// fade with the square of the distance (K1 0x004a2a00, 0x00473900). Nothing gets brighter than 1.
float3 light_vertex(float3 at, float3 normal, Part part, Material material)
{
    const Lights lights = load_lights(part.lights);
    const bool is_decal = (material.flags & MATERIAL_DECAL) != 0;
    const float3 ambient = (part.flags & PART_PLAIN) != 0 && !is_decal ? 1.0 : material.ambient;
    const float3 diffuse = material.diffuse * part.tint;
    float3 light = (is_decal ? 1.0 : part.glow) + lights.ambient * ambient;
    for (uint i = 0; i < lights.count; ++i) {
        const Lamp lamp = lights.lamps[i];
        const float3 way = lamp.position - at;
        const float square = dot(way, way);
        const float angle = max(dot(normal, way) * rsqrt(max(square, 1e-12)), 0);
        light += lamp.color * (lamp.is_ambient != 0 ? ambient : diffuse * angle) / (1 + lamp.quadratic * square);
    }
    return saturate(light);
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
        vertices[thread].light = light_vertex(vertex.world, vertex.normal, part, material);
        vertices[thread].uv = vertex.uv + frac(material.scroll * frame.seconds);
        vertices[thread].lightmap_uv = vertex.lightmap_uv;
        vertices[thread].world = vertex.world;
        vertices[thread].normal = vertex.normal;
        vertices[thread].part = payload.part;
    }
}
