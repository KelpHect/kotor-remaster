// The light in the rooms of an area, for everything that has no lightmap of its own. The structs have the same members as
// those in grid.rs.
#ifndef KE_GRID_HLSLI
#define KE_GRID_HLSLI

struct GridPlaces {
    float3 low;
    // The side of a cell in metres.
    float side;
    // How many cells there are along each axis. 0 without a grid.
    uint3 size;
    uint cells;
};

struct GridCell {
    // The light on surfaces that face X, Y and Z, and on those that face the other way.
    uint3 ahead;
    uint3 behind;
    // How much of the sun reaches the place.
    float sun;
    // How well all that is known.
    float known;
};

struct GridLight {
    // What a white matte surface gives back, without the sun.
    float3 even;
    float sun;
};

// `pack` in grid.rs is the way back.
float3 unpack_light(uint bits)
{
    const float3 root = (uint3(bits, bits >> 10, bits >> 20) & 1023) / 1023.0;
    return root * root;
}

// The light on a surface at `at` that faces `normal`.
GridLight light_in_room(GridPlaces grid, float3 at, float3 normal)
{
    ByteAddressBuffer cells = ResourceDescriptorHeap[grid.cells];
    // A little before the surface, so that another room behind it counts less.
    const float3 place = (at - grid.low) / grid.side + normal * 0.4 - 0.5;
    const float3 share = frac(place);
    const float3 facing = normal * normal;
    float3 even = 0;
    float sun = 0;
    float weights = 0;
    for (uint i = 0; i < 8; ++i) {
        const uint3 corner = uint3(i, i >> 1, i >> 2) & 1;
        const uint3 at_cell = uint3(clamp(int3(floor(place)) + int3(corner), 0, int3(grid.size) - 1));
        const uint number = (at_cell.z * grid.size.y + at_cell.y) * grid.size.x + at_cell.x;
        const GridCell cell = cells.Load<GridCell>(number * sizeof(GridCell));
        const float3 near = lerp(1 - share, share, corner);
        const float weight = near.x * near.y * near.z * cell.known;
        const uint3 sides = select(normal >= 0, cell.ahead, cell.behind);
        even += weight * (unpack_light(sides.x) * facing.x + unpack_light(sides.y) * facing.y + unpack_light(sides.z) * facing.z);
        sun += weight * cell.sun;
        weights += weight;
    }
    GridLight light;
    light.even = even / max(weights, 1e-6);
    light.sun = sun / max(weights, 1e-6);
    return light;
}

#endif
