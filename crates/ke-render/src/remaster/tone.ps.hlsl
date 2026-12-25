// From light to what the display shows.
#include "remaster/color.hlsli"

struct Push { uint picture; uint bloom; uint ends; float exposure; float bloom_share; };
ConstantBuffer<Push> push : register(b0);

// Fits light of any strength into what a display can show. Up to a bright white nothing changes, so the colours stay those
// of the games. Above it, light is pressed together and loses its colour bit by bit, as in the curve "PBR Neutral" of the
// Khronos Group.
float3 fit(float3 light)
{
    const float start = 0.76;
    const float fade = 0.15;
    const float peak = max(light.r, max(light.g, light.b));
    if (peak < start) {
        return light;
    }
    const float room = 1 - start;
    const float new_peak = 1 - room * room / (peak + room - start);
    const float white = 1 - 1 / (fade * (peak - new_peak) + 1);
    return lerp(light * (new_peak / peak), new_peak, white);
}

// Noise between -1 and 1, mostly near 0, another one for each pixel. It hides the steps between the 256 values of a colour.
float3 noise(uint2 pixel)
{
    const float2 at = pixel;
    const float a = frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))));
    const float b = frac(52.9829189 * frac(dot(at + 47.3, float2(0.06711056, 0.00583715))));
    return a - b;
}

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    Texture2D<float4> bloom = ResourceDescriptorHeap[push.bloom];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    float3 light = picture.SampleLevel(ends, uv, 0).rgb * push.exposure;
    light += bloom.SampleLevel(ends, uv, 0).rgb * push.bloom_share;
    return float4(saturate(to_stored(fit(light)) + noise(uint2(position.xy)) / 255), 1);
}
