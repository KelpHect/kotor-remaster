// A movie's picture on the display, and black around it.
#include "interface/curve.hlsli"

struct Push {
    uint picture;
    float scale;
    float2 corner;
};
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    uint2 size;
    picture.GetDimensions(size.x, size.y);
    const float2 at = (position.xy - push.corner) / push.scale;
    if (any(at < 0) || any(at >= size)) {
        return float4(0, 0, 0, 1);
    }
    return float4(read_curve(picture, at, 0, int2(size)).rgb, 1);
}
