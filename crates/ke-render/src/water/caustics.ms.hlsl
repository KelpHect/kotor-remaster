// The light that waves gather on level ground below them. A net of triangles lies on the waves and is drawn where the light
// that comes through each point meets the ground: where triangles have become small, their light is bright.
struct Push {
    uint slopes;
    uint cascade;
    // A sampler that repeats.
    uint repeats;
    // How far a slope of 1 shifts the light, in shares of the square of waves.
    float shift;
};
ConstantBuffer<Push> push : register(b0);

// Squares along a side of the net that a group makes.
static const uint SIDE = 10;
// Squares over the waves along a side, and how many more lie beyond each edge, whose light falls inside.
static const uint SQUARES = 128;
static const uint BEYOND = 16;
static const uint GROUPS = (SQUARES + 2 * BEYOND) / SIDE;

struct Corner {
    float4 position : SV_Position;
};

struct Triangle {
    float light : LIGHT;
};

groupshared float2 places[(SIDE + 1) * (SIDE + 1)];

[outputtopology("triangle")]
[numthreads(128, 1, 1)]
void main(
    uint thread : SV_GroupIndex,
    uint group : SV_GroupID,
    out vertices Corner corners[(SIDE + 1) * (SIDE + 1)],
    out indices uint3 triangles[SIDE * SIDE * 2],
    out primitives Triangle lights[SIDE * SIDE * 2])
{
    SetMeshOutputCounts((SIDE + 1) * (SIDE + 1), SIDE * SIDE * 2);
    if (thread < (SIDE + 1) * (SIDE + 1)) {
        Texture2DArray<float4> slopes = ResourceDescriptorHeap[push.slopes];
        SamplerState repeats = SamplerDescriptorHeap[push.repeats];
        const uint2 index = uint2(group % GROUPS, group / GROUPS) * SIDE + uint2(thread % (SIDE + 1), thread / (SIDE + 1));
        const float2 rest = (float2(index) - BEYOND) / SQUARES;
        const float2 slope = slopes.SampleLevel(repeats, float3(rest, push.cascade), 1).xy;
        // Under a crest light comes together, as behind a lens.
        const float2 place = rest + slope * push.shift;
        places[thread] = place;
        corners[thread].position = float4(place.x * 2 - 1, 1 - place.y * 2, 0.5, 1);
    }
    GroupMemoryBarrierWithGroupSync();
    if (thread < SIDE * SIDE) {
        const uint corner = thread / SIDE * (SIDE + 1) + thread % SIDE;
        const uint3 halves[2] = {
            uint3(corner, corner + 1, corner + SIDE + 1),
            uint3(corner + 1, corner + SIDE + 2, corner + SIDE + 1),
        };
        for (uint i = 0; i < 2; ++i) {
            const uint3 one = halves[i];
            const float2 along = places[one.y] - places[one.x];
            const float2 across = places[one.z] - places[one.x];
            const float area = abs(along.x * across.y - along.y * across.x) * SQUARES * SQUARES;
            triangles[thread * 2 + i] = one;
            // The sun is no point, so no light is without limit.
            lights[thread * 2 + i].light = 1 / max(area, 0.04);
        }
    }
}
