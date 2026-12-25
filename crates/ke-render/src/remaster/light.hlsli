// The light on everything in a picture: the sun, the sky, the lamps, and the air it goes through. The struct has the same
// members as `LightConstants` in light.rs.
#ifndef KE_LIGHT_HLSLI
#define KE_LIGHT_HLSLI

#include "remaster/lamps.hlsli"
#include "remaster/matter.hlsli"
#include "remaster/probes.hlsli"
#include "remaster/view.hlsli"

struct Light {
    // The way to the sun or the moon, of length 1.
    float3 sun_way;
    float fog_near;
    // What a white matte surface that faces the sun gives back of its light.
    float3 sun;
    // 1 divided by how thick the fog is until nothing else can be seen. 0 without fog.
    float fog_density;
    // The light of the sky above, without the sun.
    float3 sky;
    // From 0 for black fog to 1 for bright fog.
    float fog_brightness;
    float3 fog;
    LampPlaces lamps;
    ProbePlaces probes;
};

// How much of the sun reaches a point, from 0 to 1.
float sun_shadow(Light light, float3 world)
{
    return 1;
}

// The light that the air adds on the way from the eye to a point, and in alpha the share that is left of the light behind
// it. `way` goes from the eye to the point.
//
// The original mixes the stored colours evenly from the start of the fog to its end. Mixed as light, bright fog would cover
// dark things too early and dark fog bright things too late, so the share follows the power of the display.
float4 fog_at(Light light, View view, float3 way)
{
    const float covered = saturate((dot(way, view.forward) - light.fog_near) * light.fog_density);
    const float share = lerp(1 - pow(1 - covered, DISPLAY), pow(covered, DISPLAY), light.fog_brightness);
    return float4(light.fog * share, 1 - share);
}

// The light that comes back from the lamps near a point.
//
// The lightmaps have the light of the area's own lamps in them already, with the shadows of the walls, and the probes show
// the lamps that one can see. So those shine only on what has no lightmap. Lamps that came later, such as the blade of a
// lightsaber, shine on everything.
float3 light_of_lamps(Light light, View view, Matter matter, bool is_lightmap, float3 way, uint2 pixel)
{
    if (light.lamps.count == 0) {
        return 0;
    }
    ByteAddressBuffer cells = ResourceDescriptorHeap[light.lamps.cells];
    const uint cell = cell_at(view, pixel, dot(way, view.forward));
    float3 color = 0;
    for (uint word = 0; word < LAMP_WORDS; ++word) {
        for (uint bits = cells.Load(cell + word * 4); bits != 0; bits &= bits - 1) {
            const NearLamp lamp = load_lamp(light.lamps, word * 32 + firstbitlow(bits));
            if (!is_lightmap || lamp.is_baked == 0) {
                const float3 to_lamp = lamp.position - view.eye - way;
                const float distance = max(length(to_lamp), 1e-3);
                // A lamp isn't a point: near by it is mirrored as something with a size.
                const float size = LAMP_SIZE * lamp.reach / distance;
                color += give_back(matter, to_lamp / distance, lamp.light * falloff(distance / lamp.reach), size);
            }
        }
    }
    return color;
}

// The light from all around at a place: what a white matte surface gives back of it, and what one sees mirrored.
struct Surroundings {
    float3 even;
    float3 mirrored;
};

// Asks the probes near by. A lightmap knows better how much light there is at a place, so it stays, and what is mirrored gets
// as bright or dark as it says.
Surroundings surroundings_of(
    Light light, View view, Matter matter, float roughness, float3 baked, bool is_lightmap, float3 way, uint2 pixel)
{
    Surroundings result;
    result.even = baked;
    result.mirrored = baked;
    if (light.probes.count == 0) {
        return result;
    }
    ByteAddressBuffer cells = ResourceDescriptorHeap[light.lamps.cells];
    const uint cell = cell_at(view, pixel, dot(way, view.forward)) + LAMP_WORDS * 4;
    const float3 at = view.eye + way;
    float3 even = 0;
    float weights = 0;
    // The two that count most, for what is mirrored.
    uint2 best = 0;
    float2 best_weights = 0;
    for (uint word = 0; word < PROBE_WORDS; ++word) {
        for (uint bits = cells.Load(cell + word * 4); bits != 0; bits &= bits - 1) {
            const uint number = word * 32 + firstbitlow(bits);
            const Probe probe = load_probe(light.probes, number);
            const float3 apart = at - probe.position;
            const float share = saturate(1 - dot(apart, apart) / (probe.reach * probe.reach));
            const float weight = share * share / (dot(apart, apart) + 1);
            even += light_around(probe, matter.normal) * weight;
            weights += weight;
            if (weight > best_weights.x) {
                best = uint2(number, best.x);
                best_weights = float2(weight, best_weights.x);
            } else if (weight > best_weights.y) {
                best.y = number;
                best_weights.y = weight;
            }
        }
    }
    if (weights > 0) {
        even /= weights;
        const float3 back = reflect(-matter.to_eye, matter.normal);
        best_weights /= best_weights.x + best_weights.y;
        float3 mirrored =
            best_weights.x * light_from(light.probes, best.x, load_probe(light.probes, best.x), at, back, roughness);
        if (best_weights.y > 0) {
            mirrored +=
                best_weights.y * light_from(light.probes, best.y, load_probe(light.probes, best.y), at, back, roughness);
        }
        if (!is_lightmap) {
            result.even = even;
        }
        // The light that a rough surface mirrors comes from everywhere, so it is as bright and has the same colour as the light
        // at the place. A smooth one shows what is there, however dark the place is.
        const float3 other = clamp(result.even / max(even, 1e-4), 0, 4);
        result.mirrored = mirrored * lerp(1, other, smoothstep(0, 0.6, roughness));
    }
    return result;
}

// The light that a surface sends to the eye. `baked` is the light from all around that a white matte surface there gives
// back; when `is_lightmap` says so, the sun and the lamps are in it already.
float3 light_surface(
    Light light, View view, Surface surface, float3 baked, bool is_lightmap, float3 way, uint2 pixel)
{
    const Matter matter = matter_of(surface, -normalize(way));
    const Surroundings around =
        surroundings_of(light, view, matter, surface.roughness, baked, is_lightmap, way, pixel);
    float3 color = (around.even * matter.matte + around.mirrored * matter.mirrored_of_all) * surface.occlusion;
    if (!is_lightmap) {
        color += give_back(matter, light.sun_way, light.sun * sun_shadow(light, view.eye + way), 0);
    }
    return color + light_of_lamps(light, view, matter, is_lightmap, way, pixel);
}

#endif
