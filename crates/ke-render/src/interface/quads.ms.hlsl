// Two triangles for every quad.
#include "interface/quads.hlsli"

[outputtopology("triangle")]
[numthreads(GROUP, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    out vertices Corner corners[4 * GROUP],
    out indices uint3 triangles[2 * GROUP],
    out primitives Which which[2 * GROUP])
{
    const uint count = min(push.count - group * GROUP, GROUP);
    SetMeshOutputCounts(4 * count, 2 * count);
    if (thread >= count) {
        return;
    }
    const uint number = group * GROUP + thread;
    const Quad quad = load_quad(number);
    for (uint i = 0; i < 4; ++i) {
        const float2 place = quad.corners[i] / push.size * 2 - 1;
        corners[4 * thread + i].position = float4(place.x, -place.y, 0, 1);
        corners[4 * thread + i].uv = quad.uv[i];
    }
    triangles[2 * thread] = 4 * thread + uint3(0, 1, 2);
    triangles[2 * thread + 1] = 4 * thread + uint3(0, 2, 3);
    which[2 * thread].quad = number;
    which[2 * thread + 1].quad = number;
}
