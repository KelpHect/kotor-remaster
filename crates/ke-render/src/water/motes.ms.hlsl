// Small things that float in the water around the eye. They lie in a box that repeats, so there are always some.
#include "remaster/light.hlsli"
#include "water/body.hlsli"

struct Motes {
    View view;
    float3 drift;
    float seconds;
    float3 light;
    float level;
};
ConstantBuffer<Motes> pass : register(b2);

static const uint GROUP = 32;
static const float SIDE = 9;

struct Mote {
    float4 position : SV_Position;
    float2 corner : CORNER;
    float3 light : LIGHT;
};

[outputtopology("triangle")]
[numthreads(GROUP, 1, 1)]
void main(uint thread : SV_GroupIndex, uint group : SV_GroupID, out vertices Mote corners[GROUP * 4], out indices uint3 triangles[GROUP * 2])
{
    SetMeshOutputCounts(GROUP * 4, GROUP * 2);
    const float number = group * GROUP + thread;
    const float3 seed = float3(hash(float2(number, 1)), hash(float2(number, 2)), hash(float2(number, 3)));
    const float t = pass.seconds;
    // They drift with the water, sink a little and sway.
    const float3 sway = 0.12 * sin(t * (0.3 + seed.yzx * 0.4) + seed.zxy * 40);
    const float3 place = seed * SIDE + pass.drift * t + float3(0, 0, -0.02 * t * (1 + seed.x)) + sway;
    const float3 at = pass.view.eye + (frac((place - pass.view.eye) / SIDE) - 0.5) * SIDE;
    const float3 way = at - pass.view.eye;
    const float away = length(way);

    // Never smaller than a pixel, but fainter instead.
    const float size = 0.0025 + 0.005 * seed.z * seed.z;
    const float shown = max(size, away * pass.view.pixel * 0.75);
    const float faint = (size * size) / (shown * shown);
    const float strength = faint * smoothstep(0.3, 0.9, away) * smoothstep(SIDE * 0.5, SIDE * 0.3, away) * (at.z < pass.level ? 1 : 0);
    const float3 right = normalize(cross(way, float3(0, 0, 1)));
    const float3 up = normalize(cross(right, way));
    for (uint i = 0; i < 4; ++i) {
        const float2 corner = float2(i & 1, i >> 1) * 2 - 1;
        Mote mote;
        mote.position = mul(pass.view.clip_from_world, float4(at + (right * corner.x + up * corner.y) * shown, 1));
        mote.corner = corner;
        mote.light = pass.light * strength * (0.5 + seed.x);
        corners[thread * 4 + i] = mote;
    }
    triangles[thread * 2] = uint3(0, 1, 2) + thread * 4;
    triangles[thread * 2 + 1] = uint3(2, 1, 3) + thread * 4;
}
