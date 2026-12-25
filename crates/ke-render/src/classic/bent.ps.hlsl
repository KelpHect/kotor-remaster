// The picture behind somebody who hides, out of place by as much as rings say that run to the middle of the picture
// (K1 0x00460a90, 0x004331d0).
#include "classic/surface.hlsli"

struct Push { uint tasks; uint first_task; uint behind; uint ends; };
ConstantBuffer<Push> push : register(b0);

float4 main(Vertex vertex) : SV_Target
{
    Texture2D<float4> behind = ResourceDescriptorHeap[push.behind];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    float2 size;
    behind.GetDimensions(size.x, size.y);
    const float2 place = vertex.position.xy / size;
    // The share of the picture by which it moves to the right and up.
    const float way = 0.006 * cos(25 * frame.seconds + 60 * distance(place, 0.5));
    return behind.SampleLevel(ends, place + float2(way, -way), 0);
}
