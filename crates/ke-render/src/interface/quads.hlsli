// Quads of the interface. The structs have the same members as those in quads.rs.
#ifndef KE_QUADS_HLSLI
#define KE_QUADS_HLSLI

struct Push {
    uint rows;
    uint first_byte;
    uint count;
    // The picture for quads that say `STAGE`.
    uint stage;
    float2 size;
};
ConstantBuffer<Push> push : register(b0);

struct Quad {
    float2 corners[4];
    float2 uv[4];
    float2 clip_low;
    float2 clip_high;
    uint picture;
    uint picture_sampler;
    uint color;
    float covers;
};

static const uint NONE = 0xffffffff;
static const uint SHARP = 0xffffffff;
static const uint STAGE = 0xfffffffe;
static const uint GROUP = 64;

struct Corner {
    float4 position : SV_Position;
    float2 uv : UV;
};

struct Which {
    nointerpolation uint quad : QUAD;
};

Quad load_quad(uint number)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[push.rows];
    return rows.Load<Quad>(push.first_byte + number * sizeof(Quad));
}

#endif
