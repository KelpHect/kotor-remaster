// What water mirrors that is neither in the picture nor in a mirror of its own: the probes near by, and beyond them the
// sky.
#ifndef KE_WATER_AROUND_HLSLI
#define KE_WATER_AROUND_HLSLI

#include "remaster/light.hlsli"

// The light from the direction `back` at the place `way` from the eye. `sky` is a cube, or nothing while it is missing.
// `rough` is the mean square of the slopes that can't be seen.
float3 light_back(Light light, View view, uint sky, uint ends, float3 way, float3 back, float rough, uint2 pixel)
{
    float3 beyond = light.sky;
    if (sky != 0xffffffff) {
        TextureCubeArray<float4> cube = ResourceDescriptorHeap[sky];
        SamplerState smooth = SamplerDescriptorHeap[ends];
        uint width, height, count, levels;
        cube.GetDimensions(0, width, height, count, levels);
        beyond = cube.SampleLevel(smooth, float4(back, 0), saturate(sqrt(rough) * 1.6) * float(levels - 1)).rgb;
    }
    float3 sum = 0;
    float weights = 0;
    if (light.probes.count > 0) {
        ByteAddressBuffer cells = ResourceDescriptorHeap[light.lamps.cells];
        const uint cell = cell_at(view, pixel, dot(way, view.forward)) + LAMP_WORDS * 4;
        const float3 at = view.eye + way;
        for (uint word = 0; word < PROBE_WORDS; ++word) {
            for (uint bits = cells.Load(cell + word * 4); bits != 0; bits &= bits - 1) {
                const uint number = word * 32 + firstbitlow(bits);
                const Probe probe = load_probe(light.probes, number);
                const float3 apart = at - probe.position;
                const float share = saturate(1 - dot(apart, apart) / (probe.reach * probe.reach));
                const float weight = share * share / (dot(apart, apart) + 1);
                if (weight > 0) {
                    sum += light_from(light.probes, number, probe, at, back, saturate(sqrt(rough) * 1.6)) * weight;
                    weights += weight;
                }
            }
        }
    }
    // At the edge of the last probe the sky takes over.
    return weights > 0 ? lerp(beyond, sum / weights, saturate(weights * 400)) : beyond;
}

#endif
