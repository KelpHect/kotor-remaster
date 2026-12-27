// Everything that stands in the sky. The struct has the same members as `HeavenConstants` in pass.rs.
#ifndef KE_HEAVEN_HLSLI
#define KE_HEAVEN_HLSLI

#include "remaster/color.hlsli"
#include "remaster/view.hlsli"
#include "sky/air.hlsli"
#include "sky/glare.hlsli"

struct Heaven {
    Air air;
    // The ways to the suns and moons, and half their width in radians.
    float4 ways[4];
    // Their light above the air on a white wall that faces them, times what the eye makes of it. The last number is how much
    // brighter the sky is shown than it is.
    float4 lights[4];
    // The axis around which the stars turn, and how far they have.
    float3 pole;
    float turned;
    // How bright the stars are.
    float stars;
    uint has_discs;
};

// The place of something far away in the picture, in pixels. The third number is above 0 when it is before the eye.
float3 place_of(View view, float3 way)
{
    const float4 clip = mul(view.clip_from_world, float4(way, 0));
    return float3((clip.xy / clip.w * float2(0.5, -0.5) + 0.5) * view.size, clip.w);
}

// The light of a sun's disc at a pixel: how much of the pixel it covers is in alpha.
//
// The disc is laid out on the picture as it would look in its middle, so it stays round near the edges, where a wide lens
// would draw it as an egg. Near the horizon the air lifts its lower edge more than its upper one, which makes it flat, and
// each height has the colour of the air that its light went through.
float4 sun_disc(Heaven heaven, View view, uint source, float2 pixel)
{
    const float3 way = heaven.ways[source].xyz;
    const float radius = heaven.ways[source].w;
    const float3 middle = place_of(view, way);
    if (middle.z <= 0 || luminance(heaven.lights[source].rgb) <= 0) {
        return 0;
    }
    const float2 apart = (pixel - middle.xy) * view.pixel;
    if (dot(apart, apart) > 1.7 * radius * radius + 9 * view.pixel * view.pixel) {
        return 0;
    }
    const float3 above = place_of(view, normalize(way + float3(0, 0, 0.01)));
    const float2 up = normalize(above.xy - middle.xy + float2(0, -1e-4));
    const float height = degrees(asin(clamp(way.z, -1, 1)));
    const float seen = height + degrees(dot(apart, up));
    // Where it really is that one sees there.
    const float rise = seen - lifted(heaven.air, seen) - (height - lifted(heaven.air, height));
    const float2 on_disc = float2(dot(apart, float2(-up.y, up.x)), radians(rise)) / radius;
    const float from_middle = length(on_disc);
    const float soft = max(view.pixel / radius, 0.1);
    const float cover = saturate((1 - from_middle) / soft + 0.5) * saturate(radians(seen) / view.pixel + 0.5);
    if (cover <= 0) {
        return 0;
    }
    // Its edge is darker, blue light more than red: one sees higher and cooler gas there.
    const float3 darker = float3(0.45, 0.6, 0.76);
    const float facing = sqrt(saturate(1 - from_middle * from_middle));
    const float3 limb = (1 - darker * (1 - facing)) / (1 - darker / 3);
    const float3 through =
        has_air(heaven.air) ? air_through(heaven.air, heaven.air.radius + EYE_HEIGHT, sin(radians(max(seen, 0)))) : 1;
    const float3 light = heaven.lights[source].rgb * through / (radius * radius);
    return float4(shown(light * limb, light), cover);
}

float random(uint3 cell, uint salt)
{
    uint3 v = cell * uint3(1664525, 22695477, 1103515245) + salt * 1013904223 + uint3(3, 7, 11);
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v ^= v >> 16;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return (v.x >> 8) / 16777216.0;
}

// The stars: about nine thousand on the whole sky, with as many faint ones for each bright one as there are in our own. Their
// light is spread over a pixel or a little more, so they neither flicker nor grow with the size of the picture.
float3 stars(Heaven heaven, View view, float3 way)
{
    // Turned with the sky.
    const float3 pole = heaven.pole;
    const float sine = sin(-heaven.turned);
    const float cosine = cos(-heaven.turned);
    const float3 turned = way * cosine + cross(pole, way) * sine + pole * dot(pole, way) * (1 - cosine);
    const float3 size = abs(turned);
    const uint axis = size.x > size.y && size.x > size.z ? 0 : size.y > size.z ? 1 : 2;
    const float3 flat = axis == 0 ? turned.yzx : axis == 1 ? turned.zxy : turned;
    const float side = flat.z < 0 ? 1 : 0;
    static const float CELLS = 128;
    const float2 at = (flat.xy / abs(flat.z) * 0.5 + 0.5) * CELLS;
    float3 light = 0;
    // A star near the edge of its cell reaches into the next one.
    const int2 first = int2(floor(at - 0.5));
    for (int i = 0; i < 4; ++i) {
        const int2 cell = first + int2(i & 1, i >> 1);
        if (any(cell < 0) || any(cell >= int(CELLS))) {
            continue;
        }
        const uint3 name = uint3(cell, axis * 2 + side);
        if (random(name, 0) > 0.09) {
            continue;
        }
        const float2 place = (cell + float2(random(name, 1), random(name, 2))) / CELLS * 2 - 1;
        float3 star = normalize(float3(place, flat.z < 0 ? -1 : 1));
        const float3 seen = normalize(flat);
        const float3 apart = star - seen;
        const float spread = max(view.pixel * 0.7, 2e-4);
        const float near = dot(apart, apart) / (2 * spread * spread);
        if (near > 12) {
            continue;
        }
        const float magnitude = max(6.5 + log10(max(random(name, 3), 1e-5)) / 0.51, -1);
        const float strength = 8e-11 * pow(10, -0.4 * magnitude) / (2 * AIR_PI * spread * spread);
        const float heat = random(name, 4);
        const float3 color = lerp(float3(1.25, 0.95, 0.65), float3(0.8, 0.98, 1.35), heat);
        light += color * strength * exp(-near);
    }
    return light * heaven.stars;
}

// All light that comes from a direction of the sky.
float3 light_of_sky(Heaven heaven, View view, float3 way, float2 pixel)
{
    float3 light = 0;
    if (way.z > -0.01) {
        light = stars(heaven, view, way);
    }
    if (has_air(heaven.air)) {
        light *= air_through(heaven.air, heaven.air.radius + EYE_HEIGHT, max(way.z, 0)) * saturate(way.z * 200);
        for (uint i = 0; i < SOURCES; ++i) {
            if (any(heaven.lights[i].rgb > 0)) {
                const float3 to_source = heaven.ways[i].xyz;
                float apart = length(way - to_source);
                const float3 middle = place_of(view, to_source);
                if (heaven.has_discs != 0 && middle.z > 0) {
                    // Like the disc, the glow close to it stays round where a wide lens would stretch it.
                    const float on_picture = length(pixel - middle.xy) * view.pixel;
                    apart = lerp(on_picture, apart, smoothstep(0.1, 0.6, apart));
                }
                const float3 sky = sky_from(heaven.air, i, to_source, way, cos(apart));
                light += heaven.lights[i].rgb * heaven.lights[i].a * sky;
            }
        }
    }
    // Close to a low sun the sky is so bright that the disc wouldn't stand out from it on a display.
    light /= 1 + 0.45 * max(light.r, max(light.g, light.b));
    if (heaven.has_discs != 0) {
        for (uint i = 0; i < 2; ++i) {
            const float4 disc = sun_disc(heaven, view, i, pixel);
            // The air before it shines, too.
            light += disc.rgb * disc.a;
        }
    }
    return light;
}

#endif
