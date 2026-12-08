#version 450
#extension GL_GOOGLE_include_directive : require

// Remaster sci-fi energy surfaces (lane holo, docs/remaster/scifi.md), on the remaster scene targets (HDR colour,
// motion, reactive). The colour target is display-encoded like the Classic output (docs/remaster/frame.md "HDR
// scene colour"), unclamped: values past 1 are the HDR light the bloom spreads. Built twice:
//   energy.frag        with energy.vert: the saber blade's volume and its trail, the hologram, the force field
//                      (the additive pipeline, retail's SRC_ALPHA / ONE);
//   energy_overlay.frag with scene_rm.vert: the screen overlay over a screen batch already drawn, on a multiply
//                      pipeline: a pixel grid and a refresh shimmer that scale what the scene drew.
// The hologram, force field and screen keep what retail drew as their base: the shipped texture, its cycle cells and
// UV scroll (pc.uv). The blade keeps retail's colour (its texture's), length and power clips (its posed lines).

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
#ifndef ENERGY_OVERLAY
// The saber volume: the scene depth (read-only around its draws), when pc.lightPositions[2].x is 1.
layout(set = 1, binding = 0) uniform sampler2D sceneDepth;
#endif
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
// Lane saber: the blade as a volume (VulkanScene::drawSaberBlades; its lines and radii: energy_common.glsl
// ENERGY_SABER). Shaded on the faces of a box around the blade; every pixel integrates, along its eye ray, the light
// of Gaussian tubes around the blade's line in closed form: a white-hot core, the coloured glow and a wide halo, so it
// looks the same round blade from the side, at a slant and end-on (the ray then runs down the whole core: a white
// disc in a coloured ring). The glow's width hums along the blade; the brightness flickers with the blade's light. A
// swing leaves a trail: the surface the blade swept over a short arc, a faint veil with no edges (a film camera's
// motion blur) rather than ghost blades. Every integral stops at the opaque
// surface the pixel sees (the scene depth): the box's near face can be in front of a body the blade is behind, and
// the glow must not shine through it.

// erf, |error| below 2e-4 (Winitzki).
float bladeErf(float x)
{
    float x2 = x * x;
    float t = x2 * (1.2732395 + 0.147 * x2) / (1.0 + 0.147 * x2);
    return sign(x) * sqrt(1.0 - exp(-t));
}

// The integral along the ray o + d t (0 <= t <= tMax, d unit) of exp(-r^2 / s^2), r the distance to the line a..b, inside the
// segment's two end planes; over s sqrt(pi), so a ray crossing the axis at right angles reads exp(-d^2 / s^2) (1 on
// the axis) and one running down the axis reads length / (s sqrt(pi)). `along` (0 base .. 1 tip) is where on the
// segment the ray passes nearest, `nearest` how near.
float bladeTube(vec3 o, vec3 d, vec3 a, vec3 b, float s, float tMax, out float along, out float nearest)
{
    vec3 ab = b - a;
    float len = length(ab);
    vec3 u = len > 1e-5 ? ab / len : vec3(0.0, 0.0, 1.0);
    vec3 w = o - a;
    float wu = dot(w, u);
    float du = dot(d, u);
    vec3 wp = w - u * wu;
    vec3 dp = d - u * du;
    float sin2 = dot(dp, dp);
    float t0 = 0.0;
    float t1 = 1e4;
    if (abs(du) > 1e-6) {
        float ta = -wu / du;
        float tb = (len - wu) / du;
        t0 = max(min(ta, tb), 0.0);
        t1 = max(ta, tb);
    } else if (wu < 0.0 || wu > len) {
        t1 = -1.0;
    }
    t1 = min(t1, tMax);
    float wd = dot(wp, dp);
    float tc = sin2 > 1e-8 ? -wd / sin2 : 0.5 * (t0 + max(t1, t0));
    float d2 = sin2 > 1e-8 ? max(dot(wp, wp) - wd * wd / sin2, 0.0) : dot(wp, wp);
    float tn = clamp(tc, t0, max(t0, t1));
    along = clamp((wu + du * tn) / max(len, 1e-5), 0.0, 1.0);
    nearest = sqrt(max(sin2 * tn * tn + 2.0 * wd * tn + dot(wp, wp), 0.0));
    if (t1 <= t0) {
        return 0.0;
    }
    float k = sqrt(sin2) / s;
    float x0 = (t0 - tc) * k;
    float x1 = (t1 - tc) * k;
    // The mean of exp(-x^2) over x0..x1 (the erf difference over the span), times the span in t.
    float mean = x1 - x0 > 1e-3 ? (bladeErf(x1) - bladeErf(x0)) * 0.8862269 / (x1 - x0) : exp(-x0 * x0);
    return exp(-d2 / (s * s)) * (t1 - t0) * mean / (s * 1.7724539);
}

// A tube with a round tip: past the tip's end plane a Gaussian ball at the tip takes over; the share of the ball in
// front of tMax (a surface cutting through it hides the rest).
float bladeCapsule(vec3 o, vec3 d, vec3 a, vec3 b, float s, float tMax, out float along, out float nearest)
{
    float tube = bladeTube(o, d, a, b, s, tMax, along, nearest);
    float tb = dot(b - o, d);
    vec3 off = o + d * max(tb, 0.0) - b;
    float ball = tb > 0.0 ? exp(-dot(off, off) / (s * s)) * clamp(0.5 + 0.5 * bladeErf((tMax - tb) / s), 0.0, 1.0)
                          : 0.0;
    return max(tube, ball);
}

// How far along the eye ray (o + d t) the opaque surface of this pixel lies: the scene depth's t (no limit over the
// sky, or without the depth). The depth is the jittered projection's; the jitter moves x and y only.
float sceneReach(vec3 o, vec3 d)
{
    if (pc.lightPositions[2].x < 0.5) {
        return 1e4;
    }
    float z = texelFetch(sceneDepth, ivec2(gl_FragCoord.xy), 0).r;
    if (z >= 1.0) {
        return 1e4;
    }
    vec4 eyeClip = frame.viewProjection * vec4(o, 1.0);
    vec4 rayClip = frame.viewProjection * vec4(d, 0.0);
    // z = (eyeClip.z + t rayClip.z) / (eyeClip.w + t rayClip.w), solved for t.
    float denominator = z * rayClip.w - rayClip.z;
    if (abs(denominator) < 1e-12) {
        return 1e4;
    }
    float t = (eyeClip.z - z * eyeClip.w) / denominator;
    return t > 0.0 ? t : 1e4;
}

vec4 saberVolume(out float reactive)
{
    vec3 o = pc.eye.xyz;
    vec3 d = normalize(vWorld - o);
    float reach = sceneReach(o, d);
    vec3 a0 = pc.modelRows[0].xyz;
    vec3 b0 = pc.modelRows[1].xyz;
    float coreRadius = pc.modelRows[0].w;
    float glowRadius = pc.modelRows[1].w;
    float haloRadius = pc.modelRows[2].w;
    float margin = pc.previousModelRows[0].w;
    vec3 colour = pc.lightPositions[0].rgb;
    float clock = pc.lightPositions[1].x;
    float flicker = pc.lightPositions[1].y;
    float seed = pc.lightPositions[1].z;
    float trailKnob = pc.lightPositions[1].w;
    // A pixel's width at the blade: a core thinner than that widens to it and dims as it does (the same light), so a
    // far blade stays a steady line instead of crawling.
    vec3 ab = b0 - a0;
    float h = clamp(dot(o - a0, ab) / max(dot(ab, ab), 1e-8), 0.0, 1.0);
    float foot = max(length(fwidth(d)), 1e-6) * length(a0 + ab * h - o);
    float along;
    float nearest;
    // The hum: the glow's width breathes along the blade, a few percent, drifting up it.
    bladeTube(o, d, a0, b0, glowRadius, 1e4, along, nearest);
    float hum = 1.0 + 0.09 * (energyNoise(vec2(along * 7.0 - clock * 21.0, seed * 3.1 + clock * 2.3)) - 0.5);
    float sc = max(coreRadius, 0.6 * foot);
    float sg = max(glowRadius * hum, 0.6 * foot);
    float sh = max(haloRadius, 0.6 * foot);
    float c = bladeCapsule(o, d, a0, b0, sc, reach, along, nearest) * coreRadius / sc;
    float g = bladeCapsule(o, d, a0, b0, sg, reach, along, nearest) * glowRadius * hum / sg;
    float hl = bladeCapsule(o, d, a0, b0, sh, reach, along, nearest) * haloRadius / sh;
    hl *= 1.0 - smoothstep(0.6 * margin, margin, nearest); // nothing reaches the box's faces
    // Saturating: down the axis the core is a white disc, not a sun.
    float core = 1.0 - exp(-1.6 * c);
    float glow = 1.0 - exp(-1.1 * g);
    float halo = hl / (1.0 + 0.35 * hl);
    // The glow in a deeper shade of the blade's colour (a plasma's light is saturated; only its centre clips white), not
    // so deep that the tone map turns a blue blade violet.
    vec3 deep = pow(colour, vec3(1.3));
    vec3 light = deep * (glow * 1.5 + halo * 0.4) * pc.lightPositions[2].w
        + mix(deep, vec3(1.0), 0.4 + 0.6 * core) * core * 2.8 * pc.lightPositions[2].z;
    light *= flicker;
    // The trail, a film camera's motion blur: the surface the blade swept over the span (VulkanScene::drawSaberBlades
    // keeps it to a short arc), as three strips between the kept lines (now, 1/3, 2/3, 3/3 back). The eye ray meets it
    // at an age (0 the blade, 1 the oldest line) and a place along the blade; the veil there fades in just behind the
    // blade, out toward the oldest line, the hilt (which barely moves) and the tip, so no edge of the swept area shows.
    // A still blade's lines coincide: no trail.
    vec3 bases[4] = vec3[4](a0, pc.modelRows[2].xyz, pc.previousModelRows[1].xyz, pc.uv.xyz);
    vec3 tips[4] = vec3[4](b0, pc.previousModelRows[0].xyz, pc.previousModelRows[2].xyz, pc.params.xyz);
    float sheet = 0.0;
    float hot = 0.0;
    float swept = length(tips[3] - tips[0]);
    if (swept > 1.5 * glowRadius) {
        float strength = smoothstep(1.5 * glowRadius, 6.0 * glowRadius, swept);
        // Each strip in four (the swept surface twists a little between kept lines), each quad two triangles, a little
        // oversized; the veil is the strongest hit, not their sum, so where two triangles meet (both or neither taking
        // the pixel at a grazing view) no seam shows. A sheet folded over itself shows its brighter layer.
        for (int k = 0; k < 3; ++k) {
            for (int m = 0; m < 4; ++m) {
                float s0 = float(m) * 0.25;
                float s1 = s0 + 0.25;
                vec3 base0 = mix(bases[k], bases[k + 1], s0);
                vec3 base1 = mix(bases[k], bases[k + 1], s1);
                vec3 tip0 = mix(tips[k], tips[k + 1], s0);
                vec3 tip1 = mix(tips[k], tips[k + 1], s1);
                float age0 = (float(k) + s0) / 3.0;
                float age1 = (float(k) + s1) / 3.0;
                for (int tri = 0; tri < 2; ++tri) {
                    // (base0, tip0, tip1) and (base0, tip1, base1), with their (age, along) at the corners.
                    vec3 p1 = tri == 0 ? tip0 : tip1;
                    vec3 p2 = tri == 0 ? tip1 : base1;
                    vec2 q1 = tri == 0 ? vec2(age0, 1.0) : vec2(age1, 1.0);
                    vec2 q2 = tri == 0 ? vec2(age1, 1.0) : vec2(age1, 0.0);
                    vec3 e1 = p1 - base0;
                    vec3 e2 = p2 - base0;
                    vec3 pv = cross(d, e2);
                    float det = dot(e1, pv);
                    if (abs(det) < 1e-12) {
                        continue;
                    }
                    float inv = 1.0 / det;
                    vec3 tv = o - base0;
                    float bu = dot(tv, pv) * inv;
                    vec3 qv = cross(tv, e1);
                    float bv = dot(d, qv) * inv;
                    float th = dot(e2, qv) * inv;
                    const float slack = 2e-3;
                    if (bu < -slack || bv < -slack || bu + bv > 1.0 + slack || th <= 0.0) {
                        continue;
                    }
                    vec2 q = vec2(age0, 0.0) + (q1 - vec2(age0, 0.0)) * bu + (q2 - vec2(age0, 0.0)) * bv;
                    float age = clamp(q.x, 0.0, 1.0);
                    float at = clamp(q.y, 0.0, 1.0);
                    float keep = clamp((reach - th) / 0.03, 0.0, 1.0) * strength; // the scene in front hides it
                    float fade = smoothstep(0.0, 0.15, age) * (1.0 - age) * (1.0 - age);
                    float w = fade * smoothstep(0.15, 0.6, at) * (1.0 - smoothstep(0.88, 1.0, at)) * keep;
                    sheet = max(sheet, w);
                    hot = max(hot, w * (1.0 - age) * (1.0 - age) * (1.0 - age));
                }
            }
        }
    }
    // At most 1 (the veil never outshines the blade's own glow).
    vec3 trail = (deep * sheet * 0.3 + vec3(0.06) * hot) * trailKnob * flicker;
    vec3 rgb = (light + trail) * fogKeep() * pc.lightPositions[2].y;
    // Thin and fast: FSR takes the blade and its trail from this frame, not its history; only where it visibly
    // shines (a reactive rim over the dark box, or over the whole swept area, shows the raw frame behind it: the
    // haze's noise).
    reactive = clamp(max(core, glow) * 1.2 + halo * 0.3 + sheet * 0.35, 0.0, 1.0) * 0.9;
    return vec4(rgb, 1.0);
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
        colour = saberVolume(reactive);
    } else if (abs(kind - ENERGY_HOLOGRAM) < 0.5) {
        colour = hologram(reactive);
    } else {
        colour = forceField(reactive);
    }
#endif
    writeTargets(colour, reactive);
}
