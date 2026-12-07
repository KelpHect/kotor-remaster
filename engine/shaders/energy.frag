#version 450
#extension GL_GOOGLE_include_directive : require

// Remaster sci-fi energy surfaces (lane holo, docs/remaster/scifi.md), on the remaster scene targets (HDR colour,
// motion, reactive). The colour target is display-encoded like the Classic output (docs/remaster/frame.md "HDR
// scene colour"), unclamped: values past 1 are the HDR light the bloom spreads. Built twice:
//   energy.frag        with energy.vert: the saber blade and its swing sweep, the hologram, the force field
//                      (the additive pipeline, retail's SRC_ALPHA / ONE);
//   energy_overlay.frag with scene_rm.vert: the screen overlay over a screen batch already drawn, on a multiply
//                      pipeline: a pixel grid and a refresh shimmer that scale what the scene drew.
// Each keeps what retail drew as its base: the shipped texture, its cycle cells and UV scroll (pc.uv).

#include "energy_common.glsl"

layout(location = 0) in vec3 vWorld;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec2 vTexCoord;
layout(location = 3) in vec2 vTexCoord1;
layout(location = 4) in vec4 vTint;
layout(location = 5) in vec3 vLit;
layout(location = 6) in vec4 vClip;
layout(location = 7) in vec4 vPreviousClip;

layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec2 fragMotion;
layout(location = 2) out float fragReactive;

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
    vec4 previousModelRows[3];
    vec4 motion;
    vec4 ambient;           // rgb, w = fog far
    vec4 lightPositions[3]; // energy parameters (energy_common.glsl)
    uint lightColours[4];
    vec4 fogColor;          // rgb, w = fog on
    vec4 eye;               // xyz, w = fog near
    vec4 uv;                // scale u v, offset u v
    vec4 params;
} pc;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams; // w: the texture mip bias for the temporal upscaler
} frame;

vec4 sampleBase(vec2 offset)
{
    return texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw + offset, frame.frameParams.w);
}

void writeTargets(vec4 colour, float reactive)
{
    vec2 current = vClip.xy / vClip.w;
    vec2 previous = vPreviousClip.xy / max(vPreviousClip.w, 1e-6);
    fragMotion = vPreviousClip.w > 1e-6 ? (previous - current) * 0.5 : vec2(0.0); // masked by the blend pipelines
    fragColor = colour;
    fragReactive = clamp(reactive, 0.0, 0.9);
}

// Fog as a fade: an energy surface is light, it never takes the fog's colour on.
float fogKeep()
{
    if (pc.fogColor.w < 0.5) {
        return 1.0;
    }
    return 1.0 - clamp((length(vWorld - pc.eye.xyz) - pc.eye.w) / max(pc.ambient.w - pc.eye.w, 1.0), 0.0, 1.0);
}

float facing()
{
    vec3 n = normalize(vNormal);
    return abs(dot(n, normalize(pc.eye.xyz - vWorld)));
}

#ifndef ENERGY_OVERLAY
// The blade: retail's w_lsabre texture is a radial glow, white at the centre line and the blade's colour
// falling off around it. Its whiteness (the lowest channel) is the core, its brightness the profile: the core goes
// white-hot past 1 and the colour falls off as a smooth HDR glow in a deeper shade of the blade's colour.
// The swing (the motion trail): retail draws a moving blade as its sweep (Geometry.cpp, PartLightsaber 00471860):
// strips from where the blade was to where it is (and, extrapolated, where it goes), every strip row taking one row of
// the blade's texture coordinates, so along the motion the texture never changes and its mapping is degenerate (the
// screen derivatives of the UVs are parallel). Shaded as the blade, every strip is the white core: a white sheet the
// width of the swing. There the blade becomes its trail instead: no white core, a veil of its coloured glow
// (sabers.trail), so a swing reads as a coloured arc; a blade swaying at idle sweeps only centimetres and stays
// the blade (lightPositions[2].x, the sweep's reach). The blade itself is the sweep's
// two fins (the rows across the blade, a full 2D mapping): core and glow.
vec4 saber(out float reactive)
{
    vec4 texel = sampleBase(vec2(0.0));
    vec3 colour = pc.lightPositions[0].rgb;
    float flicker = pc.lightPositions[1].y;
    float profile = max(texel.r, max(texel.g, texel.b));
    float whiteness = min(texel.r, min(texel.g, texel.b));
    float core = smoothstep(0.5, 0.9, whiteness);
    float coreLight = 2.3 * pc.lightPositions[2].z * core * flicker;
    // The glow in a deeper shade of the blade's colour (the light of a plasma is saturated; only its centre
    // clips to white), so the bloom around the blade keeps the colour.
    vec3 deep = pow(colour, vec3(1.7));
    // The glow reaches exactly zero before the blade planes' edges (the texture's faint rim stays dark), so the planes
    // never show as a rectangle, however bright the night exposure lifts them.
    float halo = smoothstep(0.12, 1.0, profile);
    vec3 glow = deep * (halo * halo * 2.4 + halo * 0.3) * pc.lightPositions[2].w;
    // The hot centre is white, its edge already the blade's colour: the core blends into the glow, not onto it.
    vec3 hot = mix(deep, vec3(1.0), 0.35 + 0.65 * core * core) * coreLight;
    vec2 du = dFdx(vTexCoord);
    vec2 dv = dFdy(vTexCoord);
    float spread = length(du) * length(dv);
    float sweep = spread > 1e-12 ? 1.0 - smoothstep(0.04, 0.2, abs(du.x * dv.y - du.y * dv.x) / spread) : 0.0;
    // A blade swaying at idle is all sweep too (its strips are its core line): only a real swing becomes the trail.
    float swing = smoothstep(0.06, 0.2, pc.lightPositions[2].x);
    sweep *= swing;
    // The veil: the core row's colour, brightest along the blade's length where the core runs (the strip's texel), in
    // the deep shade with a little white, so a fast arc glows coloured and never white.
    vec3 veil = mix(deep, vec3(1.0), 0.12) * (0.25 + 0.5 * profile) * 0.6 * pc.lightPositions[1].w;
    vec3 light = mix(glow + hot, veil, sweep);
    // While the blade truly swings, VulkanSciFi drawSaberRibbons draws the blade and its ribbon: retail's sweep (and
    // its two fins 12 ms behind and ahead of the blade) fade out, so a swing never reads as a fan.
    light *= 1.0 - swing;
    float alpha = texel.a * vTint.a;
    vec3 rgb = light * fogKeep() * pc.lightPositions[2].y;
    // Thin and fast: FSR must take the blade and its sweep from this frame, not its history.
    // Only where the blade visibly shines: a reactive rim over the dark planes would show the raw, unaccumulated frame
    // behind them (a grey plate over noisy grass at night).
    reactive = mix(min(max(halo * 1.5, core), 1.0), 0.8, sweep) * alpha * 0.9;
    return vec4(rgb, alpha);
}

// The saber ribbon (VulkanSciFi drawSaberRibbons, energy_common.glsl ENERGY_SABER_RIBBON). The ribbon: the blade's path
// as a thin curved band, brightest toward the tip (it moves fastest) and fading fast with age, soft at both long
// edges, a touch of white only right behind the blade. The blade (uv.y < 0), drawn while it swings: a camera-facing
// strip with a white core and its coloured glow, as saber() draws a blade at rest.
vec4 saberRibbon(out float reactive)
{
    vec3 colour = pc.lightPositions[0].rgb;
    vec3 deep = pow(colour, vec3(1.7));
    float flicker = pc.lightPositions[1].y;
    float weight = vTint.a;
    vec3 light;
    if (vTexCoord.y < 0.0) {
        float s = abs(vTexCoord.x);
        float tipEnd = 1.0 - smoothstep(0.9, 1.0, vTexCoord1.x);
        float core = exp(-s * s * 45.0) * tipEnd;
        float glow = max(exp(-s * s * 6.0) - exp(-6.0), 0.0) * tipEnd;
        vec3 hot = mix(deep, vec3(1.0), 0.35 + 0.65 * core) * core * 2.3 * pc.lightPositions[2].z * flicker;
        light = (hot + deep * glow * 1.4 * pc.lightPositions[2].w) * weight;
        reactive = clamp(max(core, glow) * 1.2, 0.0, 1.0) * weight * 0.9;
    } else {
        float across = clamp(vTexCoord.x, 0.0, 1.0);
        float age = clamp(vTexCoord.y, 0.0, 1.0);
        float edges = smoothstep(0.0, 0.55, across) * (1.0 - smoothstep(0.88, 1.0, across));
        float fade = pow(1.0 - age, 3.0);
        float behind = smoothstep(0.0, 0.03, age); // the blade itself sits at age 0
        float w = edges * fade * behind * weight;
        light = (deep * 1.3 + vec3(0.35) * exp(-age * 14.0)) * w * pc.lightPositions[1].w * flicker;
        reactive = clamp(w * 1.5, 0.0, 1.0) * 0.8;
    }
    return vec4(light * fogKeep() * pc.lightPositions[2].y, 1.0);
}

// The hologram: the shipped texture (its 2x2 cycle cells) with chromatic flicker, scanlines in world height,
// a fresnel rim, a climbing interference band and glitch bursts, all additive and a little past 1.
vec4 hologram(out float reactive)
{
    float clock = pc.lightPositions[1].x;
    float seed = pc.lightPositions[1].z;
    float band = hologramBand(vWorld.z, clock, seed);
    float glitch = hologramGlitch(clock, seed);
    float jitter = pc.lightPositions[2].z;
    vec2 split = vec2(0.0025 + jitter * (0.006 * band + 0.012 * glitch), 0.0);
    vec4 texel = sampleBase(vec2(0.0));
    vec3 base = vec3(sampleBase(split).r, texel.g, sampleBase(-split).b);
    // Scanlines: about 90 per metre of height, drifting up; they fade out where they would alias.
    float lines = vWorld.z * 90.0 - clock * 1.5;
    float aa = clamp(1.0 - fwidth(lines) * 1.6, 0.0, 1.0);
    float scan = 1.0 - pc.lightPositions[2].w * 0.42 * aa * (0.5 - 0.5 * cos(lines * 6.2831853));
    vec3 tint = pc.lightPositions[0].rgb;
    float rim = pow(1.0 - facing(), 2.0);
    float flicker = 0.93 + 0.05 * sin(clock * 47.0 + seed) + 0.03 * sin(clock * 113.0 + seed * 3.0) - 0.35 * glitch;
    vec3 light = base * scan * 1.35 + tint * (rim * 0.9 + band * 0.35) * (0.35 + dot(base, vec3(0.333)));
    float alpha = texel.a * vTint.a;
    vec3 rgb = light * flicker * fogKeep() * pc.lightPositions[2].y;
    reactive = (0.35 + 0.4 * band + 0.5 * glitch) * alpha;
    return vec4(rgb, alpha);
}

// The force field: the shipped cycle under two drifting layers of energy, a hexagonal cell lattice that
// brightens in waves, a fresnel rim and a glow along the field's edges (where it meets the frame).
vec4 forceField(out float reactive)
{
    float clock = pc.lightPositions[1].x;
    float seed = pc.lightPositions[1].z;
    vec4 texel = sampleBase(vec2(0.0));
    vec3 tint = pc.lightPositions[0].rgb;
    // The field's own plane: its mesh UVs (0..1 over a door's field), in metres-ish cells.
    vec2 p = vTexCoord * vec2(6.0, 9.0);
    float flow = energyNoise(p + vec2(0.0, clock * 1.3)) * 0.6 + energyNoise(p * 2.3 - vec2(clock * 0.7, clock * 2.1)) * 0.4;
    // Hex lattice: distance to the nearest cell edge.
    vec2 h = p * vec2(1.0, 1.1547);
    h.x += mod(floor(h.y), 2.0) * 0.5;
    vec2 cell = fract(h) - 0.5;
    float edgeDistance = 0.5 - max(abs(cell.x), abs(cell.y) * 0.866 + abs(cell.x) * 0.5);
    float lattice = smoothstep(0.08, 0.0, edgeDistance) * (0.4 + 0.6 * smoothstep(0.6, 1.0, energyNoise(floor(h) * 0.7 + clock * 0.8 + seed)));
    float rim = pow(1.0 - facing(), 2.5);
    vec2 border = min(fract(vTexCoord), 1.0 - fract(vTexCoord));
    float edge = smoothstep(0.08, 0.0, min(border.x, border.y));
    float pulse = 0.85 + 0.15 * sin(clock * 5.0 + vTexCoord.y * 12.0 + seed);
    vec3 light = texel.rgb * (0.7 + 0.6 * flow) * pulse + tint * (lattice * 0.55 + flow * flow * 0.25)
        + tint * (rim + edge * 1.4) * pc.lightPositions[2].z;
    float alpha = max(texel.a * vTint.a, 0.0);
    vec3 rgb = light * fogKeep() * pc.lightPositions[2].y;
    reactive = (0.25 + 0.35 * lattice + 0.3 * edge) * alpha;
    return vec4(rgb, alpha);
}
#endif

#ifdef ENERGY_OVERLAY
// The screen overlay, over the screen as the scene drew it, on a multiply pipeline (VulkanScene::energy_.modulate:
// DST_COLOR / ZERO): it scales what is there, lane/emissive's glow included. At close range an RGB-stripe pixel
// grid on the texture's own texels (it fades out as the texels shrink below a few pixels), a slow refresh band
// rolling down and a mild flicker. Only the screen's lit face takes it (saturated, not dark texels: lane/emissive's
// chroma rule), so the housing stays as drawn.
vec4 screen(out float reactive)
{
    float clock = pc.lightPositions[1].x;
    float seed = pc.lightPositions[1].z;
    vec4 texel = sampleBase(vec2(0.0));
    float high = max(texel.r, max(texel.g, texel.b));
    float low = min(texel.r, min(texel.g, texel.b));
    float face = smoothstep(0.12, 0.3, high) * smoothstep(0.25, 0.5, (high - low) / max(high, 1e-3));
    vec2 size = vec2(textureSize(sceneTexture, 0));
    vec2 texelPos = (vTexCoord * pc.uv.xy + pc.uv.zw) * size * 2.0; // two display pixels per texel
    vec2 footprint = fwidth(texelPos);
    float near = 1.0 - smoothstep(0.18, 0.45, max(footprint.x, footprint.y));
    vec2 cellPos = fract(texelPos);
    // Subpixels: three vertical stripes per pixel, a dark gap between rows; the mean stays about 1.
    float stripe = floor(cellPos.x * 3.0);
    vec3 mask = stripe < 0.5 ? vec3(1.0, 0.45, 0.45) : stripe < 1.5 ? vec3(0.45, 1.0, 0.45)
                                                                    : vec3(0.45, 0.45, 1.0);
    float rowGap = smoothstep(0.0, 0.14, cellPos.y) * smoothstep(1.0, 0.86, cellPos.y);
    vec3 grid = mix(vec3(1.0), mask * (0.45 + 0.55 * rowGap) * 1.75, near * min(pc.lightPositions[2].z, 1.0));
    // Refresh: a soft band rolling down the screen about once a second, and a faint fast flicker.
    float roll = fract(vTexCoord.y * 0.5 - clock * 0.9 + seed);
    float refresh = 1.0 + 0.12 * smoothstep(0.9, 1.0, roll) - 0.04 * smoothstep(0.0, 0.6, roll);
    float flicker = 1.0 + 0.03 * sin(clock * 59.0 + seed) + 0.015 * sin(clock * 7.3 + seed * 2.0);
    vec3 scale = grid * mix(1.0, refresh * flicker, min(pc.lightPositions[2].w, 2.0));
    float amount = face * fogKeep() * pc.lightPositions[2].y;
    reactive = 0.0;
    return vec4(mix(vec3(1.0), scale, amount), 1.0);
}
#endif

void main()
{
    float reactive = 0.0;
    vec4 colour = vec4(0.0);
#ifdef ENERGY_OVERLAY
    colour = screen(reactive);
#else
    float kind = pc.lightPositions[0].w;
    if (abs(kind - ENERGY_SABER) < 0.5) {
        colour = saber(reactive);
    } else if (abs(kind - ENERGY_SABER_RIBBON) < 0.5) {
        colour = saberRibbon(reactive);
    } else if (abs(kind - ENERGY_HOLOGRAM) < 0.5) {
        colour = hologram(reactive);
    } else {
        colour = forceField(reactive);
    }
#endif
    writeTargets(colour, reactive);
}
