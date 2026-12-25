// What the solid surfaces in the picture are made of, as the textures of targets.rs hold it.
#ifndef KE_TARGETS_HLSLI
#define KE_TARGETS_HLSLI

// How light plays with a surface beyond its colour and roughness. `Kind` in targets.rs.
static const uint KIND_PLAIN = 0;

struct Surface {
    // The share of light that comes back, for red, green and blue.
    float3 albedo;
    // The share of the light from all around that reaches it.
    float occlusion;
    float3 normal;
    // From 0, a mirror, to 1.
    float roughness;
    float metalness;
    uint kind;
};

// A direction as two numbers from 0 to 1: an octahedron folded onto a square.
float2 pack_direction(float3 way)
{
    way /= abs(way.x) + abs(way.y) + abs(way.z);
    const float2 folded = (1 - abs(way.yx)) * select(way.xy >= 0, 1, -1);
    return (way.z >= 0 ? way.xy : folded) * 0.5 + 0.5;
}

float3 unpack_square(float2 square)
{
    square = square * 2 - 1;
    float3 way = float3(square, 1 - abs(square.x) - abs(square.y));
    const float fold = max(-way.z, 0);
    way.xy -= select(way.xy >= 0, fold, -fold);
    return normalize(way);
}

float4 pack_albedo(Surface surface) { return float4(sqrt(surface.albedo), surface.occlusion); }

// Twelve bits for each half of the direction and eight for the roughness.
float4 pack_normal(Surface surface)
{
    const uint2 square = uint2(pack_direction(surface.normal) * 4095 + 0.5);
    return float4(uint3(square.x >> 4, (square.x & 15) << 4 | square.y >> 8, square.y & 255) / 255.0, surface.roughness);
}

float2 pack_matter(Surface surface) { return float2(surface.metalness, surface.kind / 255.0); }

Surface unpack_surface(float4 albedo, float4 normal, float2 matter)
{
    const uint3 bytes = uint3(normal.xyz * 255 + 0.5);
    Surface surface;
    surface.albedo = albedo.rgb * albedo.rgb;
    surface.occlusion = albedo.a;
    surface.normal = unpack_square(uint2(bytes.x << 4 | bytes.y >> 4, (bytes.y & 15) << 8 | bytes.z) / 4095.0);
    surface.roughness = normal.a;
    surface.metalness = matter.x;
    surface.kind = uint(matter.y * 255 + 0.5);
    return surface;
}

// The light from all around, which files give with 8 bits for what a display shows. Not brighter than 1.
float4 pack_baked(float3 light, bool is_lightmap) { return float4(sqrt(saturate(light)), is_lightmap ? 1 : 0); }
float3 unpack_baked(float4 baked) { return baked.rgb * baked.rgb; }

#endif
