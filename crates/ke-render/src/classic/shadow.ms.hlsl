// Nine triangles around the middle, which is the darkest place.
#include "classic/shadow.hlsli"

static const uint SECTORS = 9;

[outputtopology("triangle")]
[numthreads(1, 1, 1)]
void main(out vertices Corner corners[SECTORS + 2], out indices uint3 triangles[SECTORS])
{
    SetMeshOutputCounts(SECTORS + 2, SECTORS);
    for (uint i = 0; i < SECTORS + 2; ++i) {
        float3 world = push.middle;
        if (i > 0) {
            float2 way;
            sincos(radians((i - 1) * 360.0 / SECTORS), way.y, way.x);
            world.xy += way * push.radius;
        }
        corners[i].position = mul(view.clip_from_world, float4(world, 1));
        corners[i].darkness = i == 0 ? push.darkness : 0;
        corners[i].world = world;
    }
    for (uint sector = 0; sector < SECTORS; ++sector) {
        triangles[sector] = uint3(0, sector + 1, sector + 2);
    }
}
