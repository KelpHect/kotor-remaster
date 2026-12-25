// The lamps of a picture, and which of them and of the probes reach a pixel. The structs have the same members as those in
// lamps.rs.
#ifndef KE_LAMPS_HLSLI
#define KE_LAMPS_HLSLI

#include "remaster/view.hlsli"

struct LampPlaces {
    // The buffer with the lamps, where they start in it, and how many there are.
    uint table;
    uint first;
    uint count;
    // For every cell a bit for each lamp, then one for each probe.
    uint cells;
};

struct NearLamp {
    float3 position;
    float reach;
    // What a white matte surface gives back that faces it from near by.
    float3 light;
    // Whether the lightmaps have its light already.
    uint is_baked;
};

// How large a lamp is, as a share of its reach.
static const float LAMP_SIZE = 0.05;

static const uint LAMP_WORDS = 4;
static const uint PROBE_WORDS = 2;
static const uint CELL_PIXELS = 64;
static const uint CELL_SLICES = 24;
// The first slice ends and the last one starts at these distances along the line of sight. The last has no end.
static const float SLICE_NEAR = 1;
static const float SLICE_FAR = 120;

NearLamp load_lamp(LampPlaces places, uint number)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[places.table];
    return rows.Load<NearLamp>(places.first + number * sizeof(NearLamp));
}

float slice_end(uint slice) { return SLICE_NEAR * pow(SLICE_FAR / SLICE_NEAR, slice / float(CELL_SLICES - 2)); }

uint slice_at(float distance)
{
    const float steps = log2(max(distance, 1e-3) / SLICE_NEAR) / log2(SLICE_FAR / SLICE_NEAR) * (CELL_SLICES - 2);
    return uint(clamp(ceil(steps), 0, CELL_SLICES - 1));
}

uint cell_number(uint2 columns, uint3 cell) { return (cell.z * columns.y + cell.y) * columns.x + cell.x; }

// Where the bits of the cell start that a pixel lies in. `distance` is that along the line of sight.
uint cell_at(View view, uint2 pixel, float distance)
{
    const uint2 columns = (view.size + CELL_PIXELS - 1) / CELL_PIXELS;
    return cell_number(columns, uint3(pixel / CELL_PIXELS, slice_at(distance))) * (LAMP_WORDS + PROBE_WORDS) * 4;
}

// How much of its light a lamp sends to a point, with the distance as a share of its reach. It has the light of the
// original's lamps on the way through the middle, is brighter near by as light from a small place is, and ends at 1.
float falloff(float share)
{
    const float window = saturate(1 - share * share * share * share);
    return 0.058 / (share * share + 0.02) * window * window;
}

#endif
