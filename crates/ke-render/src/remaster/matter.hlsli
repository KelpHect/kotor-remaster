// How much light a surface throws back, and where to: matte and mirrored light that together are never more than what came.
#ifndef KE_MATTER_HLSLI
#define KE_MATTER_HLSLI

#include "remaster/color.hlsli"
#include "remaster/targets.hlsli"

static const float PI = 3.14159265;

// A surface seen from one side.
struct Matter {
    float3 normal;
    float3 to_eye;
    float cosine;
    // What it scatters in all directions, and what it mirrors when one looks straight at it.
    float3 matte;
    float3 mirrored;
    // What it mirrors when one looks along it.
    float edge;
    // The square of the roughness.
    float alpha;
    // For light that is the same from everywhere: the share that is mirrored.
    float3 mirrored_of_all;
    // A rough surface throws light from one small slope to the next. This gives back what one bounce loses.
    float3 again;
};

// How much of even light a surface mirrors: a factor for `mirrored` and one for `edge` (Karis 2014, after Lazarov).
float2 mirrored_shares(float roughness, float cosine)
{
    const float4 r = roughness * float4(-1, -0.0275, -0.572, 0.022) + float4(1, 0.0425, 1.04, -0.04);
    const float a = min(r.x * r.x, exp2(-9.28 * cosine)) * r.x + r.y;
    return float2(-1.04, 1.04) * a + r.zw;
}

// What a surface with this colour of a mirror gives back when one looks along it. Rough ground scatters even that, or grass and
// earth would get grey against the sun.
float edge_of(float3 mirrored, float roughness)
{
    return saturate(luminance(mirrored) * 25) * (1 - roughness * roughness);
}

// The textures of the games show how a surface looks under plain light, so what it mirrors then is in their colours already.
// That part is taken out of the matte colour, and no colour mirrors more than it has: seen from the front in even light, the
// surface has the colour of its texture. Black stays black, and grass doesn't turn grey.
Matter matter_of(Surface surface, float3 to_eye)
{
    // What the original adds to the texture isn't in its colours.
    const float3 glaze = surface.has_shine ? surface.mirrored : min(surface.mirrored, surface.albedo);
    Matter matter;
    matter.normal = surface.normal;
    matter.to_eye = to_eye;
    matter.cosine = max(abs(dot(surface.normal, to_eye)), 1e-3);
    matter.mirrored = lerp(glaze, surface.albedo, surface.metalness);
    matter.edge = edge_of(matter.mirrored, surface.roughness);
    matter.alpha = max(surface.roughness * surface.roughness, 0.002);
    const float2 shares = mirrored_shares(surface.roughness, matter.cosine);
    matter.again = 1 + matter.mirrored * (1 / max(shares.x + shares.y, 0.05) - 1);
    matter.mirrored_of_all = saturate((matter.mirrored * shares.x + matter.edge * shares.y) * matter.again);
    const float2 in_front = mirrored_shares(surface.roughness, 1);
    const float3 painted = (glaze * in_front.x + edge_of(glaze, surface.roughness) * in_front.y)
        * (1 + glaze * (1 / max(in_front.x + in_front.y, 0.05) - 1));
    matter.matte = surface.has_shine ? surface.albedo : max(surface.albedo - painted, 0) * (1 - surface.metalness);
    return matter;
}

// What comes back of a light in the direction `way`. `light` is what a white matte surface that faces it gives back, and
// `size` how large it looks: its radius divided by its distance.
float3 give_back(Matter matter, float3 way, float3 light, float size)
{
    const float n_l = saturate(dot(matter.normal, way));
    if (n_l <= 0) {
        return 0;
    }
    const float3 middle = normalize(way + matter.to_eye);
    const float n_h = saturate(dot(matter.normal, middle));
    const float v_h = saturate(dot(matter.to_eye, middle));
    const float a2 = matter.alpha * matter.alpha;
    // Something large is mirrored as a rougher surface mirrors a point, with the same light spread over more of it (Karis
    // 2013).
    const float wide = saturate(matter.alpha + size * 0.5);
    const float wide2 = wide * wide;
    const float spread = n_h * n_h * (wide2 - 1) + 1;
    const float slopes = a2 / (PI * spread * spread);
    const float seen = 0.5 / (n_l * sqrt(matter.cosine * matter.cosine * (1 - a2) + a2)
        + matter.cosine * sqrt(n_l * n_l * (1 - a2) + a2));
    const float3 share = matter.mirrored + (matter.edge - matter.mirrored) * pow(1 - v_h, 5);
    return light * n_l * (matter.matte + PI * slopes * seen * share * matter.again);
}

#endif
