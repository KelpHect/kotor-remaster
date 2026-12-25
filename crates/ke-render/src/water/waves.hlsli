// The waves of an area: what the passes that make them and the shaders that look at them have in common.
#ifndef KE_WATER_WAVES_HLSLI
#define KE_WATER_WAVES_HLSLI

// Points along a side of a square of waves.
static const uint POINTS = 256;
static const uint CASCADES = 4;

static const float HALF_TURN = 3.14159265;

// One square of waves that repeats. `CascadeRow` in waves.rs.
struct Cascade {
    // The X axis of the square in the area.
    float2 axis;
    // 1 divided by its side in metres.
    float per_metre;
    // How high its waves are in the middle, in metres.
    float height;
};

// Where a place of the area is in the square, in shares of its side.
float2 place_in(Cascade cascade, float2 at)
{
    return float2(dot(at, cascade.axis), dot(at, float2(-cascade.axis.y, cascade.axis.x))) * cascade.per_metre;
}

// Turns a direction from the axes of the square into those of the area.
float2 from_square(Cascade cascade, float2 way)
{
    return way.x * cascade.axis + way.y * float2(-cascade.axis.y, cascade.axis.x);
}

#endif
