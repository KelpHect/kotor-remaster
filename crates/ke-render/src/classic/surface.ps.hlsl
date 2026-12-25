// The colour of a surface: its texture times its light or lightmap, what it reflects where the texture lets it, and fog.
#include "classic/surface.hlsli"

float4 sample_texture(uint image, uint filter, float2 uv, float4 without)
{
    if (image == NONE) {
        return without;
    }
    Texture2D<float4> texels = ResourceDescriptorHeap[NonUniformResourceIndex(image)];
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(filter)];
    return texels.Sample(how, uv);
}

float4 main(Vertex vertex) : SV_Target
{
    const Part part = load_part(vertex.part);
    const Material material = load_material(part.material);
    const float4 texel = sample_texture(material.texture, material.texture_sampler, vertex.uv, 1);
    float alpha = texel.a * part.alpha;
    if (alpha <= material.alpha_limit) {
        discard;
    }
    float3 color;
    if (material.lightmap != NONE) {
        color = texel.rgb * sample_texture(material.lightmap, material.lightmap_sampler, vertex.lightmap_uv, 1).rgb;
    } else {
        color = texel.rgb * vertex.light;
    }
    if ((part.flags & PART_NO_FOG) == 0) {
        const float distance = dot(vertex.world - view.eye, view.forward);
        color = lerp(color, view.fog_color, saturate((distance - view.fog_near) * view.fog_density));
    }
    // The rest is mixed as: colour + background * (1 - alpha).
    if ((material.flags & MATERIAL_SOLID) != 0) {
        return float4(color, 1);
    }
    return float4(color * alpha, (material.flags & MATERIAL_ADDS) != 0 ? 0 : alpha);
}
