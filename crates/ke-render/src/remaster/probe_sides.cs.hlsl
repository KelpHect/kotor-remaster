// Puts the six pictures around a probe into a cube. Alpha is how far away things are.
#include "remaster/view.hlsli"

struct Push {
    uint cube;
    uint3 pictures;
    uint3 more_pictures;
    uint unused;
    uint3 depths;
    uint3 more_depths;
};
ConstantBuffer<Push> push : register(b0);
// The view of the first side; the others have the same shape.
ConstantBuffer<View> view : register(b2);

static const float FAR = 1000;

// The way from the middle of a cube through a pixel of a side, in the order of Direct3D.
float3 way_through(uint side, float2 uv)
{
    const float2 at = uv * 2 - 1;
    switch (side) {
    case 0: return float3(1, -at.y, -at.x);
    case 1: return float3(-1, -at.y, at.x);
    case 2: return float3(at.x, 1, at.y);
    case 3: return float3(at.x, -1, -at.y);
    case 4: return float3(at.x, -at.y, 1);
    default: return float3(-at.x, -at.y, -1);
    }
}

[numthreads(8, 8, 1)]
void main(uint3 texel : SV_DispatchThreadID)
{
    const uint side = texel.z;
    const float3 way = way_through(side, (texel.xy + 0.5) / view.size);
    // The cameras look along the axes with Z up, those up and down with Y up.
    const float3 forward = float3(side < 2, side == 2 || side == 3, side > 3) * (side % 2 == 0 ? 1 : -1);
    const float3 up = side < 4 ? float3(0, 0, 1) : float3(0, 1, 0);
    const float3 right = cross(forward, up);
    const float2 uv = float2(dot(way, right), -dot(way, up)) * 0.5 + 0.5;
    const uint2 pixel = min(uint2(uv * view.size), view.size - 1);

    const uint pictures[6] = {
        push.pictures.x, push.pictures.y, push.pictures.z, push.more_pictures.x, push.more_pictures.y, push.more_pictures.z
    };
    const uint all_depths[6] = {
        push.depths.x, push.depths.y, push.depths.z, push.more_depths.x, push.more_depths.y, push.more_depths.z
    };
    Texture2D<float4> picture = ResourceDescriptorHeap[NonUniformResourceIndex(pictures[side])];
    Texture2D<float> depths = ResourceDescriptorHeap[NonUniformResourceIndex(all_depths[side])];
    const float depth = depths[pixel];
    // One lamp that fills a pixel must not outshine everything.
    const float3 light = min(picture[pixel].rgb, 50);
    const float away = depth == 0 ? FAR : min(distance_of(view, depth) * length(way), FAR);
    RWTexture2DArray<float4> cube = ResourceDescriptorHeap[push.cube];
    cube[texel] = float4(light, away);
}
