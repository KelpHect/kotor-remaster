// What the passes that draw water know: who looks, the light, the water around, and its waves.
#ifndef KE_WATER_HLSLI
#define KE_WATER_HLSLI

#include "remaster/light.hlsli"
#include "water/light.hlsli"
#include "water/waves.hlsli"

static const uint NOTHING = 0xffffffff;

// What the passes that draw water find in b2: `WaterConstants` in surface.rs.
struct WaterConstants {
    View view;
    Light light;
    WaterAround around;
    // The sides of what the camera sees, without a far one.
    float4 planes[6];
    uint moves;
    uint moves_before;
    uint slopes;
    uint foam;
    // The picture without the water and its depth.
    uint behind;
    uint behind_depth;
    // The sky as a cube, or `NOTHING` while it is missing.
    uint sky;
    // What a mirror at the level of a body would show, its depth, and which body.
    uint mirror;
    uint mirror_depth;
    uint mirror_body;
    uint cascade_count;
    // Samplers: one that repeats and one that ends at the edges.
    uint repeats;
    uint ends;
    float seconds_before;
    // The buffer with the places where somebody has stepped into the water, where they start, and how many they are.
    uint touches;
    uint first_touch;
    uint touch_count;
    // How thick rain falls, from 0 to 1.
    float rain;
    Cascade cascades[CASCADES];
    // The mean square of the slopes that each size of the pictures no longer shows, for the four squares.
    float4 lost_slopes[7];
};
ConstantBuffer<WaterConstants> water : register(b2);

// ---- waves ----------------------------------------------------------------------------------------------------------

// How much of its waves each square keeps over this depth. A wave feels the ground at a quarter of its length and dies out
// where there is hardly any water. The waves of a square are up to a sixth as long as its side.
float4 held_by_depth(float depth)
{
    const float4 per_metre = float4(water.cascades[0].per_metre, water.cascades[1].per_metre,
                                    water.cascades[2].per_metre, water.cascades[3].per_metre);
    return smoothstep(0, 1, max(depth, 0) * per_metre * 24);
}

struct Wave {
    float3 move;
    float foam;
};

// How the surface moves at a place. `detail` is the size of what can be seen there, in metres.
Wave wave_at(uint moves, float2 at, float4 share, float detail)
{
    Texture2DArray<float4> picture = ResourceDescriptorHeap[moves];
    SamplerState repeats = SamplerDescriptorHeap[water.repeats];
    Wave wave;
    wave.move = 0;
    wave.foam = 0;
    for (uint i = 0; i < water.cascade_count; ++i) {
        const Cascade cascade = water.cascades[i];
        if (share[i] <= 0) {
            continue;
        }
        const float level = max(log2(detail * cascade.per_metre * POINTS), 0);
        const float4 texel = picture.SampleLevel(repeats, float3(place_in(cascade, at), i), level);
        wave.move += share[i] * float3(from_square(cascade, texel.xy), texel.z);
        wave.foam = max(wave.foam, share[i] * texel.w);
    }
    return wave;
}

// ---- space ----------------------------------------------------------------------------------------------------------

float3 world_at(float2 uv, float depth) { return water.view.eye + way_to(water.view, uv, depth); }

// The place on the screen from 0 to 1, and the depth.
float3 screen_at(float3 at)
{
    const float4 clip = mul(water.view.clip_from_world, float4(at, 1));
    return float3(clip.xy / clip.w * float2(0.5, -0.5) + 0.5, clip.z / clip.w);
}

#endif
