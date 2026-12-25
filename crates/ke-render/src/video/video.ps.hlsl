// The picture through somebody else's eyes: bright lines across it (K1 0x00432780), then other colours (0x004343d0).
struct Push { uint picture; };
ConstantBuffer<Push> push : register(b0);

struct Video {
    // How much of red, green and blue goes into each of them.
    float4 colors[3];
    uint lines;
    uint seed;
};
ConstantBuffer<Video> video : register(b2);

// How the original's noise repeats: 7.5 times over the height, with 32 rows each (`filmnoisetex.txi`).
static const float REPEATS = 7.5;
static const uint ROWS = 32;

// The brightness of a row: up to 5 of 255.
float brightness(uint row)
{
    // Any numbers without a pattern will do.
    uint bits = (row % ROWS + 1) * 0x9e3779b9 ^ video.seed * 0x85ebca6b;
    bits = (bits ^ bits >> 15) * 0x2c1b3c6d;
    bits ^= bits >> 12;
    // The first and the last column of the noise, half of each.
    const float2 dice = float2(bits & 0xff, bits >> 8 & 0xff);
    return dot(floor(dice * 0.02), 0.5) / 255;
}

float4 main(float4 position : SV_Position, float2 uv : UV) : SV_Target
{
    Texture2D<float4> picture = ResourceDescriptorHeap[push.picture];
    float3 color = picture[uint2(position.xy)].rgb;
    if (video.lines != 0) {
        const float row = uv.y * REPEATS * ROWS + 0.5;
        color = saturate(color + lerp(brightness(uint(row)), brightness(uint(row) + 1), frac(row)));
    }
    return float4(dot(video.colors[0].rgb, color), dot(video.colors[1].rgb, color), dot(video.colors[2].rgb, color), 1);
}
