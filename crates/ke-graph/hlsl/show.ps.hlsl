// Shows any texture for debugging, stretched over the target. The layers of an array stand side by side, and a cube is
// unrolled into a panorama.
struct Push { uint source; uint look; uint shape; uint layers; uint2 size; uint sampler_index; };
ConstantBuffer<Push> push : register(b0);

// What the numbers mean; the same as in show.rs.
static const uint COLOR = 0;
static const uint NUMBER = 1;
static const uint PAIR = 2;
static const uint DEPTH = 3;
static const uint COUNT = 4;

static const uint SINGLE = 0;
static const uint ARRAY = 1;
static const uint CUBE = 2;

float4 load(float2 uv)
{
    const float across = uv.x * push.layers;
    const uint layer = min(uint(across), push.layers - 1);
    const uint2 single = min(uint2(uv * push.size), push.size - 1);
    const uint2 in_layer = min(uint2(float2(frac(across), uv.y) * push.size), push.size - 1);
    if (push.look == COUNT) {
        if (push.shape == ARRAY) {
            Texture2DArray<uint> source = ResourceDescriptorHeap[push.source];
            return source[uint3(in_layer, layer)];
        }
        Texture2D<uint> source = ResourceDescriptorHeap[push.source];
        return source[single];
    }
    if (push.shape == ARRAY) {
        Texture2DArray<float4> source = ResourceDescriptorHeap[push.source];
        return source[uint3(in_layer, layer)];
    }
    if (push.shape == CUBE) {
        TextureCubeArray<float4> source = ResourceDescriptorHeap[push.source];
        SamplerState smooth_sampler = SamplerDescriptorHeap[push.sampler_index];
        const float2 angles = (uv - float2(0.5, 0.5)) * float2(-6.2831853, -3.1415927);
        const float3 direction = float3(cos(angles.y) * cos(angles.x), cos(angles.y) * sin(angles.x), sin(angles.y));
        return source.SampleLevel(smooth_sampler, float4(direction, 0), 0);
    }
    Texture2D<float4> source = ResourceDescriptorHeap[push.source];
    return source[single];
}

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    const float4 value = load(uv);
    float3 color = value.rgb;
    if (push.look == NUMBER) {
        color = value.r;
    } else if (push.look == PAIR) {
        // Signed values such as motion: grey is none.
        color = float3(value.rg * 0.5 + 0.5, 0.5);
    } else if (push.look == DEPTH) {
        // Depth is reversed and falls off quickly, so each step of grey is a factor.
        color = value.r > 0 ? saturate(1 + log2(value.r) / 16) : 0;
    } else if (push.look == COUNT) {
        // A colour for each number, and black for none.
        const uint mixed = uint(value.r) * 2654435761u;
        color = value.r > 0 ? float3(mixed >> 24, mixed >> 16 & 255, mixed >> 8 & 255) / 255 : 0;
    }
    return float4(color, 1);
}
