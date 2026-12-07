// Remaster vegetation, lane nature (docs/remaster/nature.md): wind on foliage, in the vertex shader (scene.vert
// built with NATURE). Included after the frame block, which carries the nature fields (VulkanScene::setRemasterPass).
//
// The draw's nature key is its first instance (gl_InstanceIndex: every scene draw is one instance), packed by
// VulkanScene::natureKey:
//   bits 0-1   class: 0 still, 1 rooted (held at its lowest point), 2 hanging (held at its top), 3 grass blade
//   bits 2-17  the batch's lowest z, (z + 1000) / 0.05 (model space)
//   bits 18-29 the batch's height, / 0.02 m
//   bits 30-31 flex: x1, x0.5, x1.6, x2.4
// Grass blades carry their own data in the tint attribute (kotor/Nature.h buildNatureGrass): x the height
// fraction (0 root, 1 tip), y the blade's random, z its height in metres.
//
// Everything is a function of the scene clock (frame.natureWind.w), so a --record-fps recording is the same on
// every run, and of the clock of the last frame (frame.natureTime.x) for the motion vectors.

const float kNatureTau = 6.2831853;

uint natureHashU(uint x)
{
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

float natureHash(ivec3 c)
{
    uint h = natureHashU(uint(c.x) + natureHashU(uint(c.y) + natureHashU(uint(c.z))));
    return float(h & 0xFFFFFFu) * (1.0 / 16777216.0);
}

// Smooth value noise, 0..1.
float natureNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = p - i;
    f = f * f * (3.0 - 2.0 * f);
    ivec3 c = ivec3(ivec2(i), 0);
    float a = natureHash(c);
    float b = natureHash(c + ivec3(1, 0, 0));
    float d = natureHash(c + ivec3(0, 1, 0));
    float e = natureHash(c + ivec3(1, 1, 0));
    return mix(mix(a, b, f.x), mix(d, e, f.x), f.y);
}

uint natureKind(uint key)
{
    return key & 3u;
}

const float kNatureFlex[4] = float[4](1.0, 0.5, 1.6, 2.4);

float natureFlex(uint key)
{
    return kNatureFlex[key >> 30u];
}

// The gust at a point: waves rolling downwind at the gust speed over a patchy field drifting with the wind.
// About 0.1 .. 1.3; 0.75 throughout without gustiness.
float natureGust(vec2 p, float t)
{
    vec2 wind = frame.natureWind.xy;
    float along = dot(p, wind);
    float across = dot(p, vec2(-wind.y, wind.x));
    float s = t - along / frame.natureTime.z;
    float wave = 0.55 + 0.25 * sin(s * 0.61) + 0.13 * sin(s * 1.37 + 1.9) + 0.07 * sin(s * 3.1 + 0.4);
    float field = natureNoise(vec2((along - t * frame.natureTime.z) * 0.025, across * 0.04));
    return mix(0.75, wave * (0.7 + 0.6 * field), frame.natureTime.y);
}

// The world-space offset of a vertex at time t. `local` is the model-space position (the key's base and height
// are in model space), `world` the unmoved world position, `normal` the world normal, `blade` the grass data.
vec3 natureSway(uint key, vec3 local, vec3 world, vec3 normal, vec3 blade, float t)
{
    uint kind = natureKind(key);
    vec2 wind = frame.natureWind.xy;
    vec2 side = vec2(-wind.y, wind.x);
    float strength = frame.natureWind.z * natureFlex(key);
    float gust = natureGust(world.xy, t);
    if (kind == 3u) {
        // A blade bends from its root: the tip leans downwind with the gust and flutters at its own rate, and drops
        // as it bends so its length stays about the same.
        float height = max(blade.z, 0.05);
        float flutter = sin(t * kNatureTau * (0.9 + 0.8 * blade.y) + blade.y * kNatureTau);
        float bend = frame.natureAmp.w * strength * (0.55 * gust + 0.12 * flutter);
        bend = clamp(bend, -0.75, 0.75) * height;
        vec2 push = wind * bend + side * (0.12 * flutter * frame.natureAmp.w * strength * height);
        float drop = min(dot(push, push) / (2.0 * height), 0.6 * height);
        return vec3(push, -drop) * blade.x;
    }
    float base = float((key >> 2u) & 0xFFFFu) * 0.05 - 1000.0;
    float height = max(float((key >> 18u) & 0xFFFu) * 0.02, 0.1);
    float h = clamp((local.z - base) / height, 0.0, 1.0);
    if (kind == 2u) {
        h = 1.0 - h;
    }
    // Trunk: a lean with the gust and a slow swing at the plant's own rate (tall plants swing slower); plants a few
    // metres apart swing out of step.
    float phase = natureNoise(world.xy * 0.12) * kNatureTau;
    float rate = 0.22 + 0.8 / sqrt(height + 1.0);
    float swing = sin(t * kNatureTau * rate + phase);
    float trunk = frame.natureAmp.x * strength * height * gust * (0.6 + 0.4 * swing);
    vec3 offset = vec3(wind * (trunk * h * h), 0.0);
    if (kind == 2u) {
        offset.xy += side * (trunk * 0.45 * sin(t * kNatureTau * rate * 1.3 + phase * 1.7) * h * h);
    }
    // Branches: a flutter across and along the wind, each patch of the plant in its own phase.
    float weight = 0.3 + 0.7 * h;
    float branchPhase = natureNoise(world.xy * 0.6 + vec2(world.z * 0.37)) * kNatureTau;
    float branch = frame.natureAmp.y * strength * (0.35 + 0.65 * gust) * weight;
    offset += vec3(side * sin(t * kNatureTau * 1.05 + branchPhase) + wind * (0.6 * sin(t * kNatureTau * 1.55 + branchPhase * 1.3)),
                   0.5 * sin(t * kNatureTau * 1.35 + branchPhase * 0.7))
        * branch;
    // Leaves: a fast, tiny jitter along the leaf's normal.
    float leafPhase = natureHash(ivec3(floor(world * 9.0)));
    float leaf = frame.natureAmp.z * strength * gust * weight;
    offset += normal * (sin(t * kNatureTau * (3.5 + 3.0 * leafPhase) + leafPhase * kNatureTau) * leaf);
    return offset;
}

// The grass blade's distance LOD (frame.natureGrass x: full density out to, y: the field's end): past x only the
// blades whose random is under x / d stay (kotor::natureGrassShare; the CPU draws just those, a bin's blades being
// sorted by their random) and they widen along their yaw by d / x, up to 3.5 times, so the field covers about the
// same share of the ground. A blade crossing its threshold grows from or shrinks to its root, and over the last
// 15 % before the end every blade shrinks, so the field has no ring and no edge. Returns this vertex's offset:
// `blade` the tint data, `side` its signed half width (the normal's z).
vec3 natureGrassShape(vec3 world, vec3 eye, vec3 blade, float side)
{
    float d = length(world.xy - eye.xy);
    float near = frame.natureGrass.x;
    float share = d > near ? near / d : 1.0;
    float grow = clamp((share - blade.y) / (0.25 * share), 0.0, 1.0);
    grow *= 1.0 - smoothstep(0.85 * frame.natureGrass.y, frame.natureGrass.y, d);
    float scaled = blade.y * 61.0; // kotor::natureGrassTurn
    float turn = (scaled - floor(scaled)) * kNatureTau;
    float widen = min(1.0 / share, 3.5) - 1.0;
    return vec3(vec2(cos(turn), sin(turn)) * (side * widen), -blade.x * blade.z * (1.0 - grow));
}
