// The air of a planet, for all shaders that need its colour. The struct has the same members as `AirConstants` in pass.rs, and
// the formulas are those of air.rs.
#ifndef KE_AIR_HLSLI
#define KE_AIR_HLSLI

static const float AIR_PI = 3.14159265;
// Two suns and two moons.
static const uint SOURCES = 4;
static const uint2 VIEW_SIZE = uint2(64, 192);

struct Air {
    // For a kilometre at the ground: the light that gas scatters, that dust scatters and swallows, and that ozone swallows.
    float3 gas;
    float gas_height;
    float3 dust;
    float dust_height;
    float3 dust_dark;
    float ozone_height;
    float3 ozone;
    // From the middle of the planet to the ground, and to the end of its air. Kilometres.
    float radius;
    float3 ground;
    float top;
    // The three numbers of `dust_phase`, and how much the air bends light compared with Earth's.
    float forwards;
    float ring;
    float ring_forwards;
    float bends;
    // The two tables of air.rs, in two layers. None in space.
    uint tables;
    // What `sky_views.cs.hlsl` makes.
    uint views;
    uint ends;
    uint unused;
};

bool has_air(Air air) { return air.tables != 0xffffffff; }

static const float EYE_HEIGHT = 0.005;

float3 table_at(Air air, float2 place, uint layer)
{
    Texture2DArray<float4> tables = ResourceDescriptorHeap[air.tables];
    SamplerState ends = SamplerDescriptorHeap[air.ends];
    const float2 size = float2(256, 64);
    return tables.SampleLevel(ends, float3((saturate(place) * (size - 1) + 0.5) / size, layer), 0).rgb;
}

// The share of light that comes through from outside to a point at this radius. The ground is not in the way here.
float3 air_through(Air air, float radius, float up)
{
    const float most = sqrt(air.top * air.top - air.radius * air.radius);
    const float rho = sqrt(max(radius * radius - air.radius * air.radius, 0));
    const float distance = max(-radius * up + sqrt(max(radius * radius * (up * up - 1) + air.top * air.top, 0)), 0);
    const float near = air.top - radius;
    return table_at(air, float2((distance - near) / (rho + most - near), rho / most), 0);
}

// The light that was scattered more than once.
float3 air_again(Air air, float sun, float share_of_height)
{
    return table_at(air, float2(sun * 0.5 + 0.5, share_of_height), 1);
}

float one_lobe(float g, float facing)
{
    const float base = max(1 + g * g - 2 * g * facing, 1e-6);
    return (1 - g * g) / (4 * AIR_PI * base * sqrt(base));
}

// The share of the light of dust that leaves it in a direction.
float dust_phase(Air air, float facing)
{
    return lerp(one_lobe(air.forwards, facing), one_lobe(air.ring_forwards, facing), air.ring);
}

// The place in a view of the sky, from 0 to 1. Rows lie closer together near the horizon.
float2 view_place(float height, float turned)
{
    const float share = sqrt(abs(height) / (AIR_PI / 2));
    return float2(turned / AIR_PI, 0.5 + 0.5 * (height < 0 ? -share : share));
}

float height_of_row(float place)
{
    const float share = place * 2 - 1;
    return (share < 0 ? -1 : 1) * share * share * AIR_PI / 2;
}

// The light that comes from a direction of the sky, for a source whose light on a white wall is 1 above the air. The glow of
// the dust around it is worked out here for each pixel, so that it grows towards the source without any edge.
//
// `facing` is the cosine of the angle between both ways.
float3 sky_from(Air air, uint source, float3 to_source, float3 way, float facing)
{
    const float2 level = length(way.xy) > 1e-5 ? normalize(way.xy) : float2(1, 0);
    const float2 source_level = length(to_source.xy) > 1e-5 ? normalize(to_source.xy) : float2(1, 0);
    const float2 place = view_place(asin(clamp(way.z, -1, 1)), acos(clamp(dot(level, source_level), -1, 1)));
    Texture2DArray<float4> views = ResourceDescriptorHeap[air.views];
    SamplerState ends = SamplerDescriptorHeap[air.ends];
    float2 uv = (place * (VIEW_SIZE - 1) + 0.5) / VIEW_SIZE;
    const float3 even = views.SampleLevel(ends, float3(uv, source * 2), 0).rgb;
    const float3 dust = views.SampleLevel(ends, float3(uv, source * 2 + 1), 0).rgb;
    return even + dust * (AIR_PI * dust_phase(air, facing));
}

// By how many degrees something looks higher than it is that is seen at this height (Bennett 1982).
float lifted(Air air, float degrees)
{
    const float angle = degrees + 7.31 / max(degrees + 4.4, 0.5);
    return air.bends / 60 / max(tan(radians(angle)), 0.02);
}

#endif
