// What the solid surfaces in the picture are made of, as the textures of targets.rs hold it.
#ifndef KE_TARGETS_HLSLI
#define KE_TARGETS_HLSLI

struct Surface {
    // The share of light that comes back, for red, green and blue.
    float3 albedo;
    // The share of the light from all around that reaches it.
    float occlusion;
    float3 normal;
    // From 0, a mirror, to 1.
    float roughness;
    float metalness;
    // The share of light that it mirrors from the front, unless it is metal. Less than a tenth, but for `has_shine`.
    float mirrored;
    // The number of a `SurfaceKind`.
    uint kind;
    // Whether fog covers it.
    bool has_fog;
    // Whether the original adds the picture of an environment to its lit texture. The light that it shows already has that
    // picture, and `mirrored` is the share of light that is as bright as the picture on average.
    bool has_shine;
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

// With shine the first number is how much it mirrors. Otherwise the lower half is for what isn't metal: how much
// it mirrors. The upper half is for metal.
float2 pack_matter(Surface surface)
{
    const float share = surface.has_shine ? surface.mirrored : surface.metalness > 0 ? 0.5 + 0.5 * surface.metalness : min(surface.mirrored, 0.0999) * 5;
    return float2(share, (surface.kind | (surface.has_shine ? 64 : 0) | (surface.has_fog ? 0 : 128)) / 255.0);
}

Surface unpack_surface(float4 albedo, float4 normal, float2 matter)
{
    const uint3 bytes = uint3(normal.xyz * 255 + 0.5);
    Surface surface;
    surface.albedo = albedo.rgb * albedo.rgb;
    surface.occlusion = albedo.a;
    surface.normal = unpack_square(uint2(bytes.x << 4 | bytes.y >> 4, (bytes.y & 15) << 8 | bytes.z) / 4095.0);
    surface.roughness = normal.a;
    const uint number = uint(matter.y * 255 + 0.5);
    surface.has_shine = (number & 64) != 0;
    surface.metalness = surface.has_shine ? 0 : max(matter.x * 2 - 1, 0);
    surface.mirrored = surface.has_shine ? matter.x : surface.metalness > 0 ? 0.04 : matter.x / 5;
    surface.kind = number & 63;
    surface.has_fog = number < 128;
    return surface;
}

// The light from all around, which files give with 8 bits for what a display shows. Not brighter than 1.
float4 pack_baked(float3 light, bool is_lightmap) { return float4(sqrt(saturate(light)), is_lightmap ? 1 : 0); }
float3 unpack_baked(float4 baked) { return baked.rgb * baked.rgb; }

#endif
