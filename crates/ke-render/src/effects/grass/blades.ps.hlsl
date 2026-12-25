// The colour of a blade of grass: its texture times the light of the ground it stands on, and fog.
#include "effects/grass/blades.hlsli"

// Less alpha than this isn't drawn, whatever the area says (K1 0x0078e3b0, K2 0x009f5d38).
static const float LEAST_ALPHA = 0.4;

float4 sample_texture(uint image, uint filter, float2 uv)
{
    Texture2D<float4> texels = ResourceDescriptorHeap[NonUniformResourceIndex(image)];
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(filter)];
    return texels.Sample(how, uv);
}

float4 main(Vertex vertex) : SV_Target
{
    const Grass grass = load<Grass>(0);
    const Patch patch = load<Patch>(grass.patches + vertex.patch * sizeof(Patch));
    const float4 texel = sample_texture(grass.texture, grass.texture_sampler, vertex.uv);
    const float alpha = texel.a * patch.strength;
    if (alpha <= LEAST_ALPHA) {
        discard;
    }
    float3 light = grass.light;
    if (patch.lightmap != NONE) {
        light = sample_texture(patch.lightmap, patch.lightmap_sampler, vertex.light_uv).rgb;
    }
    float3 color = texel.rgb * light;
    color = lerp(color, view.fog_color, saturate((vertex.distance - view.fog_near) * view.fog_density));
    return float4(color * alpha, alpha);
}
