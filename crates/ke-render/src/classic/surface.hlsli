// What the shaders that draw surfaces hand to each other.
#include "scene/scene.hlsli"
#include "scene/view.hlsli"

// How many meshlets an amplification shader group looks at. The same in surface.rs.
static const uint TASK_MESHLETS = 32;

struct Payload {
    uint part;
    // The meshlets to draw, in the order of the mesh.
    uint meshlets[TASK_MESHLETS];
};

struct Vertex {
    float4 position : SV_Position;
    // The light on a vertex without a lightmap, from 0 to 1.
    float3 light : LIGHT;
    float2 uv : UV;
    float2 lightmap_uv : LIGHTMAP_UV;
    float3 world : WORLD;
    float3 normal : NORMAL;
    nointerpolation uint part : PART;
};
