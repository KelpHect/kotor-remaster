// What a surface of some roughness mirrors in every direction, when one looks straight at it (Karis 2013).
#include "remaster/matter.hlsli"
#include "remaster/probes.hlsli"

struct Push { uint cube; uint target; uint size; uint first_layer; uint ends; float roughness; };
ConstantBuffer<Push> push : register(b0);

float3 way_through(uint side, float2 uv)
{
    const float2 at = uv * 2 - 1;
    switch (side) {
    case 0: return float3(1, -at.y, -at.x);
    case 1: return float3(-1, -at.y, at.x);
    case 2: return float3(at.x, 1, at.y);
    case 3: return float3(at.x, -1, -at.y);
    case 4: return float3(at.x, -at.y, 1);
    default: return float3(-at.x, -at.y, -1);
    }
}

[numthreads(8, 8, 1)]
void main(uint3 texel : SV_DispatchThreadID)
{
    if (any(texel.xy >= push.size)) {
        return;
    }
    TextureCubeArray<float4> cube = ResourceDescriptorHeap[push.cube];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    RWTexture2DArray<float3> target = ResourceDescriptorHeap[push.target];
    const float3 normal = normalize(way_through(texel.z, (texel.xy + 0.5) / push.size));
    const uint3 place = uint3(texel.xy, push.first_layer + texel.z);
    if (push.roughness == 0) {
        target[place] = cube.SampleLevel(ends, float4(normal, 0), 0).rgb;
        return;
    }
    const float3 other = abs(normal.z) < 0.99 ? float3(0, 0, 1) : float3(1, 0, 0);
    const float3 across = normalize(cross(other, normal));
    const float3 along = cross(normal, across);
    const float alpha = push.roughness * push.roughness;
    const float a2 = alpha * alpha;
    const uint count = 64;
    float3 sum = 0;
    float weights = 0;
    for (uint i = 0; i < count; ++i) {
        // Points spread evenly over a square, and from them slopes spread as the surface has them.
        const float2 point_ = float2((i + 0.5) / count, reversebits(i) * 2.3283064365386963e-10);
        const float cosine = sqrt((1 - point_.x) / (1 + (a2 - 1) * point_.x));
        const float sine = sqrt(max(1 - cosine * cosine, 0));
        const float angle = 2 * PI * point_.y;
        const float3 middle = across * (sine * cos(angle)) + along * (sine * sin(angle)) + normal * cosine;
        const float3 way = 2 * cosine * middle - normal;
        const float n_l = saturate(dot(normal, way));
        // A sample stands for a part of the sphere, and the size of the cube is chosen so that a pixel is as large.
        const float spread = cosine * cosine * (a2 - 1) + 1;
        const float density = a2 / (PI * spread * spread) / 4;
        const float part = 1 / (count * density + 1e-4);
        const float pixel = 4 * PI / (6.0 * PROBE_SIZE * PROBE_SIZE);
        const float level = max(0.5 * log2(part / pixel) + 0.5, 0);
        sum += cube.SampleLevel(ends, float4(way, 0), level).rgb * n_l;
        weights += n_l;
    }
    target[place] = sum / max(weights, 1e-4);
}
