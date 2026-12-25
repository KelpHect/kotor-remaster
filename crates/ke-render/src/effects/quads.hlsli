// What the shaders that draw quads hand to each other.
#include "scene/view.hlsli"

// How many quads a mesh shader group makes. The same in quads.rs.
static const uint GROUP_QUADS = 64;

// `Push` in quads.rs.
struct Push {
    uint corners;
    uint first;
    uint count;
    uint texture;
    uint texture_sampler;
    uint flags;
    float alpha_limit;
};
ConstantBuffer<Push> push : register(b0);

// The colour is added to what is there, or takes its place.
static const uint ADDS = 1;
static const uint REPLACES = 2;
// Fog hides it.
static const uint HAS_FOG = 4;
// The colour is added whatever its alpha, and nothing hides it.
static const uint FLARE = 8;

struct Vertex {
    float4 position : SV_Position;
    float4 color : COLOR;
    float2 uv : UV;
    // How far it is along the line of sight.
    float distance : DISTANCE;
};
