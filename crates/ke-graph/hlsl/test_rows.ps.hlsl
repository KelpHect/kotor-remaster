// Shows a buffer with a number for each row, and the depth, over what is there. All numbers are multiples of a power of two,
// so that blending them needs no rounding.
struct Push { uint rows; uint depth; float scale; };
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[push.rows];
    Texture2D<float> depth = ResourceDescriptorHeap[push.depth];
    const float row = rows.Load<float>(uint(position.y) * 4) * push.scale;
    return float4(row, depth[uint2(position.xy)], floor(position.x) / 64, 0.5);
}
