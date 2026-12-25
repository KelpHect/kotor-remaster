// What the shaders of the grass hand to each other. The structs have the same members as those in pass.rs and grass.rs.
#include "scene/view.hlsli"

struct Push {
    uint data;
    uint first;
};
ConstantBuffer<Push> push : register(b0);

static const uint NONE = 0xffffffff;

// How many blades a mesh shader group makes. The same in pass.rs.
static const uint GROUP_BLADES = 64;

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
    // How far it is along the line of sight.
    float distance : DISTANCE;
    nointerpolation uint patch : PATCH;
};

template<typename T>
T load(uint place)
{
    ByteAddressBuffer data = ResourceDescriptorHeap[push.data];
    return data.Load<T>(push.first + place);
}
