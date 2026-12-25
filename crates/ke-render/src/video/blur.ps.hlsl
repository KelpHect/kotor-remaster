// A picture with what is left of those before it (K1 0x004299c0).
struct Push {
    uint picture;
    uint last;
    // How much of the last picture is left. Without any there is none.
    float rest;
};
ConstantBuffer<Push> push : register(b0);

float4 main(float4 position : SV_Position) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    float3 color = picture[uint2(position.xy)].rgb;
    if (push.rest > 0) {
        Texture2D<float4> last = ResourceDescriptorHeap[push.last];
        color = lerp(color, last[uint2(position.xy)].rgb, push.rest);
    }
    return float4(color, 1);
}
