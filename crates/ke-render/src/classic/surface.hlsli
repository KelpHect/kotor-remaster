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
    // Where the reflection comes from: a direction in the world, or the place on the picture of a ball.
    float3 reflection : REFLECTION;
    // The directions a bump map refers to.
    float3 along_v : ALONG_V;
    float3 against_u : AGAINST_U;
    float3 normal : NORMAL;
    nointerpolation uint part : PART;
};
