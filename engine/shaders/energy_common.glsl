// Shared by energy.vert and energy.frag (lane holo, docs/remaster/scifi.md).
//
// An energy draw reuses the scene push block; the light slots it never needs carry its parameters
// (VulkanScene::drawEnergyBatch, render/VulkanSciFi.cpp):
//   lightPositions[0]  rgb: the colour (saber: the blade's, brightest channel 1; hologram / force field: its
//                      tint), w: the kind (ENERGY_*)
//   lightPositions[1]  x: the scene clock (s), y: the flicker (saber: render/SaberLights' saberFlicker, so the
//                      blade and its light breathe together), z: a per-mesh seed, w: the saber sweep's brightness
//   lightPositions[2]  x: saber: how far the blade sweeps this frame (m, VulkanSciFi saberSweepMetres), y: intensity, z / w: the kind's two knobs
//                      (saber: core, glow; hologram: jitter, scanlines; force field: edge, -; screen: grid, flicker)

const float ENERGY_SABER = 1.0;
const float ENERGY_HOLOGRAM = 2.0;
const float ENERGY_FORCE_FIELD = 3.0;
const float ENERGY_SCREEN = 4.0;
// The saber ribbon (VulkanSciFi drawSaberRibbons): the blade's path over the last 0.12 s, and the blade itself while it
// swings. Its vertices carry uv = (across 0 inner .. 1 tip, age 0 .. 1) on the ribbon, (side -1 .. 1, -1) on the blade,
// uv1.x = along the blade (0 hilt, 1 tip), alpha = the vertex's weight.
const float ENERGY_SABER_RIBBON = 5.0;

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
