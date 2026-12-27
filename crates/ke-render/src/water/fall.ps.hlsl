// Water that falls: a clear film at the edge, which tears into threads and gets white with air further down.
#include "water/fall.hlsli"
#include "water/body.hlsli"

// Threads of water: long the way they fall, and moving with it. From 0 to 1.
float threads(float2 at)
{
    return noise(at * float2(2.3, 1.1)) * 0.36 + noise(at * float2(7.1, 2.3) + 31) * 0.32
        + noise(at * float2(19.7, 4.9) + 7) * 0.2 + noise(at * float2(53, 11) + 11) * 0.12;
}

struct Pixel {
    float4 color : SV_Target0;
    // How little the last frame says about it: the water moves, and its triangles don't.
    float4 mask : SV_Target1;
};

Pixel main(FallVertex vertex)
{
    const float3 way = vertex.world - pass.view.eye;
    const float away = length(way);
    // The pattern is a part of the water: what is at the edge now is further down later.
    const float2 at = float2(vertex.across_and_time.x, vertex.across_and_time.y * 3 - pass.seconds * 3);
    const float step = 0.02;
    const float here = threads(at);
    const float beside = threads(at + float2(step, 0));

    // Falling water draws out into threads, and takes air with it.
    const float torn = smoothstep(0.1, 1.6, vertex.drop);
    const float share = lerp(0.95, pass.density, torn);
    const float cover = smoothstep(0.98 - share, 1.3 - share, here + 0.08);
    const float white = cover * smoothstep(0.35, 0.75, here) * lerp(0.25, 1, torn);

    float3 normal = normalize(vertex.normal);
    normal = dot(normal, way) > 0 ? -normal : normal;
    const float3 along = normalize(cross(float3(0, 0, 1), normal) + float3(1e-4, 0, 0));
    normal = normalize(normal - along * clamp((beside - here) / step * 0.12, -0.8, 0.8));

    // Bubbles scatter light all ways, so the side away from the sun is bright, too.
    const float facing = dot(normal, pass.light.sun_way);
    const float sun = 0.35 + 0.65 * saturate(facing * 0.6 + 0.4);
    const float3 from_sun = pass.light.sun * pass.is_open * sun_shadow(pass.light, vertex.world) * sun;
    const float3 air = pass.foam * (from_sun + lerp(pass.room_light, pass.light.sky, pass.is_open));

    const float3 back = reflect(way / away, normal);
    const float3 mirrored =
        light_back(pass.light, pass.view, pass.sky, pass.ends, way, back, 0.05, uint2(vertex.position.xy));
    const float edge = 0.02 + 0.98 * pow(1 - saturate(dot(normal, -way / away)), 5);

    // Where it lands or meets a wall it has no edge.
    Texture2D<float> depths = ResourceDescriptorHeap[pass.behind_depth];
    const float behind = depths[uint2(vertex.position.xy)];
    const float room = behind > 0 ? distance_of(pass.view, behind) - distance_of(pass.view, vertex.position.z) : 1;
    const float soft = saturate(room / 0.06 + 0.35);

    const float solid = saturate(white * 0.92 + cover * (edge * 0.8 + 0.06)) * soft;
    const float3 color = lerp(mirrored, air, saturate(white * 1.3));
    Pixel pixel;
    pixel.color = float4(through_fog(pass.light, fog_share(pass.light, pass.view, way), color) * solid, solid);
    pixel.mask = float4(0.8, 0, 0, 1) * solid;
    return pixel;
}
