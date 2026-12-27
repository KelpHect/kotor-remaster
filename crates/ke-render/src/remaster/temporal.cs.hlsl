// Gathers what several frames have shown of the same things into a smooth picture of the size of the display.
//
// Each frame looks at another place in its pixels. What the frames before have gathered is found again by the motion of the
// things, and mixed with the new frame. Where it can't be right, because it lies outside of what the new frame shows around the
// pixel, it is brought back to that (Karis 2014, Salvi 2016).
#include "remaster/color.hlsli"
#include "remaster/view.hlsli"

struct Push {
    uint picture;
    uint depth;
    uint motion;
    uint mask;
    // Both of the last frame, or NOTHING.
    uint before;
    uint depth_before;
    uint now;
    uint ends;
    // Of the display.
    uint2 size;
};
ConstantBuffer<Push> push : register(b0);
ConstantBuffer<View> view : register(b2);

static const uint NOTHING = 0xffffffff;

// How many whole samples a pixel remembers: when it stands still, and when it moves by a pixel or more. More are smoother, and
// what changes shows later.
static const float LONG = 24;
static const float SHORT = 10;
// By how many standard deviations of the colours around it the past may differ, when it stands still and when it moves.
static const float WIDE = 2;
static const float NARROW = 1;

// Lamps are a hundred times brighter than what is around them. Pressed together like this, they don't show steps at their edges.
float3 press(float3 light) { return light / (1 + max(light.r, max(light.g, light.b))); }
float3 release(float3 pressed) { return pressed / max(1 - max(pressed.r, max(pressed.g, pressed.b)), 1e-3); }

float3 to_ycocg(float3 c) { return float3(dot(c, float3(0.25, 0.5, 0.25)), (c.r - c.b) * 0.5, dot(c, float3(-0.25, 0.5, -0.25))); }
float3 from_ycocg(float3 c) { return float3(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z); }

// A sharp look between texels (Catmull and Rom, with five samples instead of nine as by Jimenez 2016). Alpha is a plain mean.
float4 sample_sharp(Texture2D<float4> from, SamplerState ends, float2 uv, float2 size)
{
    const float2 at = uv * size;
    const float2 middle = floor(at - 0.5) + 0.5;
    const float2 f = at - middle;
    const float2 w0 = f * (-0.5 + f * (1 - 0.5 * f));
    const float2 w1 = 1 + f * f * (-2.5 + 1.5 * f);
    const float2 w2 = f * (0.5 + f * (2 - 1.5 * f));
    const float2 w3 = f * f * (-0.5 + 0.5 * f);
    const float2 inner = w1 + w2;
    const float2 near = (middle - 1) / size;
    const float2 mid = (middle + w2 / inner) / size;
    const float2 far = (middle + 2) / size;
    const float4 center = from.SampleLevel(ends, mid, 0);
    float4 sum = float4(center.rgb, 1) * (inner.x * inner.y);
    sum += float4(from.SampleLevel(ends, float2(mid.x, near.y), 0).rgb, 1) * (inner.x * w0.y);
    sum += float4(from.SampleLevel(ends, float2(near.x, mid.y), 0).rgb, 1) * (w0.x * inner.y);
    sum += float4(from.SampleLevel(ends, float2(far.x, mid.y), 0).rgb, 1) * (w3.x * inner.y);
    sum += float4(from.SampleLevel(ends, float2(mid.x, far.y), 0).rgb, 1) * (inner.x * w3.y);
    return float4(max(sum.rgb / sum.a, 0), center.a);
}

// Whether something else hid this point in the last frame.
bool was_hidden(float2 uv, float depth, float2 uv_before, SamplerState ends)
{
    if (push.depth_before == NOTHING) {
        return false;
    }
    const float expected = mul(view.clip_before, float4(view.eye + way_to(view, uv + view.jitter, depth), 1)).w;
    Texture2D<float> depth_before = ResourceDescriptorHeap[push.depth_before];
    const float4 around = depth_before.Gather(ends, uv_before);
    const float farthest = distance_of(view, min(min(around.x, around.y), min(around.z, around.w)));
    return expected > farthest * 1.05 + 0.1;
}

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    if (any(pixel >= push.size)) {
        return;
    }
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    Texture2D<float> depth = ResourceDescriptorHeap[push.depth];
    Texture2D<float2> motion = ResourceDescriptorHeap[push.motion];
    Texture2D<float> mask = ResourceDescriptorHeap[push.mask];
    RWTexture2D<float4> now = ResourceDescriptorHeap[push.now];
    SamplerState ends = SamplerDescriptorHeap[push.ends];

    const float2 uv = (pixel + 0.5) / push.size;
    // Where this place of the display is in the drawing.
    const float2 at = (uv + view.jitter) * view.size;
    const int2 middle = floor(at);
    const int2 last = view.size - 1;
    const float2 scale = float2(push.size) / view.size;

    float4 sum = 0;
    float3 mean = 0;
    float3 square = 0;
    float nearest = -1;
    int2 nearest_at = middle;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            const int2 place = clamp(middle + int2(x, y), 0, last);
            const float3 color = to_ycocg(press(max(picture[place].rgb, 0)));
            const float2 offset = (middle + int2(x, y) + 0.5 - at) * scale;
            const float weight = exp(-2.29 * dot(offset, offset));
            sum += float4(color, 1) * weight;
            mean += color;
            square += color * color;
            // The edge of a thing moves like the thing in front.
            const float here = depth[place];
            if (here > nearest) {
                nearest = here;
                nearest_at = place;
            }
        }
    }
    mean /= 9;
    const float3 spread = sqrt(max(square / 9 - mean * mean, 0));
    const float weight = min(sum.a, 1);
    // Far away from any sample, the kernel alone would give one sample all the weight.
    const float3 color = sum.a > 1e-4 ? sum.rgb / sum.a : mean;

    const float2 moved = motion[nearest_at];
    const float2 uv_before = uv - moved;
    float3 result = color;
    float count = 0;
    if (push.before != NOTHING && all(uv_before > 0) && all(uv_before < 1) &&
        !was_hidden((nearest_at + 0.5) / view.size - view.jitter, nearest, uv_before, ends)) {
        Texture2D<float4> before = ResourceDescriptorHeap[push.before];
        const float4 gathered = sample_sharp(before, ends, uv_before, push.size);
        const float change = saturate(mask[clamp(middle, 0, last)]);
        const float speed = saturate(length(moved * push.size));
        const float3 reach = spread * lerp(lerp(WIDE, NARROW, speed), NARROW, change) + 1e-4;
        const float3 past = to_ycocg(press(gathered.rgb));
        // Towards the middle, so that the colour stays the same kind.
        const float3 away = past - mean;
        const float3 outside = abs(away) / reach;
        const float most = max(outside.x, max(outside.y, outside.z));
        const float3 fitting = most > 1 ? mean + away / most : past;
        count = min(gathered.a, lerp(lerp(LONG, SHORT, speed), 1, change));
        result = lerp(fitting, color, weight / (count + max(weight, 1e-4)));
    }
    now[pixel] = float4(release(max(from_ycocg(result), 0)), min(count + weight, LONG));
}
