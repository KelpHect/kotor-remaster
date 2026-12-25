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
    const float far = cell.z == CELL_SLICES - 1 ? 1e6 : slice_end(cell.z);
    const float2 low = float2(dot(corner, right) + from.x * length(across), dot(corner, below) + from.y * length(down));
    const float2 high = float2(dot(corner, right) + to.x * length(across), dot(corner, below) + to.y * length(down));
    const float3 box_min = float3(min(low * near, low * far), near);
    const float3 box_max = float3(max(high * near, high * far), far);

    uint words[LAMP_WORDS + PROBE_WORDS] = { 0, 0, 0, 0, 0, 0 };
    ByteAddressBuffer probes = ResourceDescriptorHeap[push.probes];
    for (uint i = 0; i < push.lamps.count + push.probe_count; ++i) {
        const bool is_lamp = i < push.lamps.count;
        const uint number = is_lamp ? i : i - push.lamps.count;
        float4 ball;
        if (is_lamp) {
            const NearLamp lamp = load_lamp(push.lamps, number);
            ball = float4(lamp.position, lamp.reach);
        } else {
            ball = probes.Load<float4>(number * sizeof(Probe));
        }
        const float3 way = ball.xyz - view.eye;
        const float3 at = float3(dot(way, right), dot(way, below), dot(way, view.forward));
        const float3 beside = at - clamp(at, box_min, box_max);
        if (dot(beside, beside) < ball.w * ball.w) {
            words[(is_lamp ? 0 : LAMP_WORDS) + number / 32] |= 1u << (number % 32);
        }
    }
    RWByteAddressBuffer cells = ResourceDescriptorHeap[push.lamps.cells];
    const uint start = cell_number(push.columns, cell) * (LAMP_WORDS + PROBE_WORDS) * 4;
    cells.Store4(start, uint4(words[0], words[1], words[2], words[3]));
    cells.Store2(start + 16, uint2(words[4], words[5]));
}
