// The light on everything in a picture: the sun, the sky, and the air it goes through. The struct has the same members as
// `LightConstants` in light.rs.
#ifndef KE_LIGHT_HLSLI
#define KE_LIGHT_HLSLI

#include "remaster/matter.hlsli"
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

// The light that a surface sends to the eye. `baked` is the light from all around that a white matte surface there gives
// back; when `is_lightmap` says so, the sun is in it already.
float3 light_surface(Light light, View view, Surface surface, float3 baked, bool is_lightmap, float3 way)
{
    const Matter matter = matter_of(surface, -normalize(way));
    float3 color = baked * surface.occlusion * (matter.matte + matter.mirrored_of_all);
    if (!is_lightmap) {
        color += give_back(matter, light.sun_way, light.sun * sun_shadow(light, view.eye + way));
    }
    return color;
}

#endif
