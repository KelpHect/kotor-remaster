// Whole numbers that depend on everything that went into them, so that a single wrong texel changes the end result.
struct Push { uint target; uint source; uint2 size; uint2 source_size; uint kind; uint seed; uint rounds; };
ConstantBuffer<Push> push : register(b0);

// Where the numbers come from; the same as in tests/random.rs.
static const uint POSITION = 0;
static const uint TEXTURE = 1;
static const uint DEPTH = 2;
static const uint BUFFER = 3;

uint mix(uint a, uint b)
{
    a = (a ^ b) * 0x9e3779b1;
    return a ^ a >> 15;
}

// The number that the source has for a position, whatever its size.
uint from_source(uint2 at)
{
    uint number = at.y * 65536 + at.x;
    if (push.kind == TEXTURE) {
        Texture2D<uint> source = ResourceDescriptorHeap[push.source];
        number = mix(number, source[at % push.source_size]);
    } else if (push.kind == DEPTH) {
        Texture2D<float> source = ResourceDescriptorHeap[push.source];
        number = mix(number, asuint(source[at % push.source_size]));
    } else if (push.kind == BUFFER) {
        ByteAddressBuffer source = ResourceDescriptorHeap[push.source];
        number = mix(number, source.Load((at.y * push.size.x + at.x) % push.source_size.x * 4));
    }
    // More rounds only take longer.
    number = mix(number, push.seed);
    for (uint i = 0; i < push.rounds; ++i) {
        number = mix(number, i);
    }
    return number;
}
