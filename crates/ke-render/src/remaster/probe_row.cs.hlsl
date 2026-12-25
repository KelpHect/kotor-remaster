// Works out what is known of a probe from its cube: the light from all around, and how large the room is.
#include "remaster/probes.hlsli"

struct Push { uint cube; uint rows; uint number; uint ends; float3 position; float reach; };
ConstantBuffer<Push> push : register(b0);

static const uint SIDE = 8;
static const uint LEVEL = 4;

float3 way_through(uint side, float2 at)
{
    switch (side) {
    case 0: return float3(1, -at.y, -at.x);
    case 1: return float3(-1, -at.y, at.x);
    case 2: return float3(at.x, 1, at.y);
    case 3: return float3(at.x, -1, -at.y);
    case 4: return float3(at.x, -at.y, 1);
    default: return float3(-at.x, -at.y, -1);
    }
}

[numthreads(1, 1, 1)]
void main()
{
    TextureCubeArray<float4> cube = ResourceDescriptorHeap[push.cube];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    Probe probe;
    probe.position = push.position;
    probe.reach = push.reach;
    probe.unused_0 = 0;
    probe.unused_1 = 0;
    float whole = 0;
    float walls[6];
    for (uint i = 0; i < 9; ++i) {
        probe.around[i] = 0;
    }
    for (uint side = 0; side < 6; ++side) {
        float wall = 0;
        float parts = 0;
        for (uint y = 0; y < SIDE; ++y) {
            for (uint x = 0; x < SIDE; ++x) {
                const float2 at = (float2(x, y) + 0.5) / SIDE * 2 - 1;
                const float3 way = way_through(side, at);
                const float square = dot(way, way);
                // The part of the sphere behind the pixel.
                const float part = 4 / (SIDE * SIDE * square * sqrt(square));
                const float4 texel = cube.SampleLevel(ends, float4(way, 0), LEVEL);
                float basis[9];
                harmonics(way / sqrt(square), basis);
                for (uint j = 0; j < 9; ++j) {
                    probe.around[j].rgb += texel.rgb * basis[j] * part;
                }
                whole += part;
                // How far away the wall on this side is, seen from the front.
                if (all(abs(at) < 0.7)) {
                    wall += texel.a / sqrt(square);
                    parts += 1;
                }
            }
        }
        walls[side] = max(wall / parts, 0.5);
    }
    for (uint k = 0; k < 9; ++k) {
        probe.around[k].rgb *= 12.566370614 / whole;
    }
    probe.low = push.position - float3(walls[1], walls[3], walls[5]);
    probe.high = push.position + float3(walls[0], walls[2], walls[4]);
    RWByteAddressBuffer rows = ResourceDescriptorHeap[push.rows];
    rows.Store<Probe>(push.number * sizeof(Probe), probe);
}
