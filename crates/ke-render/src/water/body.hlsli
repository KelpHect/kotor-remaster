// A body of water: where it is, how deep, how it flows, and what its waves do at the shore. Nothing here needs constants,
// so that every pass can ask.
#ifndef KE_WATER_BODY_HLSLI
#define KE_WATER_BODY_HLSLI

static const float GRAVITY = 9.81;
// Only the bounds of a sea reach farther: `CardBody::new` in frame.rs.
static const float ENDLESS = 1e8;

// `BodyRow` in frame.rs.
struct Body {
    // Where it is: the smallest X and Y, and the largest.
    float4 bounds;
    float3 absorption;
    float level;
    float3 scattering;
    float forwards;
    float3 foam;
    // How deep it is far from the shore.
    float depth;
    float3 glow;
    // How rough the smallest ripples make it.
    float roughness;
    float3 bed;
    // How much the ground falls per metre out from the shore where nobody has modelled it.
    float falls;
    // The picture of the ground. Its first layer has the depth, the way to the shore, the way to the edge of the water's
    // own mesh, and how far it stands above `level`; the second has the flow, whether the ground is modelled, and
    // how much water falls into it.
    uint ground;
    // A sampler that ends at the edges.
    uint ends;
    float2 ground_origin;
    float2 ground_size;
    float surf;
    float run_up;
    // How much of the waves of each square reaches it.
    float4 share;
    // The same for the two squares that caustics are made from.
    float2 caustic_share;
    // How far above its level the ground is wet, in metres.
    float wet;
    float flow_speed;
    // The light in the room that it lies in, and 1 if it lies under the open sky instead.
    float3 room_light;
    float is_open;
    // How high its lowest and its highest place stand.
    float2 heights;
    // 1 if the fog of the area lies over it, 0 if it belongs to the scenery beyond the fog.
    float has_fog;
    // Nothing further below its surface than this lies in it.
    float deepest;
};

struct Ground {
    float depth;
    float shore;
    float edge;
    float level;
};

struct Current {
    float2 flow;
    // 1 where the area has ground, 0 where the depth is a guess.
    float modelled;
    // 0 where nothing falls into the water, 1 under a waterfall.
    float stir;
};

Body load_body(uint table, uint offset, uint index)
{
    ByteAddressBuffer rows = ResourceDescriptorHeap[table];
    return rows.Load<Body>(offset + index * sizeof(Body));
}

Ground ground_at(Body body, float2 at)
{
    Texture2DArray<float4> picture = ResourceDescriptorHeap[body.ground];
    SamplerState ends = SamplerDescriptorHeap[body.ends];
    const float2 uv = (at - body.ground_origin) / body.ground_size;
    const float4 texel = picture.SampleLevel(ends, float3(uv, 0), 0);
    const float beyond = length((uv - saturate(uv)) * body.ground_size);
    Ground ground;
    if (body.bounds.z >= ENDLESS) {
        // Beyond the picture lies the open sea, whose ground goes on falling.
        ground.depth = body.depth - (body.depth - texel.x) * exp(-beyond * body.falls / body.depth);
        ground.shore = texel.y + beyond;
        ground.edge = texel.z + beyond;
    } else {
        // Every other water ends within its picture.
        ground.depth = beyond > 0 ? min(texel.x, 0) : texel.x;
        ground.shore = texel.y - beyond;
        ground.edge = texel.z - beyond;
    }
    ground.level = texel.w;
    return ground;
}

Current current_at(Body body, float2 at)
{
    Texture2DArray<float4> picture = ResourceDescriptorHeap[body.ground];
    SamplerState ends = SamplerDescriptorHeap[body.ends];
    const float2 uv = (at - body.ground_origin) / body.ground_size;
    const float4 texel = picture.SampleLevel(ends, float3(uv, 1), 0);
    Current current;
    current.flow = texel.xy;
    current.modelled = any(uv != saturate(uv)) ? 0 : texel.z;
    current.stir = texel.w;
    return current;
}

// ---- noise ----------------------------------------------------------------------------------------------------------

float hash(float2 p)
{
    float3 q = frac(float3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}

// Smooth noise from 0 to 1 whose hills are one unit apart.
float noise(float2 p)
{
    const float2 cell = floor(p);
    const float2 part = p - cell;
    const float2 blend = part * part * (3 - 2 * part);
    const float2 low = float2(hash(cell), hash(cell + float2(1, 0)));
    const float2 high = float2(hash(cell + float2(0, 1)), hash(cell + float2(1, 1)));
    const float2 row = lerp(low, high, blend.y);
    return lerp(row.x, row.y, blend.x);
}

// ---- the shore ------------------------------------------------------------------------------------------------------

// Seconds from one wave that breaks to the next.
static const float SURF_PERIOD = 8.0;
// How far out waves begin to feel the ground, in metres.
static const float SURF_BEGINS = 45.0;
// How thick the water is that runs up a beach, in metres.
static const float FILM = 0.035;

// Waves don't come in straight lines.
float surf_delay(float2 at)
{
    return 1.1 * noise(at / 21.0) + 0.25 * noise(at / 5.7 + 17);
}

// How high a wave is at a place, as a share of the highest. A crest is higher here and lower there.
float surf_size(float number, float2 at)
{
    const float along = noise(at / 17.0 + number * float2(7.3, 3.1));
    return (0.6 + 0.4 * hash(float2(number, 5))) * lerp(0.35, 1.1, smoothstep(0.25, 0.7, along));
}

struct Swash {
    // How high above the level the water of the last wave reaches on the land, in metres.
    float reach;
    // 0 as it starts to run up, 1 as the next one comes.
    float since;
};

// What the last wave does on the land.
Swash swash_at(Body body, float2 at, float seconds)
{
    const float phase = seconds / SURF_PERIOD + surf_delay(at);
    const float number = floor(phase);
    Swash swash;
    swash.since = phase - number;
    // It runs up quickly and back slowly, and its edge is ragged.
    const float rise = pow(swash.since, 0.7);
    const float ragged = 0.7 + 0.35 * noise(at / 1.9 + number * 3.7) + 0.12 * noise(at / 0.45);
    swash.reach = body.run_up * surf_size(number, at) * ragged * 4 * rise * (1 - rise);
    return swash;
}

struct Surf {
    // How far the surface stands above the level of still water.
    float height;
    // Foam from 0 to 1.
    float foam;
};

// Waves that run towards the shore, get steep where it gets shallow, break, run up the beach and back.
Surf surf_at(Body body, float2 at, Ground ground, float seconds)
{
    Surf surf;
    surf.height = 0;
    surf.foam = 0;
    const float way = max(ground.shore, 0);
    if ((body.run_up <= 0 && body.surf <= 0) || way > SURF_BEGINS) {
        return surf;
    }
    const Swash swash = swash_at(body, at, seconds);
    if (ground.depth > 0) {
        // A long wave runs as fast as the depth lets it, so this is the time that it still needs to the shore.
        const float needs = 2 * sqrt(way / (GRAVITY * body.falls));
        const float phase = (seconds + needs) / SURF_PERIOD + surf_delay(at);
        const float number = floor(phase);
        const float since = (phase - number) * SURF_PERIOD;
        const float runs = sqrt(GRAVITY * ground.depth + 0.3);
        const float behind = since * runs;
        const float before = (SURF_PERIOD - since) * runs;
        // Waves get higher as they slow down, until the water is too shallow to carry them.
        const float grows =
            sqrt(sqrt(clamp(1.5 / max(ground.depth, 0.05), 1, 6))) * smoothstep(SURF_BEGINS, SURF_BEGINS * 0.4, way);
        const float most = 0.65 * ground.depth;
        const float2 grown = body.surf * grows * float2(surf_size(number, at), surf_size(number + 1, at));
        const float2 high = min(grown, most);
        // The front is steep, the back is long.
        const float back = exp(-behind / (1.5 + 7 * high.x));
        const float front = exp(-pow(before / (0.35 + high.y), 2));
        surf.height = high.x * back + high.y * front;
        // What is too high breaks: it rolls down its front, and leaves foam behind that slowly tears up.
        const float2 broken = saturate((grown / max(most, 0.02) - 0.75) * 3);
        const float roller = max(broken.x * exp(-behind / 1.4), broken.y * exp(-pow(before / 0.5, 2)));
        const float trail = broken.x * 0.7 * exp(-since / 3.0);
        surf.foam = max(roller, trail) * smoothstep(0, 0.12, body.surf);
        // The next wave runs in over the water that the last one has pushed up the beach.
        surf.height = max(surf.height, min(swash.reach, FILM) * smoothstep(3, 0, way));
    } else {
        const float covered = swash.reach + ground.depth;
        surf.height = -ground.depth + clamp(covered, -0.05, FILM);
    }
    // Foam at the edge of the water that runs up, and a net of it that is left behind.
    const float behind = (swash.reach + min(ground.depth, 0)) / body.falls + way;
    if (behind > 0 && body.run_up > 0) {
        const float edge = exp(-behind / 0.3) * lerp(1, 0.35, smoothstep(0.3, 0.8, swash.since));
        const float net = 0.6 * exp(-behind / 2.2) * (1 - 0.6 * smoothstep(0.35, 1, swash.since));
        surf.foam = max(surf.foam, max(edge, net) * smoothstep(0, 0.1, swash.since));
    }
    return surf;
}

// Whether a place so far above the surface lies in the water, and not on the shore or below a basin.
bool is_in_water(Body body, Ground ground, float above)
{
    return ground.depth > 0 && ground.edge > 0 && above < 0 && -above < body.deepest;
}

// How far beside the water the ground can be wet at most, in metres.
static const float SPLASHED = 0.6;

// How wet the ground is at a place above still water: 0 dry, 1 just washed over.
float wet_at(Body body, float3 at, float seconds)
{
    const Ground ground = ground_at(body, at.xy);
    const float above = at.z - body.level - ground.level;
    // What lies lower beside the water or below it is dry: the floor around a raised basin, and its foot.
    if (ground.edge < -SPLASHED || (ground.edge < 0 && above < -0.02) || -above >= body.deepest) {
        return 0;
    }
    // Beside it only the rim is wet, a hand's width around still water and further where waves lap or something falls in.
    const float laps = min(0.1 + body.wet, 0.4);
    const float reach = lerp(laps, SPLASHED, saturate(current_at(body, at.xy).stir));
    const float beside = 1 - smoothstep(0.3, 1, -ground.edge / reach);
    const float ragged = 0.75 + 0.3 * noise(at.xy / 2.3) + 0.15 * noise(at.xy / 0.6);
    return beside * (1 - smoothstep(0.55, 1, above / max(body.wet * ragged, 1e-3)));
}

#endif
