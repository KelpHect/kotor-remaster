// Halves a picture with a wide and soft filter, so that small lights don't flicker (Jimenez 2014).
#include "remaster/color.hlsli"

struct Push { uint from; uint to; uint2 size; uint ends; uint is_first; float exposure; };
ConstantBuffer<Push> push : register(b0);

// Of the picture itself only what is brighter than a white wall in full light: lamps and glints.
float3 light_at(Texture2D<float4> from, SamplerState ends, float2 uv)
{
    const float3 light = from.SampleLevel(ends, uv, 0).rgb;
    if (push.is_first == 0) {
        return light;
    }
    const float3 shown = max(light * push.exposure, 0);
    const float bright = luminance(shown);
    return min(shown * (max(bright - 1, 0) / max(bright, 1e-4)), 100);
}

// Four samples around a place. In the first step a bright one counts less, or a single pixel would light up its surroundings.
float4 weighed(float3 a, float3 b, float3 c, float3 d, float weight)
{
    const float3 mean = (a + b + c + d) / 4;
    const float share = push.is_first != 0 ? weight / (1 + luminance(mean)) : weight;
    return float4(mean * share, share);
}

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    if (any(pixel >= push.size)) {
        return;
    }
    Texture2D<float4> from = ResourceDescriptorHeap[push.from];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    RWTexture2D<float3> to = ResourceDescriptorHeap[push.to];
    const float2 step = 0.5 / push.size;
    const float2 uv = (pixel + 0.5) / push.size;
    float3 outer[9];
    for (uint i = 0; i < 9; ++i) {
        outer[i] = light_at(from, ends, uv + (float2(i % 3, i / 3) - 1) * 2 * step);
    }
    float3 inner[4];
    for (uint j = 0; j < 4; ++j) {
        inner[j] = light_at(from, ends, uv + (float2(j % 2, j / 2) * 2 - 1) * step);
    }
    float4 sum = weighed(inner[0], inner[1], inner[2], inner[3], 0.5);
    sum += weighed(outer[0], outer[1], outer[3], outer[4], 0.125);
    sum += weighed(outer[1], outer[2], outer[4], outer[5], 0.125);
    sum += weighed(outer[3], outer[4], outer[6], outer[7], 0.125);
    sum += weighed(outer[4], outer[5], outer[7], outer[8], 0.125);
    to[pixel] = sum.rgb / sum.a;
}
