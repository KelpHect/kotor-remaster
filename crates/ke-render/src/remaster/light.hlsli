// The light on everything in a picture: the sun, the sky, the lamps, and the air it goes through. The struct has the same
// members as `LightConstants` in light.rs.
#ifndef KE_LIGHT_HLSLI
#define KE_LIGHT_HLSLI

#include "remaster/grid.hlsli"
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
    // The sine of the angle over which the painted land goes over into the sky.
    float land_fade;
    // The colour of the fog as it is stored.
    float3 fog;
    LampPlaces lamps;
    GridPlaces grid;
    ProbePlaces probes;
    // The light on the land that the original has painted on its sky, and the sine of the height up to which it is kept.
    float4 land;
};

// How much of the sun reaches a point, from 0 to 1.
float sun_shadow(Light light, float3 world)
{
    return 1;
}

// How much the fog covers at the end of a way from the eye, from 0 to 1.
float fog_share(Light light, View view, float3 way)
{
    return saturate((dot(way, view.forward) - light.fog_near) * light.fog_density);
}

// What the eye gets of light that comes through the fog, with that of the fog itself. The original mixes stored colours
// evenly.
float3 through_fog(Light light, float share, float3 color) { return to_light(lerp(to_stored(color), light.fog, share)); }

// The light before it went through the fog. Where the fog covers everything nothing of it is known.
float3 before_fog(Light light, float share, float3 color)
{
    return to_light(max(to_stored(color) - light.fog * share, 0) / max(1 - share, 0.02));
}

// The light from all around at a place.
struct Surroundings {
    // What a white matte surface gives back of it.
    float3 even;
    // What one sees mirrored.
    float3 mirrored;
    // How much of the sun arrives.
    float sun;
};

// Asks the lightmap, or the grid of light for what has none, and the probes near by for what is mirrored. The first two know
// how much light there is at a place, so what is mirrored gets as bright or dark as they say.
//
// `baked` is the light of the lightmap, or that which the game gives a thing.
Surroundings surroundings_of(
    Light light, View view, Matter matter, float roughness, float3 baked, bool is_lightmap, float3 way, uint2 pixel)
{
    const float3 at = view.eye + way;
    Surroundings result;
    result.even = baked;
    result.sun = 1;
    const bool has_grid = !is_lightmap && light.grid.size.x > 0;
    if (is_lightmap) {
        // What the lightmap has beyond the light of the sky came from the sun or a lamp.
        const float sun = luminance(light.sun) * saturate(dot(matter.normal, light.sun_way));
        result.sun = saturate(luminance(baked - light.sky) / max(sun, 1e-3));
    } else if (has_grid) {
        const GridLight here = light_in_room(light.grid, at, matter.normal);
        result.even = here.even;
        result.sun = here.sun;
    }
    result.mirrored = result.even;
    if (light.probes.count == 0) {
        return result;
    }
    ByteAddressBuffer cells = ResourceDescriptorHeap[light.lamps.cells];
    const uint cell = cell_at(view, pixel, dot(way, view.forward)) + LAMP_WORDS * 4;
    float3 even = 0;
    float weights = 0;
    // The two that count most, for what is mirrored.
    uint2 best = 0;
    float2 best_weights = 0;
    float known = 0;
    for (uint word = 0; word < PROBE_WORDS; ++word) {
        for (uint bits = cells.Load(cell + word * 4); bits != 0; bits &= bits - 1) {
            const uint number = word * 32 + firstbitlow(bits);
            const Probe probe = load_probe(light.probes, number);
            const float share = share_of(probe, at);
            const float3 apart = at - probe.position;
            const float weight = share / (dot(apart, apart) + 1);
            known = max(known, share);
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
        if (!is_lightmap && !has_grid) {
            result.even = lerp(baked, even, known);
        }
        // What is mirrored gets as bright and has the same colour as the light at the place. Only glass and the like show what
        // is there, however dark the place is.
        const float3 other = clamp(result.even / max(even, 1e-4), 0, 4);
        mirrored *= lerp(1, other, smoothstep(0, 0.2, roughness));
        // Beyond the rooms that a probe sees nobody knows what is mirrored.
        result.mirrored = lerp(result.even, mirrored, known);
    }
    return result;
}

// The light that comes back from the lamps near a point.
struct LampLight {
    float3 color;
    // What is mirrored of the area's own lamps.
    float3 glint_of_baked;
};

// How much brighter the light of the room makes a thing at most than it is in the original.
static const float MOST_OF_ROOM = 1.25;

// The most that a thing shows of them, as a share of the light at its place. Nobody knows whether something stands between.
static const float MOST_GLINT = 0.3;

// The light of the area's own lamps is in the lightmaps already, and the probes show the lamps that a floor mirrors. Lamps
// that came later, such as the blade of a lightsaber, shine on everything.
LampLight light_of_lamps(Light light, View view, Matter matter, bool is_lightmap, float3 way, uint2 pixel)
{
    LampLight result;
    result.color = 0;
    result.glint_of_baked = 0;
    if (light.lamps.count == 0) {
        return result;
    }
    ByteAddressBuffer cells = ResourceDescriptorHeap[light.lamps.cells];
    const uint cell = cell_at(view, pixel, dot(way, view.forward));
    Matter mirror = matter;
    mirror.matte = 0;
    for (uint word = 0; word < LAMP_WORDS; ++word) {
        for (uint bits = cells.Load(cell + word * 4); bits != 0; bits &= bits - 1) {
            const NearLamp lamp = load_lamp(light.lamps, word * 32 + firstbitlow(bits));
            const bool is_baked = lamp.is_baked != 0;
            if (!(is_lightmap && is_baked)) {
                const float3 to_lamp = lamp.position - view.eye - way;
                const float distance = max(length(to_lamp), 1e-3);
                const float3 to = to_lamp / distance;
                const float3 arriving = lamp.light * falloff(distance / lamp.reach);
                // A lamp isn't a point: near by it is mirrored as something with a size.
                const float3 glint = give_back(mirror, to, arriving, LAMP_SIZE * lamp.reach / distance);
                if (is_baked) {
                    result.glint_of_baked += glint;
                } else {
                    result.color += arriving * saturate(dot(matter.normal, to)) * matter.matte + glint;
                }
            }
        }
    }
    return result;
}

// The light that a surface sends to the eye besides `glow`, which it shows already. `baked` is the light from all around that
// a white matte surface there gives back; when `is_lightmap` says so, the sun and the lamps are in it already.
float3 light_surface(
    Light light, View view, Surface surface, float3 glow, float3 baked, bool is_lightmap, float3 way, uint2 pixel)
{
    Matter matter = matter_of(surface, -normalize(way));
    const Surroundings around =
        surroundings_of(light, view, matter, surface.roughness, baked, is_lightmap, way, pixel);
    const LampLight lamps = light_of_lamps(light, view, matter, is_lightmap, way, pixel);
    const float3 sun = light.sun * around.sun * sun_shadow(light, view.eye + way);
    float3 even = around.even;
    if (!is_lightmap) {
        // Nothing gets darker than in the original, whose light has that of the sun and of its lamps in it. The room makes it
        // brighter, but keeps its colour, which is that of tinted glass, too. A thing without such light has that of the room.
        even += sun * saturate(dot(matter.normal, light.sun_way));
        const float bright = luminance(baked);
        const float more = clamp(luminance(even) / max(bright, 1e-4), 1, MOST_OF_ROOM);
        even = lerp(even, baked * more, saturate(bright * 20));
    }
    // The original lights everything like chalk, and its textures were painted for that. So nothing gets darker than there, even
    // when only a dark corner is mirrored in it.
    const float3 least = surface.has_shine ? 0 : even * (surface.albedo - matter.matte);
    float3 mirrored = around.mirrored * matter.mirrored_of_all;
    if (!is_lightmap) {
        // Dark glass and dim metal stay so under a bright sky, and keep the colour of their light.
        const float most_mirrored = 0.5 * luminance(even);
        const float share = luminance(mirrored) / max(luminance(mirrored) + most_mirrored, 1e-5);
        mirrored = share * 0.5 * even;
    }
    mirrored = max(mirrored, least);
    // Where the original mirrors a picture, what is really around shows only when it is brighter.
    const float3 instead = surface.has_shine && !is_lightmap ? glow + even * surface.albedo : glow;
    mirrored *= saturate(1 - luminance(instead) / max(luminance(mirrored), 1e-5));
    const float most = MOST_GLINT * luminance(even);
    const float3 glint = lamps.glint_of_baked * most / max(luminance(lamps.glint_of_baked) + most, 1e-5);
    float3 color = (even * matter.matte + mirrored) * surface.occlusion + lamps.color + glint;
    // Only the mirror image of the sun is missing now.
    matter.matte = 0;
    return color + give_back(matter, light.sun_way, sun, 0);
}

#endif
