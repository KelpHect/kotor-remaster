// What the shaders of the grass hand to each other. The structs have the same members as those in pass.rs and grass.rs.
#ifndef KE_BLADES_HLSLI
#define KE_BLADES_HLSLI

#include "scene/scene.hlsli"

// How much smaller the pictures of the textures are than the size of the picture asks for, as a logarithm. The Remaster has
// its own.
#ifndef MIP_BIAS
#define MIP_BIAS 0
#endif

struct Push {
    uint data;
    uint first;
};
ConstantBuffer<Push> push : register(b0);

// How many blades a mesh shader group makes. The same in pass.rs.
static const uint GROUP_BLADES = 64;

// Less alpha than this isn't drawn, whatever the area says (K1 0x0078e3b0, K2 0x009f5d38).
static const float LEAST_ALPHA = 0.4;

struct Grass {
    // How often each quarter of the texture is used.
    float4 chances;
    // The light on blades without a lightmap.
    float3 light;
    // The width and height of a blade.
    float size;
    uint texture;
    uint texture_sampler;
    uint faces;
    // Where the rows lie, in bytes from this one.
    uint gusts;
    uint gust_count;
    uint patches;
    uint groups;
};

struct Gust {
    float3 position;
    float radius;
    float strength;
    // In the last picture.
    float strength_before;
};

struct Patch {
    float3 middle;
    float radius;
    uint lightmap;
    uint lightmap_sampler;
    // How much of it can be seen, from 0 to 1.
    float strength;
    // What is left of the form the blades grew in.
    float grown;
    // How far the tops lean on each square metre of four by four, two in a vector.
    float4 tops[8];
    // Both in the last picture.
    float4 tops_before[8];
    float grown_before;
};

struct Group {
    uint face;
    uint patch;
    uint first_blade;
    uint blades;
};

struct Face {
    float3 a;
    float3 b;
    float3 c;
    float2 light_a;
    float2 light_b;
    float2 light_c;
    uint seed;
};

struct Vertex {
    float4 position : SV_Position;
    float2 uv : UV;
    float2 light_uv : LIGHT_UV;
    float3 world : WORLD;
    nointerpolation uint patch : PATCH;
    // Where it was in the last picture.
    float3 before : BEFORE;
};

template<typename T>
T load(uint place)
{
    ByteAddressBuffer data = ResourceDescriptorHeap[push.data];
    return data.Load<T>(push.first + place);
}

// A pixel of a blade: its texture and the light on it, both as they are stored, and how much it hides of what is behind it.
struct Blade {
    float3 texel;
    float3 light;
    bool has_lightmap;
    float alpha;
};

float4 sample_blade(uint image, uint filter, float2 uv)
{
    Texture2D<float4> texels = ResourceDescriptorHeap[NonUniformResourceIndex(image)];
    SamplerState how = SamplerDescriptorHeap[NonUniformResourceIndex(filter)];
    return texels.SampleBias(how, uv, MIP_BIAS);
}

// Leaves out the pixels that aren't drawn.
Blade blade_at(Vertex vertex)
{
    const Grass grass = load<Grass>(0);
    const Patch patch = load<Patch>(grass.patches + vertex.patch * sizeof(Patch));
    const float4 texel = sample_blade(grass.texture, grass.texture_sampler, vertex.uv);
    Blade blade;
    blade.texel = texel.rgb;
    blade.alpha = texel.a * patch.strength;
    if (blade.alpha <= LEAST_ALPHA) {
        discard;
    }
    blade.light = grass.light;
    blade.has_lightmap = patch.lightmap != NONE;
    if (blade.has_lightmap) {
        blade.light = sample_blade(patch.lightmap, patch.lightmap_sampler, vertex.light_uv).rgb;
    }
    return blade;
}

#endif
