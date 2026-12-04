#version 450

// Remaster HDR display output (docs/remaster/frame.md "HDR display output"). The scene (the remaster colour
// target, or FSR's output) and the UI layer (premultiplied, display-referred sRGB) become one HDR10 (PQ,
// Rec.2020 container) or scRGB (linear Rec.709, 1.0 = 80 nits) image.
//   scene: Classic display-referred values; 1.0 is SDR white. They are decoded with the sRGB curve (extended
//          above 1), put at paper white, and highlights above it roll off to the display peak through a
//          max-RGB curve, so hue and saturation hold and nothing clips.
//   UI, HUD and movies: always at paper white, never above.
//   black: lifted to the black floor (0 = the panel's own black).

layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 fragColor;

layout(set = 0, binding = 0) uniform sampler2D scene;
layout(set = 0, binding = 1) uniform sampler2D ui;

layout(push_constant) uniform Push {
    vec4 source;  // xy scene size, z 1 = texel-exact, w 1 = scene only (no UI layer: the HUD-less frame)
    vec4 levels;  // x paper white nits, y peak nits, z black floor nits, w knee (0..1 of peak)
    vec4 mode;    // x 0 HDR10, 1 scRGB; y 1 = keep Rec.709 values in the 2020 container (no gamut map);
                  // z 1 = calibration pattern; w measured display peak (pattern reference)
} pc;

float srgbToLinear(float c)
{
    // The sRGB EOTF, continued as a power curve above 1 so overbright additive light keeps growing.
    if (c <= 0.04045) {
        return max(c, 0.0) / 12.92;
    }
    return c <= 1.0 ? pow((c + 0.055) / 1.055, 2.4) : pow(c, 2.4);
}

vec3 srgbToLinear(vec3 c)
{
    return vec3(srgbToLinear(c.r), srgbToLinear(c.g), srgbToLinear(c.b));
}

// Max-RGB highlight roll-off: identity to the knee, then an exponential shoulder that reaches the peak only
// at infinity. Scaling all three channels by one factor keeps the hue and the saturation.
vec3 rollOff(vec3 nits)
{
    float peak = pc.levels.y;
    float knee = min(pc.levels.x, peak * pc.levels.w);
    float m = max(max(nits.r, nits.g), nits.b);
    if (m <= knee || m <= 0.0) {
        return nits;
    }
    float range = max(peak - knee, 1e-3);
    float mapped = knee + range * (1.0 - exp(-(m - knee) / range));
    return nits * (mapped / m);
}

vec3 pqEncode(vec3 nits)
{
    const float m1 = 0.1593017578125;
    const float m2 = 78.84375;
    const float c1 = 0.8359375;
    const float c2 = 18.8515625;
    const float c3 = 18.6875;
    vec3 y = pow(clamp(nits / 10000.0, 0.0, 1.0), vec3(m1));
    return pow((c1 + c2 * y) / (1.0 + c3 * y), vec3(m2));
}

const mat3 kRec709ToRec2020 = mat3(
    0.6274040, 0.0690970, 0.0163916,
    0.3292820, 0.9195400, 0.0880132,
    0.0433136, 0.0113612, 0.8955950);

vec4 encode(vec3 nits709)
{
    if (pc.mode.x > 0.5) {
        return vec4(nits709 / 80.0, 1.0); // scRGB
    }
    vec3 container = pc.mode.y > 0.5 ? nits709 : kRec709ToRec2020 * nits709;
    return vec4(pqEncode(container), 1.0);
}

// Linear scene light (1.0 = SDR white) to display nits: paper white, roll-off, black floor.
vec3 linearNits(vec3 linear)
{
    vec3 nits = rollOff(max(linear, vec3(0.0)) * pc.levels.x);
    // Black floor: a linear lift that leaves the peak where it is.
    float black = pc.levels.z;
    return black + nits * (1.0 - black / max(pc.levels.y, 1.0));
}

float finiteOrBlack(float v)
{
    return isnan(v) || isinf(v) ? 0.0 : clamp(v, 0.0, 65504.0);
}

vec3 finiteOrBlack(vec3 c)
{
    return vec3(finiteOrBlack(c.r), finiteOrBlack(c.g), finiteOrBlack(c.b));
}

vec3 sceneNits(vec3 c)
{
    return linearNits(srgbToLinear(max(c, vec3(0.0))));
}

// Calibration pattern (the HDR calibration screen and the readback tests). Bands, top to bottom:
//   0.00-0.25 black floor: steps at black + {0, .005, .01, .02, .05, .1, .2, .5} nits through the scene curve
//   0.25-0.50 peak: a small box at 10000 nits with an inner square at the set peak; raise the peak until the
//             square disappears, then step back (never a full-screen high-nit field)
//   0.50-0.75 paper white: left UI white, right scene white; they should match
//   0.75-1.00 hue ramp: six hues, linear light 0..8x SDR white left to right, through the real roll-off (the
//             ramp scales in linear light, so any chromaticity change along a row is the curve's own)
vec3 calibration(vec2 uv)
{
    vec3 background = vec3(pc.levels.z);
    if (uv.y < 0.25) {
        // No local arrays here: the AMD Vulkan compiler mixed two dynamically indexed local arrays in this
        // function (the black steps read the hue table). Selects instead.
        int step = clamp(int(uv.x * 8.0), 0, 7);
        float extra = step == 0 ? 0.0 : step == 1 ? 0.005
            : step == 2                           ? 0.01
            : step == 3                           ? 0.02
            : step == 4                           ? 0.05
            : step == 5                           ? 0.1
            : step == 6                           ? 0.2
                                                  : 0.5;
        return vec3(pc.levels.z + extra);
    }
    if (uv.y < 0.5) {
        vec2 local = vec2((uv.x - 0.4) / 0.2, (uv.y - 0.275) / 0.2);
        if (local.x < 0.0 || local.x > 1.0 || local.y < 0.0 || local.y > 1.0) {
            return background;
        }
        bool inner = abs(local.x - 0.5) < 0.2 && abs(local.y - 0.5) < 0.2;
        return vec3(inner ? pc.levels.y : 10000.0);
    }
    if (uv.y < 0.75) {
        if (uv.x < 0.1 || uv.x > 0.9 || uv.y < 0.55 || uv.y > 0.70) {
            return background;
        }
        return uv.x < 0.5 ? vec3(pc.levels.x) : sceneNits(vec3(1.0));
    }
    int hue = clamp(int((uv.y - 0.75) / 0.25 * 6.0), 0, 5);
    vec3 tint = hue == 0 ? vec3(1.0, 0.25, 0.25) : hue == 1 ? vec3(1.0, 1.0, 0.25)
        : hue == 2                                          ? vec3(0.25, 1.0, 0.25)
        : hue == 3                                          ? vec3(0.25, 1.0, 1.0)
        : hue == 4                                          ? vec3(0.25, 0.25, 1.0)
                                                            : vec3(1.0, 0.25, 1.0);
    return linearNits(srgbToLinear(tint) * uv.x * 8.0);
}

void main()
{
    vec3 nits;
    if (pc.mode.z > 0.5) {
        nits = calibration(vUv); // the UI (the calibration panel) still goes over it
    } else {
        vec3 c = pc.source.z > 0.5 ? texelFetch(scene, ivec2(gl_FragCoord.xy), 0).rgb : texture(scene, vUv).rgb;
        // A NaN or Inf from any pass before (max() with a NaN is undefined) is black, never a full-scale PQ
        // code; finite values stay below half float's largest.
        c = finiteOrBlack(c);
        // Never above the panel's peak (levels.y, clamped to the display's MaxLuminance on the CPU side).
        nits = min(sceneNits(c), vec3(pc.levels.y));
    }
    vec4 layer = pc.source.w > 0.5 ? vec4(0.0) : texelFetch(ui, ivec2(gl_FragCoord.xy), 0);
    if (layer.a > 0.0) {
        vec3 straight = layer.rgb / layer.a;
        vec3 uiNits = srgbToLinear(clamp(straight, 0.0, 1.0)) * pc.levels.x;
        nits = uiNits * layer.a + nits * (1.0 - layer.a);
    }
    fragColor = encode(nits);
}
