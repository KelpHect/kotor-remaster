// The colours of a movie's picture, in whole numbers and with the same result as the original's decoder
// (`Picture::to_rgba` in ke-movie).

struct Push {
    // One row after the other: brightness for every pixel, then blue and red for every 2 x 2 pixels.
    uint planes;
    uint first_byte;
    uint2 size;
    uint colors;
};
ConstantBuffer<Push> push : register(b0);

int load_byte(uint place)
{
    ByteAddressBuffer planes = ResourceDescriptorHeap[push.planes];
    const uint address = push.first_byte + place;
    return planes.Load(address & ~3) >> (address % 4 * 8) & 0xff;
}

int part(int value, int factor)
{
    return value * factor / 32768;
}

[numthreads(8, 8, 1)]
void main(uint2 pixel : SV_DispatchThreadID)
{
    if (any(pixel >= push.size)) {
        return;
    }
    const uint2 half_size = (push.size + 1) / 2;
    const uint blue = push.size.x * push.size.y;
    const uint red = blue + half_size.x * half_size.y;
    const uint four = pixel.y / 2 * half_size.x + pixel.x / 2;
    const int light = part(clamp(load_byte(pixel.y * push.size.x + pixel.x) - 16, 0, 219), 38154);
    const int cb = load_byte(blue + four) - 128;
    const int cr = load_byte(red + four) - 128;
    const int3 color = light + int3(part(cr, 52299), -part(cr, 26639) - part(cb, 12837), part(cb, 66101));
    RWTexture2D<unorm float4> colors = ResourceDescriptorHeap[push.colors];
    colors[pixel] = float4(clamp(color, 0, 255) / 255.0, 1);
}
