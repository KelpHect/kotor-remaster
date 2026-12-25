// The colour of a surface: its texture times its light or lightmap, what it reflects where the texture lets it, and fog.
#include "classic/surface.hlsli"
#include "classic/light.hlsli"

float4 sample_texture(uint image, uint filter, float2 uv, float4 without)
{
    if (image == NONE) {
        return without;
    }
    Texture2D<float4> texels = ResourceDescriptorHeap[NonUniformResourceIndex(image)];
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(filter)];
    return texels.Sample(how, uv);
}

float3 sample_environment(Material material, float3 reflection)
{
    if ((material.flags & MATERIAL_BALL) != 0) {
        return sample_texture(material.environment, material.environment_sampler, reflection.xy, 0).rgb;
    }
    TextureCubeArray<float4> cube = ResourceDescriptorHeap[NonUniformResourceIndex(material.environment)];
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(material.environment_sampler)];
    return cube.Sample(how, float4(reflection, 0)).rgb;
}

float4 main(Vertex vertex) : SV_Target
{
    const Part part = load_part(vertex.part);
    const Material material = load_material(part.material);
    const float4 texel = sample_texture(material.texture, material.texture_sampler, vertex.uv, 1);
    // The alpha of the part counts under lamps only (K1 0x0046fb10).
    const bool has_lightmap = material.lightmap != NONE;
    const float alpha = has_lightmap ? texel.a : texel.a * part.alpha;
    if (alpha <= material.alpha_limit) {
        discard;
    }
    const bool is_bumpy = material.bump != NONE;
    const bool reflects = material.environment != NONE;
    float3 normal = vertex.normal;
    if (is_bumpy) {
        const float3 bump = sample_texture(material.bump, material.bump_sampler, vertex.uv, 0).rgb * 2 - 1;
        normal = vertex.along_v * bump.x + vertex.against_u * bump.y + vertex.normal * bump.z;
    }
    float3 light = vertex.light;
    float3 gloss = 0;
    if (has_lightmap) {
        light = sample_texture(material.lightmap, material.lightmap_sampler, vertex.lightmap_uv, 1).rgb;
    } else if (is_bumpy && !reflects) {
        const SurfaceLight at_pixel = light_surface(vertex.world, normalize(normal), view.eye, part, material);
        light = at_pixel.color;
        gloss = at_pixel.gloss;
    }
    float3 reflection = 0;
    if (reflects) {
        float3 way = vertex.reflection;
        if (is_bumpy) {
            const float3 to_eye = view.eye - vertex.world;
            way = 2 * dot(normal, to_eye) * normal - dot(normal, normal) * to_eye;
        }
        reflection = sample_environment(material, way);
    }

    // The colour is multiplied with how much it hides of what is behind it, and is mixed as: color + background * (1 - cover).
    float3 color;
    float cover;
    if (material.water < 1) {
        color = reflection * material.water;
        cover = material.water;
    } else if (reflects && (has_lightmap || is_bumpy)) {
        color = texel.rgb * light + reflection * (1 - texel.a);
        cover = 1;
    } else if (reflects) {
        // The texture over the reflection, both under the same light. The cards of the time did it in one pass, which leaves
        // the mixing as the texture wants it (K1 0x0046ff70), so that one that is added takes its reflection along.
        color = light * (texel.rgb * alpha + reflection * part.alpha * (1 - alpha));
        cover = 1 - (1 - alpha) * (1 - part.alpha);
    } else if (is_bumpy) {
        // The alpha of the texture says where it has no highlights.
        color = (texel.rgb * light + gloss * (1 - texel.a)) * part.alpha;
        cover = part.alpha;
    } else if ((material.flags & MATERIAL_SOLID) != 0 && !has_lightmap) {
        color = texel.rgb * light;
        cover = 1;
    } else {
        color = texel.rgb * light * alpha;
        cover = alpha;
    }
    if ((part.flags & PART_NO_FOG) == 0) {
        const float distance = dot(vertex.world - view.eye, view.forward);
        const float fog = saturate((distance - view.fog_near) * view.fog_density);
        if (material.water < 1) {
            // The fog lies over the water and what is seen through it.
            cover = lerp(cover, 1, fog);
            color = lerp(color, view.fog_color, fog);
        } else {
            color = lerp(color, view.fog_color * cover, fog);
        }
    }
    const bool adds = (material.flags & MATERIAL_ADDS) != 0 && !has_lightmap && !is_bumpy;
    return float4(color, adds ? 0 : cover);
}
