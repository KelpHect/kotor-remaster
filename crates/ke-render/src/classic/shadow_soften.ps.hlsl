// Shadows with soft edges: 25 places around each pixel of a small picture (K1 0x0042bf80, the shares at 0x0078e2a0).
//
// The original adds up four places at a time and multiplies each sum with its own alpha, because of how it mixes them. In the
// middle of a shadow that is dark by a half nothing changes, and lighter ones get lighter still.
struct Push { uint shadows; uint ends; };
ConstantBuffer<Push> push : register(b0);

static const uint SIDE = 5;
static const float SHARES[SIDE * SIDE] = {
    0.12, 0.25, 0.29, 0.25, 0.12,
    0.25, 0.49, 0.58, 0.49, 0.25,
    0.29, 0.58, 0.67, 0.58, 0.29,
    0.25, 0.49, 0.58, 0.49, 0.25,
    0.12, 0.25, 0.29, 0.25, 0.12,
};
static const float STRENGTH = 0.4;
// `SIZE` in soft_shadows.rs.
static const float SIZE = 512;

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> shadows = ResourceDescriptorHeap[push.shadows];
    SamplerState ends = SamplerDescriptorHeap[push.ends];
    float4 sum = 0;
    float alpha = 0;
    for (uint first = 0; first < SIDE * SIDE; first += 4) {
        float4 four = 0;
        for (uint tap = first; tap < min(first + 4, SIDE * SIDE); ++tap) {
            const float2 way = float2(tap / SIDE, tap % SIDE) - SIDE / 2;
            four += SHARES[tap] * STRENGTH * shadows.SampleLevel(ends, uv + way / SIZE, 0);
        }
        sum += four;
        alpha += saturate(four.a) * four.a;
    }
    alpha = saturate(alpha);
    // The colours are multiplied with their alpha.
    return sum.a > 0 ? float4(sum.rgb / sum.a, 1) * alpha : 0;
}
