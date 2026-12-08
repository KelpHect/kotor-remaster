// Shared by energy.vert and energy.frag (lane holo, docs/remaster/scifi.md).
//
// An energy draw reuses the scene push block; the light slots it never needs carry its parameters
// (VulkanScene::drawEnergyBatch, render/VulkanSciFi.cpp):
//   lightPositions[0]  rgb: the colour (saber: the blade's, brightest channel 1; hologram / force field: its
//                      tint), w: the kind (ENERGY_*)
//   lightPositions[1]  x: the scene clock (s), y: the flicker (saber: render/SaberLights' saberFlicker, so the
//                      blade and its light breathe together), z: a per-mesh seed, w: saber: the trail knob
//   lightPositions[2]  y: intensity, z / w: the kind's two knobs
//                      (saber: core, glow; hologram: jitter, scanlines; force field: edge, -; screen: grid, flicker)
//
// ENERGY_SABER (lane saber, VulkanScene::drawSaberBlades): the blade as a volume. The vertices are a box around it in
// world space (no model rows); the rows carry the blade's lines, base and tip, now and 1/3, 2/3 and 3/3 of the trail
// span back:
//   modelRows[0]          xyz the base now,           w the core's Gaussian radius (m)
//   modelRows[1]          xyz the tip now,            w the glow's radius
//   modelRows[2]          xyz the base 1/3 back,      w the halo's radius
//   previousModelRows[0]  xyz the tip 1/3 back,       w the box's margin past the lines
//   previousModelRows[1]  xyz the base 2/3 back
//   previousModelRows[2]  xyz the tip 2/3 back
//   uv                    xyz the base 3/3 back
//   params                xyz the tip 3/3 back

const float ENERGY_SABER = 1.0;
const float ENERGY_HOLOGRAM = 2.0;
const float ENERGY_FORCE_FIELD = 3.0;
const float ENERGY_SCREEN = 4.0;

float energyHash(float n)
{
    return fract(sin(n * 12.9898 + 78.233) * 43758.5453);
}

float energyHash2(vec2 p)
{
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

// Smooth value noise in 2D (0..1).
float energyNoise(vec2 p)
{
    vec2 i = floor(p);
    vec2 f = p - i;
    vec2 u = f * f * (3.0 - 2.0 * f);
    float a = energyHash2(i);
    float b = energyHash2(i + vec2(1.0, 0.0));
    float c = energyHash2(i + vec2(0.0, 1.0));
    float d = energyHash2(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// The hologram's interference band: a soft bright band that climbs the projection every few seconds (0..1).
float hologramBand(float z, float clock, float seed)
{
    float phase = fract((z - clock * 0.55 + seed) / 2.6);
    float d = abs(phase - 0.5);
    return smoothstep(0.09, 0.0, d);
}

// Short glitch bursts: about one frame in sixteen of a 12 Hz clock (0 or up to 1).
float hologramGlitch(float clock, float seed)
{
    float step12 = floor(clock * 12.0);
    float h = energyHash(step12 + seed * 17.0);
    return h > 0.94 ? (h - 0.94) / 0.06 : 0.0;
}
