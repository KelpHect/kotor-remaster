// From light to what the display shows.
#include "remaster/color.hlsli"
#include "sky/glare.hlsli"

struct Push { uint picture; uint bloom; uint ends; float exposure; float bloom_share; float sharpness; };
ConstantBuffer<Push> push : register(b0);
ConstantBuffer<Glare> glare : register(b2);

// Fits light of any strength into what a display can show. Up to a bright white nothing changes, so the colours stay those
// of the games. Above it, light is pressed together and loses its colour bit by bit, as in the curve "PBR Neutral" of the
// Khronos Group.
float3 fit(float3 light)
{
    const float start = 0.76;
    const float fade = 0.12;
    const float peak = max(light.r, max(light.g, light.b));
    if (peak < start) {
        return light;
    }
    const float room = 1 - start;
    const float new_peak = 1 - room * room / (peak + room - start);
    // It bleaches as on film: red over orange and yellow to white, and not to pink.
    const float kept = 1 / (fade * (peak - new_peak) + 1);
    return pow(max(light / peak, 1e-4), kept) * new_peak;
}

// Noise between -1 and 1, mostly near 0, another one for each pixel. It hides the steps between the 256 values of a colour.
float3 noise(uint2 pixel)
{
    const float2 at = pixel;
    const float a = frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))));
    const float b = frac(52.9829189 * frac(dot(at + 47.3, float2(0.06711056, 0.00583715))));
    return a - b;
}

// Light of any strength between 0 and 1, in steps that look about even.
float3 press(float3 light) { return sqrt(light / (1 + max(light.r, max(light.g, light.b)))); }

// The light at a place, with more contrast to what is around it. It never gets brighter or darker than all of that, so there
// are no seams along edges (AMD's "Robust Contrast Adaptive Sharpening").
float3 sharp_light(Texture2D<float4> picture, SamplerState ends, float2 uv)
{
    const float3 middle = picture.SampleLevel(ends, uv, 0).rgb;
    if (push.sharpness <= 0) {
        return middle;
    }
    float2 size;
    picture.GetDimensions(size.x, size.y);
    const float2 step = 1 / size;
    const float3 up = press(picture.SampleLevel(ends, uv - float2(0, step.y), 0).rgb);
    const float3 down = press(picture.SampleLevel(ends, uv + float2(0, step.y), 0).rgb);
    const float3 left = press(picture.SampleLevel(ends, uv - float2(step.x, 0), 0).rgb);
    const float3 right = press(picture.SampleLevel(ends, uv + float2(step.x, 0), 0).rgb);
    const float3 least = min(min(up, down), min(left, right));
    const float3 most = max(max(up, down), max(left, right));
    const float3 to_least = least / max(4 * most, 1e-4);
    const float3 to_most = (1 - most) / min(4 * least - 4, -1e-4);
    const float3 share = max(-to_least, to_most);
    // More than this makes seams.
    const float lobe = clamp(max(share.r, max(share.g, share.b)), -0.1875, 0) * push.sharpness;
    const float3 pressed = saturate((lobe * (up + down + left + right) + press(middle)) / (4 * lobe + 1));
    const float3 square = pressed * pressed;
    return square / max(1 - max(square.r, max(square.g, square.b)), 1e-3);
}

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    Texture2D<float4> bloom = ResourceDescriptorHeap[push.bloom];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    float3 light = sharp_light(picture, ends, uv) * push.exposure;
    light += glare_at(glare, uv) * push.exposure;
    light *= eye_at(glare);
    light += bloom.SampleLevel(ends, uv, 0).rgb * push.bloom_share;
    return float4(saturate(to_stored(fit(light)) + noise(uint2(position.xy)) / 255), 1);
}
