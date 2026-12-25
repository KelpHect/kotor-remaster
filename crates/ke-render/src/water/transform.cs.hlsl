// The inverse Fourier transform along the rows or the columns of the squares of waves, in place. A group does one line of 256
// points in four steps of radix 4, sorted as it goes (Stockham).
#include "water/waves.hlsli"

struct Push {
    uint first;
    uint second;
    // 0 for rows, 1 for columns.
    uint is_column;
};
ConstantBuffer<Push> push : register(b0);

static const uint STEPS = 4;
static const uint THREADS = POINTS / 4;

// Two complex numbers at each point of each texture, before and after a step.
groupshared float4 line_a[2][POINTS];
groupshared float4 line_b[2][POINTS];

float4 times(float4 a, float2 b)
{
    return float4(a.xz * b.x - a.yw * b.y, a.xz * b.y + a.yw * b.x).xzyw;
}

float4 times_i(float4 a) { return float4(-a.y, a.x, -a.w, a.z); }

void radix_4(inout float4 v[4])
{
    const float4 a = v[0] + v[2];
    const float4 b = v[0] - v[2];
    const float4 c = v[1] + v[3];
    const float4 d = times_i(v[1] - v[3]);
    v[0] = a + c;
    v[1] = b + d;
    v[2] = a - c;
    v[3] = b - d;
}

[numthreads(THREADS, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupThreadID)
{
    RWTexture2DArray<float4> first = ResourceDescriptorHeap[push.first];
    RWTexture2DArray<float4> second = ResourceDescriptorHeap[push.second];
    const uint row = group.x;
    const uint3 along = push.is_column ? uint3(0, 1, 0) : uint3(1, 0, 0);
    const uint3 origin = push.is_column ? uint3(row, 0, group.y) : uint3(0, row, group.y);

    uint i;
    for (i = 0; i < 4; ++i) {
        const uint place = thread + i * THREADS;
        line_a[0][place] = first[origin + along * place];
        line_b[0][place] = second[origin + along * place];
    }
    uint done = 1;
    for (uint step = 0; step < STEPS; ++step) {
        GroupMemoryBarrierWithGroupSync();
        const uint from = step & 1;
        const uint in_block = thread % done;
        float4 a[4];
        float4 b[4];
        for (i = 0; i < 4; ++i) {
            const uint place = thread + i * THREADS;
            float2 turn;
            sincos(2 * HALF_TURN * float(i * in_block) / float(4 * done), turn.y, turn.x);
            a[i] = times(line_a[from][place], turn);
            b[i] = times(line_b[from][place], turn);
        }
        radix_4(a);
        radix_4(b);
        const uint to = (thread / done) * done * 4 + in_block;
        for (i = 0; i < 4; ++i) {
            line_a[from ^ 1][to + i * done] = a[i];
            line_b[from ^ 1][to + i * done] = b[i];
        }
        done *= 4;
    }
    GroupMemoryBarrierWithGroupSync();
    for (i = 0; i < 4; ++i) {
        const uint place = thread + i * THREADS;
        first[origin + along * place] = line_a[0][place];
        second[origin + along * place] = line_b[0][place];
    }
}
