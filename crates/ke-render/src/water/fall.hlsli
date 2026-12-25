// What the shaders of falls hand to each other.
#include "water/around.hlsli"

struct FallConstants {
    View view;
    Light light;
    float3 foam;
    // 1 hides what is behind the water, near 0 are a few threads.
    float density;
    // The light in the room that it falls in, and 1 if it falls under the open sky instead.
    float3 room_light;
    float is_open;
    float seconds;
    // The sky as a cube.
    uint sky;
    uint behind_depth;
    uint ends;
};
ConstantBuffer<FallConstants> pass : register(b2);

struct FallVertex {
    float4 position : SV_Position;
    float3 world : WORLD;
    float3 normal : NORMAL;
    // How far along the edge, and how long the water has fallen until here.
    float2 across_and_time : WATER;
    float drop : DROP;
};
