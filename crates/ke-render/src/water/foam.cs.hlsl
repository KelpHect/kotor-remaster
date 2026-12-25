// The pattern of foam, made once: bubbles that hang together in a net with holes, and finer ones. It repeats at its edges.
struct Push {
    uint target;
    uint size;
};
ConstantBuffer<Push> push : register(b0);

float2 hash(uint2 cell, uint seed)
{
    uint2 v = cell * uint2(1597334677, 3812015801) + seed * uint2(2798796415, 1979697957);
    v ^= v >> 15;
    v *= 2246822519;
    v += v.yx * 3266489917;
    v ^= v >> 13;
    return float2(v & 0xffffff) / 16777216.0;
}

// The distances to the nearest and to the second nearest of points that lie scattered, one in each of `cells` by `cells`
// cells.
float2 nearest(float2 uv, uint cells, uint seed)
{
    const float2 at = uv * cells;
    const int2 cell = int2(floor(at));
    float2 best = 8;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            const int2 there = cell + int2(x, y);
            const uint2 wrapped = uint2(there + int(cells)) % cells;
            const float away = distance(at, float2(there) + hash(wrapped, seed));
            best = away < best.x ? float2(away, best.x) : float2(best.x, min(best.y, away));
        }
    }
    return best;
}

// Walls between bubbles: 1 on them, 0 inside.
float walls(float2 uv, uint cells, uint seed, float width)
{
    const float2 near = nearest(uv, cells, seed);
    return 1 - smoothstep(0, width, near.y - near.x);
}

float hills(float2 uv, uint cells, uint seed)
{
    return 1 - saturate(nearest(uv, cells, seed).x);
}

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    RWTexture2DArray<float4> target = ResourceDescriptorHeap[push.target];
    float2 uv = (float2(at.xy) + 0.5) / push.size;
    // Bent, so that nothing looks like a grid.
    const float2 bend = float2(hills(uv, 5, 11), hills(uv, 5, 23)) - 0.5;
    uv += bend * 0.07;
    float value;
    if (at.z == 0) {
        const float net = walls(uv, 9, 1, 0.34) * 0.55 + walls(uv, 21, 2, 0.3) * 0.35 + walls(uv, 47, 3, 0.35) * 0.2;
        value = net * (0.55 + 0.6 * hills(uv, 6, 5));
    } else {
        value = walls(uv, 26, 7, 0.4) * 0.5 + walls(uv, 61, 8, 0.45) * 0.4 + hills(uv, 13, 9) * 0.25;
    }
    target[at] = float4(saturate(value).xxx, 1);
}
