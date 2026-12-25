// Pictures of the surroundings, taken from some places in an area: what surfaces mirror, and the light that comes from all
// around. The structs have the same members as those in probes.rs.
#ifndef KE_PROBES_HLSLI
#define KE_PROBES_HLSLI

#include "remaster/color.hlsli"

struct ProbePlaces {
    // One cube for every probe, rougher in every smaller size.
    uint cubes;
    // The buffer with what is known of each.
    uint rows;
    uint count;
    uint linear_ends;
};

struct Probe {
    float3 position;
    // How far away to the sides it is good for something. Up and down there is no other one.
    float reach;
    // A box that is about as large as the room around it.
    float3 low;
    float unused_0;
    float3 high;
    float unused_1;
    // The light from all around, for red, green and blue in the first nine spherical harmonics.
    float4 around[9];
};

static const uint PROBE_SIZE = 128;
static const uint PROBE_LEVELS = 6;

Probe load_probe(ProbePlaces places, uint number)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[places.rows];
    return rows.Load<Probe>(number * sizeof(Probe));
}

// How far beyond the walls of its room a probe still counts for something.
static const float PROBE_EDGE = 3;

// How far a point lies outside of the space that a probe is good for.
float beyond(Probe probe, float3 at)
{
    const float3 low = float3(max(probe.low.xy, probe.position.xy - probe.reach), probe.low.z);
    const float3 high = float3(min(probe.high.xy, probe.position.xy + probe.reach), probe.high.z);
    return length(max(max(low - at, at - high), 0));
}

// How much a probe knows about a point: 1 in its room and 0 a few metres beyond.
float share_of(Probe probe, float3 at)
{
    const float share = saturate(1 - beyond(probe, at) / PROBE_EDGE);
    return share * share;
}

// The first nine spherical harmonics.
void harmonics(float3 way, out float basis[9])
{
    basis[0] = 0.282095;
    basis[1] = 0.488603 * way.y;
    basis[2] = 0.488603 * way.z;
    basis[3] = 0.488603 * way.x;
    basis[4] = 1.092548 * way.x * way.y;
    basis[5] = 1.092548 * way.y * way.z;
    basis[6] = 0.315392 * (3 * way.z * way.z - 1);
    basis[7] = 1.092548 * way.x * way.z;
    basis[8] = 0.546274 * (way.x * way.x - way.y * way.y);
}

// What a white matte surface at the probe gives back that faces `normal`.
float3 light_around(Probe probe, float3 normal)
{
    float basis[9];
    harmonics(normal, basis);
    float3 light = probe.around[0].rgb * basis[0];
    for (uint i = 1; i < 4; ++i) {
        light += probe.around[i].rgb * basis[i] * (2.0 / 3.0);
    }
    for (uint j = 4; j < 9; ++j) {
        light += probe.around[j].rgb * basis[j] * 0.25;
    }
    return max(light, 0);
}

// What a surface at `at` mirrors that comes from the direction `way`.
float3 light_from(ProbePlaces places, uint number, Probe probe, float3 at, float3 way, float roughness)
{
    // The probe stands somewhere else than the surface. What both see lies about on the sides of the box.
    const float3 inside = min(at - probe.low, probe.high - at);
    float3 seen = way;
    if (min(inside.x, min(inside.y, inside.z)) > 0) {
        const float3 steps = max((probe.high - at) / way, (probe.low - at) / way);
        const float3 hit = at + way * min(steps.x, min(steps.y, steps.z));
        seen = normalize(lerp(normalize(hit - probe.position), way, roughness * roughness));
    }
    TextureCubeArray<float4> cubes = ResourceDescriptorHeap[places.cubes];
    SamplerState ends = SamplerDescriptorHeap[places.linear_ends];
    return cubes.SampleLevel(ends, float4(seen, number), roughness * (PROBE_LEVELS - 1)).rgb;
}

#endif
