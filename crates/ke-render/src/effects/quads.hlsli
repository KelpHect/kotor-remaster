// What the shaders that draw quads hand to each other.
#ifndef KE_QUADS_HLSLI
#define KE_QUADS_HLSLI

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
    float3 world : WORLD;
};

// The texture times the colours of the corners.
float4 color_of(Vertex vertex)
{
    float4 color = vertex.color;
    if (push.texture != 0xffffffff) {
        Texture2D<float4> texels = ResourceDescriptorHeap[push.texture];
        SamplerState how = SamplerDescriptorHeap[push.texture_sampler];
        color *= texels.Sample(how, vertex.uv);
    }
    if (color.a <= push.alpha_limit) {
        discard;
    }
    return color;
}

// The colour as it is mixed: this + background * (1 - its alpha).
float4 mixed(float4 color)
{
    if ((push.flags & REPLACES) != 0) {
        return float4(color.rgb, 1);
    }
    if ((push.flags & FLARE) != 0) {
        return float4(color.rgb, 0);
    }
    return float4(color.rgb * color.a, (push.flags & ADDS) != 0 ? 0 : color.a);
}

#endif
