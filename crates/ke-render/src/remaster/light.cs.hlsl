// Lights the solid surfaces: adds what they give back to what they give off.
#include "remaster/light.hlsli"
#include "scene/kinds.hlsli"
#include "water/light.hlsli"

// The shadows of characters and things: `ShadeConstants` in shade.rs.
struct Shade {
    // They are seen in a circle on the ground, darkest in the middle.
    float3 middle;
    float radius;
    // The texture that says how many volumes of darkness each pixel is in.
    uint counts;
    float darkness;
    // The edges are smoothed over this many pixels to each side, which lie this far apart.
    int taps;
    float apart;
};

struct Constants {
    View view;
    Light light;
    WaterAround water;
    Shade shade;
};
ConstantBuffer<Constants> pass : register(b2);

struct Push { uint picture; uint albedo; uint normal; uint matter; uint baked; uint depth; };
ConstantBuffer<Push> push : register(b0);

// The share of light that arrives in spite of the shadows. The original takes a part of the stored colour away.
float light_left(Shade shade, Texture2D<float4> baked, uint2 pixel, float3 world)
{
    if (shade.counts == 0xffffffff) {
        return 1;
    }
    Texture2D<float> counts = ResourceDescriptorHeap[shade.counts];
    const float strength = saturate(1 - distance(world.xy, shade.middle.xy) / shade.radius);
    if (strength <= 0) {
        return 1;
    }
    float dark = 0;
    float weights = 0;
    for (int y = -shade.taps; y <= shade.taps; ++y) {
        for (int x = -shade.taps; x <= shade.taps; ++x) {
            const int2 at = clamp(int2(pixel + 0.5 + float2(x, y) * shade.apart), 0, int2(pass.view.size) - 1);
            // Those who stand before the ground are in their own darkness.
            const float weight = baked[at].a > 0.5 ? exp2(-0.5 * (x * x + y * y)) : 0;
            dark += counts[at] < 0.5 ? 0 : weight;
            weights += weight;
        }
    }
    return pow(1 - shade.darkness * strength * dark / max(weights, 1e-4), 2.2);
}

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    if (any(pixel >= pass.view.size) || depths[pixel] == 0) {
        return;
    }
    Texture2D<float4> albedo = ResourceDescriptorHeap[push.albedo];
    Texture2D<float4> normal = ResourceDescriptorHeap[push.normal];
    Texture2D<float2> matter = ResourceDescriptorHeap[push.matter];
    Texture2D<float4> baked = ResourceDescriptorHeap[push.baked];
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];

    const Surface surface = unpack_surface(albedo[pixel], normal[pixel], matter[pixel]);
    const float4 around = baked[pixel];
    const float3 way = way_to(pass.view, uv_of(pass.view, pixel), depths[pixel]);
    const bool is_lightmap = around.a > 0.5;
    // In the original only the rooms get darker.
    const float left = is_lightmap ? light_left(pass.shade, baked, pixel, pass.view.eye + way) : 1;
    float3 glow = picture[pixel].rgb;
    if (surface.kind < KIND_SCREEN || surface.kind > KIND_HOLOGRAM) {
        // It is what the surface mirrors.
        glow *= left;
    }
    Light around_it = pass.light;
    around_it.sun *= left;
    float3 light =
        light_surface(around_it, pass.view, surface, glow, unpack_baked(around) * left, is_lightmap, way, pixel);
    if (pass.water.caustics != 0xffffffff) {
        const float3 world = pass.view.eye + way;
        const float detail = length(way) * pass.view.pixel;
        const WaterLight water = water_light(pass.water, world, surface.normal, pass.light.sun_way, detail);
        // The light of lightmaps comes from the sun and from all around at once.
        light *= 0.65 * water.sun + 0.35 * water.sky;
        light += surface.albedo * pass.light.sun * water.thrown;
    }
    picture[pixel] = float4(glow + light, 1);
}
