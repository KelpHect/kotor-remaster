// What one sees under water: things lose their colours and vanish with the distance, light falls in shafts, and the surface
// above is a bright window in a dark mirror.
#include "remaster/light.hlsli"
#include "water/light.hlsli"
#include "water/waves.hlsli"

struct Below {
    View view;
    WaterAround around;
    // The part of the light that is gone after a metre.
    float3 lost;
    // How high the surface stands.
    float level;
    // The light that the water itself sends to the eye from far away, looking level.
    float3 far;
    float seconds;
    // The light that comes in through the surface.
    float3 above;
    // How strong shafts of light are.
    float shafts;
    float3 sun_way;
    uint slopes;
    Cascade cascade;
    uint square;
    uint repeats;
};
ConstantBuffer<Below> pass : register(b2);

struct Push { uint picture; uint depth; };
ConstantBuffer<Push> push : register(b0);

static const uint STEPS = 14;

// Light that the waves far above have gathered into bundles, which are as wide as the waves are long.
float bundle_at(float3 at)
{
    Texture2DArray<float> pictures = ResourceDescriptorHeap[pass.around.caustics];
    SamplerState repeats = SamplerDescriptorHeap[pass.repeats];
    const float3 down = normalize(float3(pass.sun_way.xy * 0.35, 1));
    const float2 up = at.xy - down.xy / down.z * at.z;
    const float2 axis = pass.around.squares[0].xy;
    const float2 uv = float2(dot(up, axis), dot(up, float2(-axis.y, axis.x))) * pass.around.squares[0].z;
    const float wide = pictures.SampleLevel(repeats, float3(uv * 0.61 + 0.3, 2), 4);
    const float narrow = pictures.SampleLevel(repeats, float3(uv * 1.37, 1), 3);
    return pow(saturate(wide * narrow - 0.55), 2) * 2.2;
}

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    if (any(pixel >= pass.view.size)) {
        return;
    }
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    RWTexture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    const float depth = depths[pixel];
    const float3 to = way_to(pass.view, uv_of(pass.view, pixel), max(depth, 1e-6));
    const float3 way = normalize(to);
    float away = depth > 0 ? length(to) : 1000;
    float3 seen = picture[pixel].rgb;

    // The surface, where the ray meets it before anything else.
    const float to_surface = way.z > 1e-3 ? (pass.level - pass.view.eye.z) / way.z : 1e5;
    if (to_surface < away) {
        away = to_surface;
        const float2 at = pass.view.eye.xy + way.xy * to_surface;
        Texture2DArray<float4> slopes = ResourceDescriptorHeap[pass.slopes];
        SamplerState repeats = SamplerDescriptorHeap[pass.repeats];
        const float level = max(log2(to_surface * pass.view.pixel * pass.cascade.per_metre * POINTS), 0);
        const float2 slope =
            slopes.SampleLevel(repeats, float3(place_in(pass.cascade, at), pass.square), level).xy;
        const float3 normal = normalize(float3(-from_square(pass.cascade, slope), 1));
        // Seen flatter than this the surface is a mirror.
        const float3 out_there = refract(way, -normal, SLOWER);
        seen = dot(out_there, out_there) > 0 ? pass.above * (0.6 + 0.4 * out_there.z) : pass.far * 0.6;
    }

    const float3 left = exp(-pass.lost * away);
    // It is brighter above and darker below.
    const float3 water = pass.far * exp(way.z * 0.9);
    float3 color = seen * left + water * (1 - left);

    if (pass.shafts > 0) {
        const float reach = min(away, 42);
        // Steps that start elsewhere in every pixel don't show.
        const float jitter = frac(52.9829189 * frac(dot(float2(pixel), float2(0.06711056, 0.00583715))));
        float3 light = 0;
        for (uint i = 0; i < STEPS; ++i) {
            const float along = (i + jitter) / STEPS * reach;
            light += bundle_at(pass.view.eye + way * along) * exp(-pass.lost * along);
        }
        color += light / STEPS * reach * pass.far * pass.shafts * 0.12;
    }
    picture[pixel] = float4(color, 1);
}
