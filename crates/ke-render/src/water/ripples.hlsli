// Small things that move the surface at a place: water that flows, rings from steps, drops of rain, and water that falls in.
#include "water/water.hlsli"

struct Shape {
    float2 slope;
    // The mean square of the slopes that are too small to see.
    float rough;
    float foam;
    float height;
};

// The waves at a place, as far as a pixel shows them.
Shape shape_at(float2 at, float2 dx, float2 dy, float4 share)
{
    Texture2DArray<float4> picture = ResourceDescriptorHeap[water.slopes];
    SamplerState repeats = SamplerDescriptorHeap[water.repeats];
    Shape shape;
    shape.slope = 0;
    shape.rough = 0;
    shape.foam = 0;
    shape.height = 0;
    for (uint i = 0; i < water.cascade_count; ++i) {
        if (share[i] > 0) {
            const Cascade cascade = water.cascades[i];
            const float2 along_x = place_in(cascade, dx);
            const float2 along_y = place_in(cascade, dy);
            const float4 texel = picture.SampleGrad(repeats, float3(place_in(cascade, at), i), along_x, along_y);
            shape.slope += share[i] * from_square(cascade, texel.xy);
            shape.foam = max(shape.foam, share[i] * texel.z);
            shape.height += share[i] * texel.w;
            // The sampler blends along the longer side of the pixel, so the shorter one says what is lost.
            const float wide = sqrt(max(dot(along_x, along_x), dot(along_y, along_y))) * POINTS;
            const float narrow = sqrt(min(dot(along_x, along_x), dot(along_y, along_y))) * POINTS;
            const float level = clamp(log2(max(max(narrow, wide / 8), 1e-3)), 0, 5.99);
            const float lost =
                lerp(water.lost_slopes[uint(level)][i], water.lost_slopes[uint(level) + 1][i], frac(level));
            shape.rough += share[i] * share[i] * lost;
        }
    }
    return shape;
}

// Seconds for which a ripple is carried along before a new one takes its place.
static const float CARRIED = 3.0;

// The waves on water that flows. Two sets are carried along and take turns, so that neither is ever torn far.
Shape flowing_at(float2 at, float2 dx, float2 dy, float4 share, float2 flow, float seconds)
{
    const float turn = frac(seconds / CARRIED);
    const float other = frac(turn + 0.5);
    const float weight = abs(turn * 2 - 1);
    const Shape a = shape_at(at - flow * (turn - 0.5) * CARRIED, dx, dy, share);
    const Shape b = shape_at(at - flow * (other - 0.5) * CARRIED + 7.7, dx, dy, share);
    // Two mixed at half strength would be flatter than one.
    const float keep = 1 / sqrt(weight * weight + (1 - weight) * (1 - weight));
    Shape shape;
    shape.slope = lerp(a.slope, b.slope, weight) * keep;
    shape.rough = lerp(a.rough, b.rough, weight);
    shape.foam = max(a.foam, b.foam);
    shape.height = lerp(a.height, b.height, weight) * keep;
    return shape;
}

// Rings that run out from where somebody has stepped: the slope, and foam of the splash.
float3 rings_at(float2 at)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[water.touches];
    float2 slope = 0;
    float foam = 0;
    for (uint i = 0; i < water.touch_count; ++i) {
        // `Touch` in touches.rs: place, time and strength.
        const float4 touch = rows.Load<float4>(water.first_touch + i * 16);
        const float age = water.around.seconds - touch.z;
        const float2 way = at - touch.xy;
        const float away = length(way);
        const float front = away - age * 0.7;
        if (age > 0 && front < 0.3) {
            const float width = 0.05 + 0.1 * age;
            const float ring = sin(front * 24) * exp(-front * front / (2 * width * width)) * exp(-1.1 * age);
            slope += way / max(away, 0.03) * ring * touch.w * 0.45 * smoothstep(0, 0.12, away);
            foam = max(foam, touch.w * exp(-away * away / (0.03 + 0.05 * age)) * exp(-3 * age));
        }
    }
    return float3(slope, foam);
}

// Rings of raindrops. Every cell of a grid has its own drops.
float2 rain_at(float2 at, float seconds)
{
    float2 slope = 0;
    for (uint layer = 0; layer < 3; ++layer) {
        const float2 place = at * (2.3 + layer * 0.9) + layer * float2(17.3, 5.1);
        const float2 cell = floor(place);
        const float own = hash(cell + 3.1);
        const float period = 0.5 + 0.5 * own;
        const float turn = seconds / period + own * 9;
        const float number = floor(turn);
        const float age = (turn - number) * period;
        const float2 drop = 0.3 + 0.4 * float2(hash(cell + number * 1.7), hash(cell.yx + number * 2.3 + 5));
        const float2 way = place - cell - drop;
        const float away = length(way);
        const float front = away - age * 0.55;
        const float falls = hash(cell + number * 0.77 + 1.3) < water.rain ? 1 : 0;
        const float ring = sin(front * 60) * exp(-front * front * 500) * exp(-5 * age) * smoothstep(0.42, 0.3, away);
        slope += way / max(away, 0.02) * ring * falls;
    }
    return slope * 0.5;
}

// Bumps that come up and spread where water falls in.
float2 boil_at(float2 at, float seconds)
{
    const float2 slow = at * 3.1 + float2(0, seconds * 1.7);
    const float2 fast = at * 7.3 - float2(seconds * 2.1, 0);
    const float2 step = float2(0.09, 0);
    const float here = noise(slow) + 0.5 * noise(fast);
    const float2 beside = float2(noise(slow + step.xy) + 0.5 * noise(fast + step.xy),
                                 noise(slow + step.yx) + 0.5 * noise(fast + step.yx));
    return (beside - here) / step.x * 0.28;
}
