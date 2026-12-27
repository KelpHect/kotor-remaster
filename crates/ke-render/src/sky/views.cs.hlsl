// What the sky looks like in every direction, for each sun and moon (Hillaire 2020). The light of gas and all light that was
// scattered twice go into one layer. The light that dust scatters once goes into another one, without its sharp peak around
// the sun, for which there are too few places here.
#include "sky/air.hlsli"

struct Push { uint target; uint sources; };
ConstantBuffer<Push> push : register(b0);

struct Constants { Air air; float4 ways[4]; };
ConstantBuffer<Constants> pass : register(b2);

static const uint STEPS = 40;

[numthreads(8, 8, 1)]
void main(uint3 at : SV_DispatchThreadID)
{
    if (any(at.xy >= VIEW_SIZE) || at.z >= SOURCES || (push.sources & (1u << at.z)) == 0) {
        return;
    }
    const Air air = pass.air;
    const float2 place = at.xy / float2(VIEW_SIZE - 1);
    const float height = height_of_row(place.y);
    const float up = sin(height);
    const float side = cos(height) * cos(place.x * AIR_PI);
    const float3 to_source = pass.ways[at.z].xyz;
    const float facing = side * length(to_source.xy) + up * to_source.z;

    const float radius = air.radius + EYE_HEIGHT;
    const float down = radius * radius * (up * up - 1) + air.radius * air.radius;
    const bool ends_at_ground = up < 0 && down >= 0;
    const float far = ends_at_ground ? -radius * up - sqrt(down)
                                     : -radius * up + sqrt(max(radius * radius * (up * up - 1) + air.top * air.top, 0));
    const float gas_phase = 3.0 / 16 * (1 + facing * facing);
    float3 left = 1;
    float3 even = 0;
    float3 dusty = 0;
    float before = 0;
    for (uint i = 1; i <= STEPS; ++i) {
        const float share = float(i) / STEPS;
        const float now = far * share * share;
        const float middle = (before + now) / 2;
        const float length_ = now - before;
        before = now;
        const float here = sqrt(radius * radius + middle * middle + 2 * radius * middle * up);
        const float above = max(here - air.radius, 0);
        const float3 gas = air.gas * exp(-above / air.gas_height);
        const float dust_density = exp(-above / air.dust_height);
        const float3 dust = air.dust * dust_density;
        const float3 lost = gas + dust + air.dust_dark * dust_density
            + air.ozone * max(1 - abs(above - air.ozone_height) / 15, 0);
        const float3 passed = exp(-lost * length_);
        const float3 share_here = left * (1 - passed) / max(lost, 1e-9);
        const float sun = clamp((radius * to_source.z + middle * facing) / here, -1, 1);
        // The planet's own shadow, with an edge as soft as the disc is wide.
        const float horizon = -sqrt(max(1 - air.radius * air.radius / (here * here), 0));
        const float seen = smoothstep(-1, 1, (sun - horizon) / max(pass.ways[at.z].w, 1e-3));
        const float3 arriving = seen > 0 ? air_through(air, here, max(sun, horizon)) * seen : 0;
        even += share_here * (gas * gas_phase * arriving
            + (gas + dust) * air_again(air, sun, above / (air.top - air.radius)) * AIR_PI);
        dusty += share_here * dust * arriving;
        left *= passed;
    }
    if (ends_at_ground) {
        even += left * air_through(air, radius, max(to_source.z, 0)) * air.ground * max(to_source.z, 0);
    }
    RWTexture2DArray<float4> target = ResourceDescriptorHeap[push.target];
    target[uint3(at.xy, at.z * 2)] = float4(even, 1);
    target[uint3(at.xy, at.z * 2 + 1)] = float4(dusty, 1);
}
