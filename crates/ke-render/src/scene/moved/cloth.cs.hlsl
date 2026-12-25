// Lets cloth and hair swing on springs, in the space of their node (K1 0x00484290).
#include "scene/vertex.hlsli"

struct Push {
    uint mesh;
    uint vertices;
    uint target;
    uint states;
    uint first_vertex;
    uint cloths;
    uint cloth;
};
ConstantBuffer<Push> push : register(b0);

// `ClothRow` in cloth.rs.
struct Cloth {
    float4 carry[3];
    float3 wind;
    uint steps;
    uint starts;
    float fraction;
    float displacement;
    float tightness;
    float period;
};

// A vertex after the last step and the one before. moved.rs has its size.
struct Swing {
    float3 position;
    float3 velocity;
    float3 before;
};

static const float STEP = 1 / 60.0;

[numthreads(64, 1, 1)]
void main(uint index : SV_DispatchThreadID)
{
    if (index >= push.vertices) {
        return;
    }
    const Mesh mesh = load_mesh(push.mesh);
    ByteAddressBuffer geometry = ResourceDescriptorHeap[mesh.geometry];
    ByteAddressBuffer cloths = ResourceDescriptorHeap[push.cloths];
    RWByteAddressBuffer states = ResourceDescriptorHeap[push.states];
    RWByteAddressBuffer target = ResourceDescriptorHeap[push.target];
    const Cloth cloth = cloths.Load<Cloth>(push.cloth);
    const float3 rest = geometry.Load<float3>(mesh.positions + index * 12);
    const uint state = (push.first_vertex + index) * sizeof(Swing);

    // How hard its spring holds a vertex, from 0 to 255. The harder, the less far it may go, but those with 0 are fixed.
    const float hold = geometry.Load<float>(mesh.pulls + index * 4);
    const float reach = (1 - hold / 255) * cloth.displacement;
    Swing swing = { rest, float3(0, 0, 0), rest };
    if (cloth.starts == 0 && hold != 0) {
        swing = states.Load<Swing>(state);
    }
    for (uint step = 0; step < cloth.steps && hold != 0; ++step) {
        swing.before = swing.position;
        if (step == 0) {
            // It stays where it was in the world while its node goes on.
            swing.position = transform_point(cloth.carry, swing.position);
            swing.velocity = transform_direction(cloth.carry, swing.velocity);
        }
        swing.velocity += (rest - swing.position) * (0.5 * cloth.tightness * STEP * hold)
            - swing.velocity * (1.5 * cloth.period * STEP);
        swing.position += swing.velocity * STEP + cloth.wind * reach;
        swing.position = clamp(swing.position, rest - reach, rest + reach);
    }
    states.Store(state, swing);

    const uint3 surface = geometry.Load3(mesh.surfaces + index * 12);
    MovedVertex vertex;
    vertex.position = lerp(swing.before, swing.position, cloth.fraction);
    vertex.normal = surface.x;
    const uint2 tangents = mesh.tangents != NONE ? geometry.Load2(mesh.tangents + index * 12) : NO_DIRECTION;
    vertex.along_v = tangents.x;
    vertex.against_u = tangents.y;
    target.Store((push.first_vertex + index) * sizeof(MovedVertex), vertex);
}
