// Finds out which lamps and probes reach which cells of the space in front of the camera.
#include "remaster/lamps.hlsli"
#include "remaster/probes.hlsli"

struct Push { LampPlaces lamps; uint2 columns; uint probes; uint probe_count; };
ConstantBuffer<Push> push : register(b0);
ConstantBuffer<View> view : register(b2);

// The way to a place in the picture that goes one metre forward.
float3 way_forward(float2 uv)
{
    const float3 way = way_to(view, uv, 0.5);
    return way / dot(way, view.forward);
}

[numthreads(4, 4, 4)]
void main(uint3 cell : SV_DispatchThreadID)
{
    if (any(cell.xy >= push.columns) || cell.z >= CELL_SLICES) {
        return;
    }
    // The space of the camera: right, down and forward.
    const float3 corner = way_forward(0);
    const float3 across = way_forward(float2(1, 0)) - corner;
    const float3 down = way_forward(float2(0, 1)) - corner;
    const float3 right = normalize(across);
    const float3 below = normalize(down);

    // The cell is a slice of a pyramid. The box around it is good enough.
    const float2 from = cell.xy * CELL_PIXELS / float2(view.size);
    const float2 to = min((cell.xy + 1) * CELL_PIXELS / float2(view.size), 1);
    const float near = cell.z == 0 ? 0 : slice_end(cell.z - 1);
    const float far = cell.z == CELL_SLICES - 1 ? 1e5 : slice_end(cell.z);
    const float2 low = float2(dot(corner, right) + from.x * length(across), dot(corner, below) + from.y * length(down));
    const float2 high = float2(dot(corner, right) + to.x * length(across), dot(corner, below) + to.y * length(down));
    const float3 box_min = float3(min(low * near, low * far), near);
    const float3 box_max = float3(max(high * near, high * far), far);
    const float3 middle = (box_min + box_max) / 2;
    const float3 middle_in_world = view.eye + right * middle.x + below * middle.y + view.forward * middle.z;
    const float radius = length(box_max - middle);

    uint words[LAMP_WORDS + PROBE_WORDS] = { 0, 0, 0, 0, 0, 0 };
    for (uint i = 0; i < push.lamps.count; ++i) {
        const NearLamp lamp = load_lamp(push.lamps, i);
        const float3 way = lamp.position - view.eye;
        const float3 at = float3(dot(way, right), dot(way, below), dot(way, view.forward));
        const float3 beside = at - clamp(at, box_min, box_max);
        if (dot(beside, beside) < lamp.reach * lamp.reach) {
            words[i / 32] |= 1u << (i % 32);
        }
    }
    // Only the rows are read here.
    const ProbePlaces probes = { 0, push.probes, push.probe_count, 0 };
    for (uint j = 0; j < push.probe_count; ++j) {
        if (beyond(load_probe(probes, j), middle_in_world) < radius + PROBE_EDGE) {
            words[LAMP_WORDS + j / 32] |= 1u << (j % 32);
        }
    }
    RWByteAddressBuffer cells = ResourceDescriptorHeap[push.lamps.cells];
    const uint start = cell_number(push.columns, cell) * (LAMP_WORDS + PROBE_WORDS) * 4;
    cells.Store4(start, uint4(words[0], words[1], words[2], words[3]));
    cells.Store2(start + 16, uint2(words[4], words[5]));
}
