// What water does to everything around it, for the passes that draw the scene: the light below its surface, the light that it
// throws up onto walls and ceilings, and how wet the ground is.
#ifndef KE_WATER_LIGHT_HLSLI
#define KE_WATER_LIGHT_HLSLI

#include "water/body.hlsli"

// Light runs slower in water by this factor.
static const float SLOWER = 1.333;

// `WaterAround` in frame.rs, for the constants of a pass.
struct WaterAround {
    // The buffer with the bodies, and where they start in it.
    uint table;
    uint bodies;
    uint count;
    float seconds;
    // The light that the waves gather below them, and a sampler that repeats.
    uint caustics;
    uint repeats;
    // How high the surface stands under which the whole area lies.
    float ocean;
    uint unused;
    // The two squares of waves that it was made from: the X axis and 1 divided by the side in metres.
    float4 squares[2];
};

struct WaterLight {
    // What is left of the light of the sun and of the sky.
    float3 sun;
    float3 sky;
    // Light of the sun that the water throws at a surface, as a share of what the surface would give back facing the sun.
    float thrown;
    // Where the sunlight has come through the surface, or was thrown back by it. What stands between there and the sun
    // takes it away.
    float3 surface;
};

// How deep below the waves the pictures of their light lie, in shares of the side of their square. The same in caustics.rs.
static const float CAUSTIC_DEPTHS[3] = { 0.08, 0.25, 0.7 };

float caustics_of(WaterAround around, uint square, float2 at, float depth, float detail)
{
    Texture2DArray<float> pictures = ResourceDescriptorHeap[around.caustics];
    SamplerState repeats = SamplerDescriptorHeap[around.repeats];
    const float2 axis = around.squares[square].xy;
    const float per_metre = around.squares[square].z;
    const float2 uv = float2(dot(at, axis), dot(at, float2(-axis.y, axis.x))) * per_metre;
    uint width, height, layers, levels;
    pictures.GetDimensions(0, width, height, layers, levels);
    const float level = max(log2(detail * per_metre * width), 0);
    depth *= per_metre;
    const uint first = square * 3 + (depth > CAUSTIC_DEPTHS[1] ? 1 : 0);
    const float low = pictures.SampleLevel(repeats, float3(uv, first), level);
    const float high = pictures.SampleLevel(repeats, float3(uv, first + 1), level);
    const float2 ends = depth > CAUSTIC_DEPTHS[1] ? float2(CAUSTIC_DEPTHS[1], CAUSTIC_DEPTHS[2])
                                                  : float2(CAUSTIC_DEPTHS[0], CAUSTIC_DEPTHS[1]);
    const float light = lerp(low, high, saturate((depth - ends.x) / (ends.y - ends.x)));
    // Near the surface the waves had no way yet to gather it, and far below the light of many waves lies on each other.
    const float strength = min(saturate(depth / CAUSTIC_DEPTHS[0]), CAUSTIC_DEPTHS[2] / max(depth, CAUSTIC_DEPTHS[2]));
    return lerp(1, light, strength);
}

// The light that the waves gather `depth` metres below a place on the surface: 1 is as much as without waves. `detail` is the
// size of what can be seen there, in metres.
float caustics_at(WaterAround around, Body body, float2 surface, float depth, float detail)
{
    if (around.caustics == 0xffffffff) {
        return 1;
    }
    // Waves half as high gather it twice as deep.
    return caustics_of(around, 0, surface, depth * body.caustic_share.x, detail)
        * caustics_of(around, 1, surface, depth * body.caustic_share.y, detail);
}

// What the water around does to the light at a place with this normal. `detail` is the size of a pixel there, in metres.
WaterLight water_light(WaterAround around, float3 at, float3 normal, float3 sun_way, float detail)
{
    WaterLight light;
    light.sun = 1;
    light.sky = 1;
    light.thrown = 0;
    light.surface = at;
    if (at.z < around.ocean) {
        // Far below the surface only wide patterns are left, and they are faint.
        const float net = caustics_of(around, 0, at.xy, 0.3 / around.squares[0].z, detail)
            * caustics_of(around, 1, at.xy, 0.7 / around.squares[1].z, detail);
        light.sun = lerp(1, net, 0.8 * saturate(normal.z));
    }
    ByteAddressBuffer rows = ResourceDescriptorHeap[around.table];
    // How far up light that is thrown back can still be seen.
    const float HIGHEST = 7;
    for (uint i = 0; i < around.count; ++i) {
        const float4 bounds = rows.Load<float4>(around.bodies + i * sizeof(Body));
        // No `continue` and no `return` in here: with them the software adapter loses its device.
        if (all(at.xy > bounds.xy - HIGHEST) && all(at.xy < bounds.zw + HIGHEST)) {
            const Body body = load_body(around.table, around.bodies, i);
            const Ground ground = ground_at(body, at.xy);
            const float above = at.z - body.level - ground.level;
            if (above < 0 && ground.depth > 0 && ground.edge > 0) {
                // The sun comes down more steeply under water than above it.
                const float down = sqrt(1 - (1 - sun_way.z * sun_way.z) / (SLOWER * SLOWER));
                const float3 lost = body.absorption + body.scattering * (1 - body.forwards);
                light.surface = float3(at.xy + sun_way.xy / (SLOWER * down) * -above, body.level + ground.level);
                light.sun *= exp(lost * above / down) * caustics_at(around, body, light.surface.xy, -above, detail)
                    * smoothstep(0, 0.25, sun_way.z);
                light.sky *= exp(lost * above * 1.2);
            } else if (above > 0 && above < HIGHEST && sun_way.z > 0.05) {
                // The mirrored sun shines from below.
                const float facing = dot(normal, float3(sun_way.xy, -sun_way.z));
                const float2 from = at.xy + sun_way.xy / sun_way.z * above;
                const Ground there = ground_at(body, from);
                if (facing > 0 && there.depth > 0 && there.edge > 0) {
                    const float share = 0.02 + 0.98 * pow(1 - sun_way.z, 5);
                    const float fades = 1 - above / HIGHEST;
                    // A mirror bends light eight times as far as the way into the water does.
                    const float net = caustics_at(around, body, from, 8 * above, detail);
                    light.thrown = body.is_open * share * facing * net * fades * smoothstep(0, 0.3, there.edge);
                    light.surface = float3(from, body.level + there.level);
                }
            }
        }
    }
    return light;
}

// How wet the ground is at a place: 0 dry, 1 just washed over. The second number is 1 where it lies under water.
float2 wetness(WaterAround around, float3 at)
{
    float2 wet = 0;
    ByteAddressBuffer rows = ResourceDescriptorHeap[around.table];
    for (uint i = 0; i < around.count; ++i) {
        const float4 bounds = rows.Load<float4>(around.bodies + i * sizeof(Body));
        if (all(at.xy > bounds.xy - 2) && all(at.xy < bounds.zw + 2)) {
            const Body body = load_body(around.table, around.bodies, i);
            const Ground ground = ground_at(body, at.xy);
            const float deep = body.level + ground.level - at.z;
            const bool is_under = ground.depth > 0 && ground.edge > 0;
            wet = max(wet, float2(wet_at(body, at, around.seconds), is_under ? smoothstep(0, 0.05, deep) : 0));
        }
    }
    return wet;
}

#endif
