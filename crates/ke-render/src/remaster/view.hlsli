// Who looks at a picture. The structs have the same members as those in view.rs.
#ifndef KE_REMASTER_VIEW_HLSLI
#define KE_REMASTER_VIEW_HLSLI

struct View {
    // These members come first and are those of `View` in scene/view.hlsli, because the shader that leaves out what can't be
    // seen finds them there. This matrix moves the picture by less than a pixel, another way in each frame.
    float4x4 clip_from_world;
    float4 planes[6];
    float3 eye;
    float fog_near;
    float3 forward;
    float fog_density;
    float3 fog_color;
    float3 right;
    float3 up;

    // How many metres a pixel covers at a distance of one metre.
    float pixel;
    // The last frame, without that small move.
    float4x4 clip_before;
    // From clip space to the way that starts at the eye.
    float4x4 way_from_clip;
    // The small move, in shares of the picture.
    float2 jitter;
    uint2 size;
    // Textures show a picture that is this much smaller than the size of the drawing asks for.
    float mip_bias;
    // Distance along the line of sight is the first of these divided by depth plus the second.
    float2 depth_range;
};

// The place in the picture from 0 to 1, from the middle of a pixel.
float2 uv_of(View view, uint2 pixel) { return (pixel + 0.5) / view.size; }

// The way from the eye to what a pixel shows. `depth` is what the depth texture says.
float3 way_to(View view, float2 uv, float depth)
{
    const float4 way = mul(view.way_from_clip, float4(uv * float2(2, -2) + float2(-1, 1), depth, 1));
    return way.xyz / way.w;
}

// How far away it is along the line of sight, in metres.
float distance_of(View view, float depth) { return view.depth_range.x / (depth + view.depth_range.y); }

// How far a point has moved in the picture since the last frame, in shares of its size. `before` is where it was, in the
// clip space of that frame, without z.
float2 motion_of(View view, float2 pixel, float3 before)
{
    const float2 now = pixel / view.size - view.jitter;
    return now - (before.xy / before.z * float2(0.5, -0.5) + 0.5);
}

#endif
