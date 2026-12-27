// The surface of water: what lies below it through the colour of its depth, what it mirrors, the glint of the sun, and foam.
#include "water/surface.hlsli"
#include "water/ripples.hlsli"
#include "water/around.hlsli"

struct Pixel {
    float4 color : SV_Target0;
    // How far the point has moved on the screen since the last frame, in shares of its size.
    float2 motion : SV_Target1;
    // How little the last frame says about it.
    float mask : SV_Target2;
};

// What lies below the surface and what is mirrored in it don't move as the waves do.
static const float WATER = 0.35;

// Light that goes straight at the surface: this much of it is thrown back.
static const float MIRRORS = 0.02;

// What the sun and the light from all around give to a body.
float3 sun_on(Body body) { return water.light.sun * body.is_open; }
float3 sky_on(Body body) { return lerp(body.room_light, water.light.sky, body.is_open); }

// How much light a rough surface throws back that is seen at the angle with this cosine (Bruneton, Neyret and Holzschuch).
float mirrored(float cosine, float rough)
{
    const float deviation = sqrt(rough);
    return MIRRORS + (1 - MIRRORS) * pow(1 - cosine, 5 * exp(-2.69 * deviation)) / (1 + 22.7 * pow(deviation, 1.5));
}

// 1 in the picture, and less towards its rim, beyond which nobody knows what there is.
float off_rim(float2 uv)
{
    const float2 rim = saturate((0.5 - abs(uv - 0.5)) * 12);
    return rim.x * rim.y;
}

// What the picture shows in a direction, and in alpha how surely. It knows only what the camera sees, too.
float4 near_at(float3 at, float3 way, float dither, uint steps)
{
    const float REACH = 70;
    Texture2D<float> depths = ResourceDescriptorHeap[water.behind_depth];
    Texture2D<float4> picture = ResourceDescriptorHeap[water.behind];
    SamplerState ends = SamplerDescriptorHeap[water.ends];
    float before = 0;
    for (uint i = 0; i < steps; ++i) {
        const float along = pow((i + dither) / steps, 2) * REACH + 0.15;
        const float3 place = screen_at(at + way * along);
        if (any(place.xy != saturate(place.xy)) || place.z <= 0) {
            break;
        }
        const float depth = depths.SampleLevel(ends, place.xy, 0);
        const float past = distance_of(water.view, place.z) - distance_of(water.view, depth);
        // Behind the surface that the picture shows there, but not far behind it.
        if (depth > 0 && past > 0 && past < (along - before) * 1.5 + 0.4) {
            return float4(picture.SampleLevel(ends, place.xy, 0).rgb, off_rim(place.xy));
        }
        before = along;
    }
    // Hills and cliffs further out are found by where the picture shows them in this direction, and then how far away that is.
    float along = 1000;
    float2 there = 0;
    for (uint j = 0; j < 3; ++j) {
        const float3 place = screen_at(at + way * along);
        there = place.xy;
        if (any(there != saturate(there)) || place.z <= 0) {
            return 0;
        }
        const float depth = depths.SampleLevel(ends, there, 0);
        if (depth <= 0) {
            return 0;
        }
        along *= distance_of(water.view, depth) / distance_of(water.view, place.z);
    }
    return along < REACH * 0.8 ? 0 : float4(picture.SampleLevel(ends, there, 0).rgb, off_rim(there));
}

// What is mirrored in the direction `way`, and in alpha how freely one sees the sky there. The pictures show the fog between
// the eye and the surface, too, which the surface gets in the end.
float4 reflection(float3 at, float3 normal, float3 way, float rough, float2 pixel, float fog, uint steps)
{
    way.z = max(way.z, 0.02);
    way = normalize(way);
    const float2 uv = pixel / float2(water.view.size);
    const float3 to = at - water.view.eye;
    const float3 far =
        light_back(water.light, water.view, water.sky, water.ends, to, way, rough, uint2(pixel));
    if (water.mirror_body != push.body) {
        const float4 near = near_at(at, way, hash(pixel), steps);
        return float4(lerp(far, before_fog(water.light, fog, near.rgb), near.a), 1 - near.a);
    }
    Texture2D<float4> mirror = ResourceDescriptorHeap[water.mirror];
    SamplerState ends = SamplerDescriptorHeap[water.ends];
    // The mirror shows still water. Waves shift what is seen in it.
    const float2 shift = mul((float3x3)water.view.clip_from_world, float3(normal.xy, 0)).xy * float2(0.5, -0.5) * 0.35;
    // Its picture is taken from below, which turns left and right around.
    const float2 there = saturate(float2(1 - uv.x - shift.x, uv.y + shift.y));
    const float3 seen = before_fog(water.light, fog, mirror.SampleLevel(ends, there, 0).rgb);
    Texture2D<float> depths = ResourceDescriptorHeap[water.mirror_depth];
    const bool is_sky = depths.SampleLevel(ends, there, 0) == 0;
    return float4(lerp(seen, far, saturate(rough * 6)), is_sky ? 1 : 0);
}

// The glint of the sun on a surface with waves that are too small to see.
float3 glint(Body body, float3 normal, float3 to_eye, float rough)
{
    const float3 middle = normalize(to_eye + water.light.sun_way);
    const float n_h = saturate(dot(normal, middle));
    const float n_l = saturate(dot(normal, water.light.sun_way));
    const float n_v = max(dot(normal, to_eye), 0.05);
    const float square = n_h * n_h * (rough - 1) + 1;
    const float spread = rough / (PI * square * square);
    const float seen = 0.5 / lerp(2 * n_l * n_v, n_l + n_v, sqrt(rough));
    const float share = MIRRORS + (1 - MIRRORS) * pow(1 - saturate(dot(middle, to_eye)), 5);
    // The sun is the light that a white surface gives back, which is a share of 1 / PI.
    return sun_on(body) * PI * min(spread * seen, 400) * share * n_l;
}

struct Inside {
    // The light that the water itself sends to the eye, and the share of the light behind it that comes through.
    float3 light;
    float3 through;
};

// The water along a way of `length` metres that leads down from the surface with the slope `down`.
Inside inside(Body body, float3 way, float length)
{
    const float3 lost = body.absorption + body.scattering;
    const float down = max(-way.z, 0);
    // The sun comes down more steeply under water than above it.
    const float sun_down = sqrt(1 - (1 - water.light.sun_way.z * water.light.sun_way.z) / (SLOWER * SLOWER));
    const float3 sun_under = normalize(float3(water.light.sun_way.xy / SLOWER, max(sun_down, 0.1)));
    const float cosine = dot(way, sun_under);
    const float g = body.forwards;
    const float phase = (1 - g * g) / (4 * PI * pow(max(1 + g * g - 2 * g * cosine, 1e-3), 1.5));
    const float sun_enters = water.light.sun_way.z > 0 ? 0.95 * saturate(water.light.sun_way.z * 5) : 0;

    Inside result;
    result.through = exp(-lost * length);
    // Light is lost on its way down to the place and on its way to the eye.
    const float3 of_sun = lost * (1 + down / sun_down);
    const float3 of_sky = lost * (1 + down * 1.2);
    result.light = body.scattering * PI * sun_on(body) * phase * sun_enters * (1 - exp(-of_sun * length)) / of_sun;
    result.light += body.scattering * 0.5 * sky_on(body) * (1 - exp(-of_sky * length)) / of_sky;
    result.light += body.glow * (1 - result.through) / lost;
    return result;
}

// The ground where nothing is modelled: sand with darker patches, lit through the water above it.
float3 bed_at(Body body, float2 at, float depth, float detail)
{
    const float patches = smoothstep(0.45, 0.8, noise(at / 9.0) * 0.6 + noise(at / 3.1) * 0.3 + noise(at / 0.9) * 0.1);
    // Where waves stir it up it is as dark as wet sand.
    const float3 sand = body.bed * lerp(0.5, 1, smoothstep(0.05, 0.9, depth));
    const float3 grown = lerp(sand, body.bed * float3(0.3, 0.4, 0.33), patches * smoothstep(0.8, 3, depth));
    const float grain = 0.85 + 0.2 * noise(at / 1.3) + 0.1 * noise(at / 0.23);
    const float3 place = float3(at, body.level - depth);
    const WaterLight light = water_light(water.around, place, float3(0, 0, 1), water.light.sun_way, detail);
    return grown * grain * (sun_on(body) * saturate(water.light.sun_way.z) * light.sun + sky_on(body) * light.sky);
}

float foam_pattern(float2 at)
{
    Texture2DArray<float4> picture = ResourceDescriptorHeap[water.foam];
    SamplerState repeats = SamplerDescriptorHeap[water.repeats];
    const float coarse = picture.Sample(repeats, float3(at / 4.7, 0)).r;
    const float fine = picture.Sample(repeats, float3(at.yx / 1.3 + 0.37, 1)).r;
    return coarse * 0.65 + fine * 0.35;
}

// The pattern is carried along by a stream.
float foam_at(float2 at, float2 flow)
{
    const float turn = frac(water.around.seconds / CARRIED);
    const float a = foam_pattern(at - flow * (turn - 0.5) * CARRIED);
    const float b = foam_pattern(at - flow * (frac(turn + 0.5) - 0.5) * CARRIED + 3.3);
    return lerp(a, b, abs(turn * 2 - 1));
}

Pixel main(Vertex vertex)
{
    const Body body = this_body();
    const float2 rest = vertex.rest;
    const float2 dx = ddx(rest);
    const float2 dy = ddy(rest);
    const Ground ground = ground_at(body, rest);
    if (ground.edge < 0) {
        discard;
    }
    const float3 at = vertex.at;
    const float2 uv = vertex.position.xy / float2(water.view.size);
    const float away = distance(at, water.view.eye);
    const float3 way = (at - water.view.eye) / away;

    const float4 share = body.share * held_by_depth(ground.depth);
    const Current current = current_at(body, rest);
    Shape shape;
    if (body.flow_speed > 0) {
        shape = flowing_at(rest, dx, dy, share, current.flow, water.around.seconds);
    } else {
        shape = shape_at(rest, dx, dy, share);
    }
    const Surf surf = surf_at(body, rest, ground, water.around.seconds);
    float2 surf_slope = 0;
    if (body.surf + body.run_up > 0 && ground.shore < SURF_BEGINS) {
        const float step = max(0.04, away * water.view.pixel);
        const float2 beside = rest + float2(step, 0);
        const float2 before = rest + float2(0, step);
        surf_slope = float2(surf_at(body, beside, ground_at(body, beside), water.around.seconds).height,
                            surf_at(body, before, ground_at(body, before), water.around.seconds).height);
        surf_slope = clamp((surf_slope - surf.height) / step, -1.2, 1.2);
    }
    float2 slope = shape.slope + surf_slope;
    // Rings can't be told apart far away.
    const float3 rings = away < 60 ? rings_at(rest) : 0;
    slope += rings.xy;
    if (water.rain > 0 && away < 30) {
        slope += rain_at(rest, water.around.seconds) * smoothstep(30, 12, away);
    }
    if (current.stir > 0.01) {
        slope += boil_at(rest, water.around.seconds) * current.stir;
    }
    float3 normal = normalize(float3(-slope, 1));
    // Seen from above, no part of the surface faces away from the eye.
    const float facing = dot(normal, -way);
    if (facing < 0.02) {
        normal = normalize(normal - way * (0.02 - facing));
    }
    const float rough = shape.rough + body.roughness * body.roughness;

    const float fog = fog_share(water.light, water.view, at - water.view.eye);

    // What lies behind the surface.
    Texture2D<float> behind_depth = ResourceDescriptorHeap[water.behind_depth];
    Texture2D<float4> behind = ResourceDescriptorHeap[water.behind];
    SamplerState ends = SamplerDescriptorHeap[water.ends];
    const float3 under = refract(way, normal, 1 / SLOWER);
    const float straight_depth = behind_depth[uint2(vertex.position.xy)];
    const bool is_ground = straight_depth > 0;
    const float straight = is_ground ? distance(world_at(uv, straight_depth), at) : 1e4;
    const float bed = max(ground.depth + at.z - body.level - ground.level, 0.02);
    const float to_bed = bed / max(-under.z, 0.15);

    float through_it = straight;
    float2 seen_uv = uv;
    float3 seen = behind[uint2(vertex.position.xy)].rgb;
    if (is_ground) {
        const float3 target = screen_at(at + under * min(straight, 6));
        const float target_depth = behind_depth.SampleLevel(ends, saturate(target.xy), 0);
        // Take what the bent ray meets, unless that stands before the water.
        if (all(target.xy == saturate(target.xy)) && target_depth > 0) {
            const float3 met = world_at(target.xy, target_depth);
            if (met.z < at.z && dot(met - at, way) > 0) {
                seen = behind.SampleLevel(ends, target.xy, 0).rgb;
                through_it = distance(met, at);
            }
        }
    }
    seen = before_fog(water.light, fog, seen);
    // Beyond the ground that is modelled there is a bed that only the picture of the ground knows.
    const float2 bed_place = rest + under.xy * to_bed;
    // It takes over in patches, not along a line.
    const float modelled = smoothstep(0, 0.6, current_at(body, bed_place).modelled * 1.5 - noise(bed_place / 0.6) * 0.9);
    // What stands before the guessed floor stays: rocks, and whoever wades here.
    if (!is_ground || (modelled < 1 && through_it > to_bed * 0.6 - 0.05)) {
        const float guessed = is_ground ? 1 - modelled : 1;
        through_it = lerp(through_it, to_bed, guessed);
        seen = lerp(seen, bed_at(body, bed_place, bed, away * water.view.pixel), guessed);
    }
    const Inside depths = inside(body, under, through_it);
    float3 color = seen * depths.through + depths.light;

    // Light that comes through the crests towards the eye.
    const float toward = pow(saturate(dot(way, water.light.sun_way)), 3);
    const float thin = saturate(shape.height * 2.5 + 0.2) * saturate(1 - facing);
    color += body.scattering / (body.scattering + body.absorption) * sun_on(body) * toward * thin * 0.5;

    const float share_back = mirrored(max(dot(normal, -way), 0.02), rough);
    // Where one looks down into the water it mirrors so little that a rough search does.
    const uint steps = share_back < 0.04 ? 6 : 14;
    const float4 mirror = reflection(at, normal, reflect(way, normal), rough, vertex.position.xy, fog, steps);
    color = lerp(color, mirror.rgb, share_back);
    // What the water mirrors there would stand before the sun.
    color += glint(body, normal, -way, clamp(rough * 2, 0.0004, 1)) * mirror.a;

    // The lamps of a room glitter on it.
    Matter film;
    film.normal = normal;
    film.to_eye = -way;
    film.cosine = max(dot(normal, -way), 0.02);
    film.matte = 0;
    film.mirrored = MIRRORS;
    film.edge = 1;
    film.alpha = clamp(sqrt(rough * 2), 0.02, 1);
    film.mirrored_of_all = 0;
    film.again = 1;

    // Foam: on crests that break, in the surf, and in a thin line where the water ends.
    const float thickness = is_ground ? max(straight * -way.z, 0) : 10;
    const float lip = body.run_up > 0 || body.surf > 0 ? smoothstep(0.05, 0.0, thickness) * 0.8 : smoothstep(0.03, 0.0, thickness) * 0.25;
    // A stream gets white where it is shallow and fast.
    const float fast = body.flow_speed > 0 ? saturate(length(current.flow) / body.flow_speed - 1.6) * 0.5 : 0;
    const float amount =
        saturate(max(max(max(shape.foam, surf.foam), max(lip, rings.z)), max(current.stir * 0.95, fast)));
    const float pattern = foam_at(rest, current.flow);
    const float cover = smoothstep(1 - amount, 1.25 - amount, pattern) * saturate(amount * 3);
    const float3 foam = body.foam * (sun_on(body) * saturate(dot(normal, water.light.sun_way)) + sky_on(body));
    color = lerp(color, foam, cover);
    film.matte = body.foam * cover;
    film.mirrored *= 1 - cover;
    // Under the open sky the lamps of the games stand for the sun, which has been counted.
    if (body.is_open == 0) {
        const LampLight lamps =
            light_of_lamps(water.light, water.view, film, false, at - water.view.eye, uint2(vertex.position.xy));
        color += lamps.color + lamps.glint_of_baked;
    }

    // Where the water ends it has no thickness, and no edge.
    const float solid = smoothstep(0, 0.025, thickness);
    const float3 straight_behind = before_fog(water.light, fog, behind[uint2(vertex.position.xy)].rgb);
    color = lerp(straight_behind, color, max(solid, cover * 0.6));
    color = through_fog(water.light, fog * body.has_fog, color);

    Pixel pixel;
    pixel.color = float4(color, 1);
    pixel.motion = motion_of(water.view, vertex.position.xy, vertex.before);
    pixel.mask = WATER;
    return pixel;
}
