// Turns the waves from the moment 0 to the moment of the frame, and derives from their heights everything that the surface
// needs: eight real numbers for each point, packed in pairs into four complex ones.
#include "water/waves.hlsli"

struct Push {
    // Amplitudes of the waves at the moment 0: of the wave vector, and the conjugate of that of the opposite vector.
    uint amplitudes;
    uint first;
    uint second;
    uint cascades;
    // How far the clock is in the period after which everything repeats, from 0 to 1.
    float clock;
    float period;
    float depth;
    uint padding;
    // The sides of the squares in metres.
    float4 sizes;
};
ConstantBuffer<Push> push : register(b0);

// Gravity, and surface tension by density.
static const float GRAVITY = 9.81;
static const float TENSION = 7.4e-5;

float2 times(float2 a, float2 b) { return float2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x); }
float2 times_i(float2 a) { return float2(-a.y, a.x); }

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    Texture2DArray<float4> amplitudes = ResourceDescriptorHeap[push.amplitudes];
    RWTexture2DArray<float4> first = ResourceDescriptorHeap[push.first];
    RWTexture2DArray<float4> second = ResourceDescriptorHeap[push.second];

    const float4 start = amplitudes[at];
    const int2 index = int2(at.xy) - select(at.xy < POINTS / 2, 0, int(POINTS));
    const float2 k = 2 * HALF_TURN * float2(index) / push.sizes[at.z];
    const float number = length(k);
    if (number < 1e-6 || all(start == 0)) {
        first[at] = 0;
        second[at] = 0;
        return;
    }
    // Every wave swings a whole number of times in the period, so its phase is exact at any moment.
    const float frequency = sqrt((GRAVITY + TENSION * number * number) * number * tanh(min(number * push.depth, 20)));
    const float swings = round(frequency * push.period / (2 * HALF_TURN));
    float sine, cosine;
    sincos(2 * HALF_TURN * frac(swings * push.clock), sine, cosine);
    // The wave vector's own wave runs along it, the opposite one's against it.
    const float2 height = times(start.xy, float2(cosine, -sine)) + times(start.zw, float2(cosine, sine));

    // Points move towards the crests, which makes them sharp.
    const float2 way = k / number;
    const float2 east = times_i(height) * way.x;
    const float2 north = times_i(height) * way.y;
    const float2 slope_x = times_i(height) * k.x;
    const float2 slope_y = times_i(height) * k.y;
    // How much the points draw together, along the axes and across.
    const float2 draw_x = -height * k.x * way.x;
    const float2 draw_y = -height * k.y * way.y;
    const float2 draw_across = -height * k.x * way.y;

    first[at] = float4(east + times_i(north), height + times_i(draw_across));
    second[at] = float4(slope_x + times_i(slope_y), draw_x + times_i(draw_y));
}
