// Makes a cube from pictures of its six sides, in one of its sizes, and the more blurred the smaller it is.
struct Push {
    uint target;
    uint size;
    // How far around a direction is mixed: the tangent of the angle.
    float blur;
    uint ends;
    uint4 sides;
    uint2 more_sides;
};
ConstantBuffer<Push> push : register(b0);

static const uint TAPS = 48;

// The direction into which a texel looks, as Direct3D orders the sides of a cube.
float3 way_of(uint side, float2 uv)
{
    const float2 at = uv * 2 - 1;
    const float3 ways[6] = {
        float3(1, -at.y, -at.x), float3(-1, -at.y, at.x), float3(at.x, 1, at.y),
        float3(at.x, -1, -at.y), float3(at.x, -at.y, 1), float3(-at.x, -at.y, -1),
    };
    return normalize(ways[side]);
}

// What the cameras saw in a direction. They look along X, -X, Y, -Y, Z and -Z; up is Z, and Y for the last two.
float3 seen(float3 way)
{
    const float3 size = abs(way);
    uint side;
    float3 forward;
    if (size.x >= size.y && size.x >= size.z) {
        side = way.x > 0 ? 0 : 1;
        forward = float3(way.x > 0 ? 1 : -1, 0, 0);
    } else if (size.y >= size.z) {
        side = way.y > 0 ? 2 : 3;
        forward = float3(0, way.y > 0 ? 1 : -1, 0);
    } else {
        side = way.z > 0 ? 4 : 5;
        forward = float3(0, 0, way.z > 0 ? 1 : -1);
    }
    const float3 up = side < 4 ? float3(0, 0, 1) : float3(0, 1, 0);
    const float2 uv = float2(dot(way, cross(forward, up)), -dot(way, up)) / dot(way, forward) * 0.5 + 0.5;
    Texture2D<float4> picture = ResourceDescriptorHeap[NonUniformResourceIndex(
        side < 4 ? push.sides[side] : push.more_sides[side - 4])];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    return min(picture.SampleLevel(ends, uv, 0).rgb, 50);
}

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    if (any(at.xy >= push.size)) {
        return;
    }
    const float3 way = way_of(at.z, (at.xy + 0.5) / push.size);
    const float3 side = normalize(cross(way, abs(way.z) < 0.9 ? float3(0, 0, 1) : float3(1, 0, 0)));
    const float3 other = cross(way, side);
    const uint taps = push.blur > 0 ? TAPS : 1;
    float3 sum = 0;
    for (uint tap = 0; tap < taps; ++tap) {
        float sine, cosine;
        sincos(tap * 2.39996, sine, cosine);
        const float radius = push.blur * sqrt((tap + 0.5) / taps);
        sum += seen(normalize(way + (side * cosine + other * sine) * radius));
    }
    RWTexture2DArray<float4> target = ResourceDescriptorHeap[push.target];
    target[at] = float4(sum / taps, 1);
}
