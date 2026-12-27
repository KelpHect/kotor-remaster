// The light on a surface as the fixed functions of OpenGL work it out.
#ifndef KE_CLASSIC_LIGHT_HLSLI
#define KE_CLASSIC_LIGHT_HLSLI
#include "scene/scene.hlsli"

struct SurfaceLight {
    // From 0 to 1.
    float3 color;
    // The highlights of a bump map.
    float3 gloss;
};

// What a surface gives off, the light from everywhere, and at most three lamps, which fade with the square of the distance (K1
// 0x004a2a00, 0x00473900). Nothing gets brighter than 1. `eye` is only needed for highlights (K1 0x00476690).
SurfaceLight light_surface(float3 at, float3 normal, float3 eye, Part part, Material material)
{
    const Lights lights = load_lights(part.lights);
    const bool is_decal = (material.flags & MATERIAL_DECAL) != 0;
    const float3 ambient = (part.flags & PART_PLAIN) != 0 && !is_decal ? 1.0 : material.ambient;
    const float3 diffuse = material.diffuse * part.tint;
    SurfaceLight light;
    light.color = (is_decal ? 1.0 : part.glow) + lights.ambient * ambient;
    light.gloss = 0;
    for (uint i = 0; i < lights.count; ++i) {
        const Lamp lamp = lights.lamps[i];
        const float3 way = lamp.position - at;
        const float square = dot(way, way);
        const float3 color = lamp.color / (1 + lamp.quadratic * square);
        if ((lamp.flags & LAMP_AMBIENT) != 0) {
            light.color += color * ambient;
            continue;
        }
        const float3 to_lamp = way * rsqrt(max(square, 1e-12));
        light.color += color * diffuse * max(dot(normal, to_lamp), 0);
        if (any(material.specular != 0)) {
            const float3 between = normalize(to_lamp + normalize(eye - at));
            light.gloss += color * diffuse * material.specular * pow(max(dot(normal, between), 0), 8);
        }
    }
    light.color = saturate(light.color);
    return light;
}

#endif
