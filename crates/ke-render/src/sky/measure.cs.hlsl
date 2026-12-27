// Finds out how much of each sun can be seen: it looks at the picture all over the disc. So a leaf, a roof, a tinted window or a
// cloud weakens the glare by just as much as it covers.
#include "remaster/color.hlsli"
#include "sky/glare.hlsli"

struct Push { uint picture; uint depth; uint before; uint target; uint2 size; float seconds; };
ConstantBuffer<Push> push : register(b0);

struct Constants {
    Glare glare;
    // The light of the suns on a white wall that faces them.
    float4 lights[2];
};
ConstantBuffer<Constants> pass : register(b2);

static const uint SAMPLES = 64;

[numthreads(1, 1, 1)]
void main()
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    RWTexture2D<float4> target = ResourceDescriptorHeap[push.target];
    float bright = 0;
    for (uint i = 0; i < 2; ++i) {
        const float4 place = pass.glare.places[i];
        const float3 disc = pass.lights[i].rgb / max(place.z * place.z, 1e-9);
        const float3 full = max(shown(disc, disc), 1e-6);
        const float full_bright = luminance(full);
        float3 sum = 0;
        if (place.w > 0 && luminance(disc) > 0) {
            for (uint j = 0; j < SAMPLES; ++j) {
                const float from_middle = sqrt((j + 0.5) / SAMPLES) * 0.96;
                const float turned = j * 2.399963;
                const float2 apart = float2(cos(turned), sin(turned)) * from_middle * place.z;
                const float2 uv = place.xy + apart / pass.glare.angles;
                const float2 inside = saturate(uv);
                const int2 pixel = clamp(int2(inside * push.size), 0, int2(push.size) - 1);
                const float2 beyond = degrees((uv - inside) * pass.glare.angles);
                if (all(uv == inside)) {
                    sum += min(picture[pixel].rgb, full * 1.5);
                } else if (depths[pixel] == 0) {
                    // Just outside of the picture it still shines into the lens.
                    sum += full * exp(-dot(beyond, beyond) / 8);
                }
            }
            sum /= SAMPLES;
        }
        const float open = saturate(luminance(sum) / full_bright);
        // Of anything as dark as a wall, there is no glare.
        target[uint2(i, 0)] = open > 0.02 ? float4(min(sum / full, 1) * pass.lights[i].rgb * 3.14159265, open) : 0;
        const float2 middle = (saturate(place.xy) - 0.5) * 2;
        bright += open * saturate(luminance(disc) / 2000) * saturate(1.2 - length(middle));
    }
    // An eye takes about half a second.
    const float closed = 1 / (1 + 0.1 * bright);
    float eye = closed;
    if (push.before != 0xffffffff) {
        Texture2D<float4> before = ResourceDescriptorHeap[push.before];
        eye = lerp(closed, before[uint2(2, 0)].r, exp(-push.seconds / 0.4));
    }
    target[uint2(2, 0)] = eye;
    target[uint2(3, 0)] = 0;
}
