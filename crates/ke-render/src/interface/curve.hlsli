#ifndef KE_CURVE_HLSLI
#define KE_CURVE_HLSLI

// Reads an enlarged picture along a curve through its texels (Catmull-Rom). `at` counts in texels.
//
// Colours count by their alpha, because transparent texels have any colour. Outside of `low` to `high` the texels at the
// edge go on.
float4 read_curve(Texture2D<float4> picture, float2 at, int2 low, int2 high)
{
    const float2 first = floor(at - 0.5);
    const float2 t = at - 0.5 - first;
    const float2 weights[4] = {
        t * (-0.5 + t * (1 - 0.5 * t)),
        1 + t * t * (1.5 * t - 2.5),
        t * (0.5 + t * (2 - 1.5 * t)),
        t * t * (0.5 * t - 0.5),
    };
    float4 sum = 0;
    for (int y = 0; y < 4; ++y) {
        for (int x = 0; x < 4; ++x) {
            const float4 texel = picture.Load(int3(clamp(int2(first) + int2(x, y) - 1, low, high - 1), 0));
            sum += weights[x].x * weights[y].y * texel.a * float4(texel.rgb, 1);
        }
    }
    return float4(sum.a > 0 ? saturate(sum.rgb / sum.a) : 0, sum.a);
}

#endif
