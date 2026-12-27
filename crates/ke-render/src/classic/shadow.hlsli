// The circle in which shadows are seen.
#include "scene/view.hlsli"

// `Circle` in shadows.rs.
struct Push {
    // The texture that says how many volumes each pixel is in.
    uint counts;
    float3 middle;
    float radius;
    float darkness;
};
ConstantBuffer<Push> push : register(b0);

struct Corner {
    float4 position : SV_Position;
    float darkness : DARKNESS;
    float3 world : WORLD;
};

// Darkness on a share of a pixel, with the fog of the ground over it.
float4 darken(Corner corner, float share)
{
    if (share <= 0) {
        discard;
    }
    const float distance = dot(corner.world - view.eye, view.forward);
    const float fog = saturate((distance - view.fog_near) * view.fog_density);
    return float4(view.fog_color * fog, 1) * corner.darkness * share;
}
