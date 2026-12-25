// The colour of a quad, multiplied with its alpha, and how much it covers of what is behind it.
#include "interface/quads.hlsli"
#include "interface/curve.hlsli"

// Letters that are larger than in their picture. Their edges are as sharp as the display can show them.
float4 read_letter(Texture2D<float4> picture, float2 uv, Quad quad)
{
    uint2 size;
    picture.GetDimensions(size.x, size.y);
    const float2 ends[2] = { quad.uv[0] * size, quad.uv[2] * size };
    // The next letter begins right beside this one.
    const int2 low = int2(round(min(ends[0], ends[1])));
    const int2 high = int2(round(max(ends[0], ends[1])));
    float4 color = read_curve(picture, uv * size, low, high);
    const float enlarged = distance(quad.corners[0], quad.corners[1]) / abs(ends[1].y - ends[0].y);
    color.a = saturate((color.a - 0.5) * enlarged + 0.5);
    return color;
}

float4 main(Corner corner, Which which) : SV_Target
{
    const Quad quad = load_quad(which.quad);
    const float2 place = corner.position.xy;
    if (any(place < quad.clip_low) || any(place >= quad.clip_high)) {
        discard;
    }
    if (quad.picture_sampler == STAGE) {
        // It is as large as its place, and its colours are multiplied with its alpha already.
        Texture2D<float4> stage = ResourceDescriptorHeap[push.stage];
        return stage[uint2(place - quad.corners[0])];
    }
    float4 color = float4(quad.color & 0xff, quad.color >> 8 & 0xff, quad.color >> 16 & 0xff, quad.color >> 24) / 255.0;
    if (quad.picture != NONE) {
        Texture2D<float4> picture = ResourceDescriptorHeap[NonUniformResourceIndex(quad.picture)];
        if (quad.picture_sampler == SHARP) {
            color *= read_letter(picture, corner.uv, quad);
        } else {
            SamplerState picture_sampler = SamplerDescriptorHeap[NonUniformResourceIndex(quad.picture_sampler)];
            color *= picture.SampleLevel(picture_sampler, corner.uv, 0);
        }
    }
    return float4(color.rgb * color.a, color.a * quad.covers);
}
