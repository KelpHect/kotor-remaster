// The camera of a pass. The struct has the same members as `ViewConstants` in view.rs.
#ifndef KE_VIEW_HLSLI
#define KE_VIEW_HLSLI

struct View {
    float4x4 clip_from_world;
    // The sides of what it sees: a point `p` is inside where `dot(plane, float4(p, 1)) >= 0`.
    float4 planes[6];
    float3 eye;
    float fog_near;
    float3 forward;
    // 1 divided by how thick the fog is until nothing else is visible. 0 without fog.
    float fog_density;
    float3 fog_color;
    // What is on the right and up in the picture. With `forward` they are at right angles to each other.
    float3 right;
    float3 up;
};
ConstantBuffer<View> view : register(b2);

bool is_in_view(float3 center, float radius)
{
    bool inside = true;
    for (uint i = 0; i < 6; ++i) {
        inside = inside && dot(view.planes[i], float4(center, 1)) >= -radius;
    }
    return inside;
}

#endif
