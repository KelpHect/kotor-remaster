// Makes the ground darker and smoother where water has washed over it. Under water it is dark and dull.
#include "remaster/light.hlsli"
#include "water/light.hlsli"

struct Constants {
    View view;
    WaterAround water;
};
ConstantBuffer<Constants> pass : register(b2);

struct Push { uint albedo; uint normal; uint matter; uint depth; };
ConstantBuffer<Push> push : register(b0);

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    Texture2D<float> depths = ResourceDescriptorHeap[push.depth];
    if (any(pixel >= pass.view.size) || depths[pixel] == 0) {
        return;
    }
    const float3 world = pass.view.eye + way_to(pass.view, uv_of(pass.view, pixel), depths[pixel]);
    const float2 how = wetness(pass.water, world);
    const float wet = how.x;
    if (wet <= 0) {
        return;
    }
    RWTexture2D<float4> albedo = ResourceDescriptorHeap[push.albedo];
    RWTexture2D<float4> normal = ResourceDescriptorHeap[push.normal];
    RWTexture2D<float2> matter = ResourceDescriptorHeap[push.matter];
    Surface surface = unpack_surface(albedo[pixel], normal[pixel], matter[pixel]);
    // Water fills the pores, so light bounces about inside for longer before it comes out.
    surface.albedo = pow(surface.albedo, 1 + 0.35 * wet) * lerp(1, 0.75, wet);
    // It stands on what is level and runs off what is steep.
    const float level = smoothstep(0.6, 0.95, surface.normal.z);
    surface.roughness = lerp(surface.roughness, lerp(0.5, 0.2, level), wet);
    // A film of water mirrors half as much as stone does. In water light hardly notices where stone begins.
    surface.mirrored = lerp(surface.mirrored, lerp(0.02, 0.003, how.y), wet);
    surface.normal = normalize(lerp(surface.normal, float3(0, 0, 1), 0.7 * level * wet));
    albedo[pixel] = pack_albedo(surface);
    normal[pixel] = pack_normal(surface);
    matter[pixel] = pack_matter(surface);
}
