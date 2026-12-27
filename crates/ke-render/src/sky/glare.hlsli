// The light that a lens or an eye spreads around a sun. The struct has the same members as `GlareConstants` in glare.rs.
#ifndef KE_GLARE_HLSLI
#define KE_GLARE_HLSLI

struct Glare {
    // The places of the two suns in the picture, from 0 to 1, half their width in radians, and whether they are before the eye.
    float4 places[2];
    // The width and height of the picture in radians, as they are in its middle.
    float2 angles;
    // How much there is of it. 1 is a good lens.
    float strength;
    // The texture of `measure.cs.hlsl`. None without a sky of ours.
    uint measured;
};

// What the picture shows of light as bright as a sun's disc, which is tens of thousands. As on a photograph, it ends at the
// brightest that there is, and the more light there is beyond that, the more it bleaches: red over orange and yellow to
// white. `hue` is the colour that it has all over. The glare is made from the true light.
float3 shown(float3 light, float3 hue)
{
    static const float most = 5;
    const float strongest = max(light.r, max(light.g, light.b));
    const float3 pure = max(hue / max(max(hue.r, max(hue.g, hue.b)), 1e-9), 1e-4);
    return pow(pure, 1 / (1 + 0.06 * log2(1 + strongest / most))) * (most * strongest / (most + strongest));
}

// The share of a sun's light that comes out at an angle beside it, for each part of the sphere.
//
// Light bends at the edge of the opening, which falls with the third power of the angle, more for red than for blue; dust and
// the glass itself scatter light, which falls with the second (the glare function of the CIE has the same two parts). Both
// together are about half a per cent. The straight sides of an opening of nine blades send some of it into fine rays.
float3 spread_of(float2 apart, float radius, float open)
{
    const float2 angle = degrees(apart);
    const float square = dot(angle, angle);
    // A sun isn't a point. What is left of it behind leaves is nearly one.
    const float width = max(degrees(radius) * sqrt(max(open, 0.02)), 0.12);
    const float soft = square + width * width;
    const float3 bent = float3(1.15, 1, 0.84) * 0.16 / (soft * sqrt(soft));
    const float3 dust = 0.2 / soft;
    const float away = sqrt(square);
    const float turned = atan2(angle.y, angle.x) + 0.3;
    // Right beside the disc the light runs out softly, so that nowhere there is an edge.
    const float close = 1.4 * exp(-max(away - 0.8 * width, 0) / (0.45 * width)) / soft;
    // No opening is quite even, so no two rays are alike.
    float ray = 0;
    const float counts[2] = { 18, 7 };
    for (uint i = 0; i < 2; ++i) {
        const float at = (turned + i) / 6.2831853 * counts[i];
        const float number = floor(at + 0.5);
        const float beside = (at - number) / counts[i] * 6.2831853 * away;
        const float thick = 0.15 * width + 0.007 * away;
        const float uneven = frac(sin(number * 12.9898 + i * 4.1) * 43.7);
        const float reach = 2 + 9 * uneven * uneven;
        ray += 0.22 * uneven * exp(-beside * beside / (thick * thick) - away / reach) * smoothstep(0, 4 * width, away);
    }
    return (bent + dust + close + ray / soft) * exp(-away / 14);
}

// What is to be added to the picture at a place from 0 to 1.
float3 glare_at(Glare glare, float2 uv)
{
    if (glare.measured == 0xffffffff) {
        return 0;
    }
    Texture2D<float4> measured = ResourceDescriptorHeap[glare.measured];
    float3 light = 0;
    for (uint i = 0; i < 2; ++i) {
        const float4 sun = measured[uint2(i, 0)];
        if (sun.a > 0) {
            light += sun.rgb * spread_of((uv - glare.places[i].xy) * glare.angles, glare.places[i].z, sun.a);
        }
    }
    return light * glare.strength;
}

// How much an eye closes when it looks into a sun: a share of the light.
float eye_at(Glare glare)
{
    if (glare.measured == 0xffffffff) {
        return 1;
    }
    Texture2D<float4> measured = ResourceDescriptorHeap[glare.measured];
    return measured[uint2(2, 0)].r;
}

#endif
