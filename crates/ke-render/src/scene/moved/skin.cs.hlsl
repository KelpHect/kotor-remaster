// Brings the vertices of a skin to where its bones are, in the space of the model.
#include "scene/vertex.hlsli"

struct Push {
    uint mesh;
    uint vertices;
    uint target;
    uint first_vertex;
    uint places;
    uint first_place;
    uint count;
};
ConstantBuffer<Push> push : register(b0);

struct Place {
    float4 rows[3];
};

[numthreads(64, 1, 1)]
void main(uint index : SV_DispatchThreadID)
{
    if (index >= push.vertices) {
        return;
    }
    const Mesh mesh = load_mesh(push.mesh);
    ByteAddressBuffer geometry = ResourceDescriptorHeap[mesh.geometry];
    ByteAddressBuffer places = ResourceDescriptorHeap[push.places];
    RWByteAddressBuffer target = ResourceDescriptorHeap[push.target];

    // The sum over all bones that pull at the vertex. One without any stays with the node of the mesh, which comes last.
    const uint3 pull = geometry.Load3(mesh.pulls + index * 12);
    const float4 weights = float4(pull.x & 0xffff, pull.x >> 16, pull.y & 0xffff, pull.y >> 16) / 65535.0;
    const uint4 joints = uint4(pull.z, pull.z >> 8, pull.z >> 16, pull.z >> 24) & 0xff;
    Place place = (Place)0;
    if (all(weights == 0)) {
        place = places.Load<Place>(push.first_place + (push.count - 1) * sizeof(Place));
    }
    for (uint i = 0; i < 4; ++i) {
        if (weights[i] > 0) {
            const Place bone = places.Load<Place>(push.first_place + joints[i] * sizeof(Place));
            for (uint row = 0; row < 3; ++row) {
                place.rows[row] += weights[i] * bone.rows[row];
            }
        }
    }

    MovedVertex vertex;
    vertex.position = transform_point(place.rows, geometry.Load<float3>(mesh.positions + index * 12));
    vertex.normal = turn_direction(place.rows, geometry.Load(mesh.surfaces + index * 12));
    vertex.along_v = NO_DIRECTION;
    vertex.against_u = NO_DIRECTION;
    if (mesh.tangents != NONE) {
        const uint2 tangents = geometry.Load2(mesh.tangents + index * 12);
        vertex.along_v = turn_direction(place.rows, tangents.x);
        vertex.against_u = turn_direction(place.rows, tangents.y);
    }
    target.Store((push.first_vertex + index) * sizeof(MovedVertex), vertex);
}
