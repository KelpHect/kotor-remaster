// Remaster atmosphere (lane atmos, render/VulkanAtmosphere.h, docs/remaster/atmosphere.md): the frame block the
// volumetric passes and the composite share. Mirrors VulkanAtmosphere.cpp AtmosFrame (std140).

const int kAtmosMaxLights = 16;
const int kAtmosMaxVolumes = 16;
const int kAtmosMaxSteps = 64;
const float kAtmosSkyDistance = 10000.0;

layout(set = 0, binding = 7, std140) uniform AtmosFrame {
    mat4 invViewProj;      // this frame's jittered clip -> world (the depth was drawn with it)
    mat4 previousViewProj; // the last frame's unjittered world -> clip
    mat4 sunViewProj;      // world -> the sun shadow map (orthographic, Vulkan depth 0..1)
    vec4 eye;              // xyz, w = max distance (metres)
    vec4 previousEye;      // xyz, w = history blend (0: no history this frame)
    vec4 sunDirection;     // xyz toward the sun, w = 1 when the shadow map holds this frame's casters
    vec4 sunRadiance;      // linear rgb the haze scatters from the sun, w = anisotropy g
    vec4 ambientRadiance;  // linear rgb (isotropic), w = extinction at the base height (per metre)
    vec4 medium;           // rgb scattering albedo, w = height falloff (per metre)
    vec4 params;           // x base height, y steps, z frame index, w light count
    vec4 extent;           // full width, height, half width, height
    vec4 shadow;           // x shadow texel (uv), y depth bias (shadow depth units), z volumetrics on, w debug view
    vec4 grade0;           // rgb lift, w exposure (linear multiplier)
    vec4 grade1;           // rgb 1 / gamma, w saturation
    vec4 grade2;           // rgb gain, w contrast
    vec4 grade3;           // rgb white balance, w 1 = grade on
    vec4 range;            // x clear distance (metres, 0 = none), y sky veil (share of the haze before the sky)
    vec4 skySun;           // procedural sky (kotor/SkyState.h): xyz toward the sun, w turbidity
    vec4 skyMoon;          // xyz toward the moon, w phase (0 new, 0.5 full)
    vec4 skyMoonLight;     // rgb the moon's light above the atmosphere, w the disc's brightness
    vec4 skySunDisc;       // rgb the sun disc (after the atmosphere), w 1 = the procedural sky is on
    vec4 skyParams;        // x radiance scale, y stars, z night (0..1), w seconds (clouds, twinkle)
    vec4 skyClouds;        // x coverage, y speed, z direction (radians, compass), w twilight (0..1)
    vec4 skyDaylight;      // rgb unused (1), w the sky's adaptation gain
    vec4 lightPosition[kAtmosMaxLights]; // xyz, w radius
    vec4 lightColour[kAtmosMaxLights];   // linear rgb x intensity, w flags (1 volumetric, 2 relight)
    vec4 lightSpot[kAtmosMaxLights];     // xyz direction, w 1 = spot
    vec4 lightCone[kAtmosMaxLights];     // x cos inner, y cos outer
    vec4 vfx;                            // lane vfx: x particle volumes
    vec4 volume[kAtmosMaxVolumes];       // xyz centre, w radius (m): smoke and steam emitters (kotor/ParticleVfx.h)
    vec4 volumeInfo[kAtmosMaxVolumes];   // rgb albedo, w extinction per metre at the centre
} atmos;

// The scene target stores light gamma-encoded like Classic (docs/remaster/frame.md "HDR scene colour").
const float kSceneGamma = 2.2;

vec3 atmosWorldAt(vec2 uv, float depth)
{
    vec4 clip = vec4(uv * 2.0 - 1.0, depth, 1.0);
    vec4 world = atmos.invViewProj * clip;
    return world.xyz / world.w;
}

// Henyey-Greenstein, times 4 pi (isotropic = 1).
float atmosPhase(float cosTheta, float g)
{
    float g2 = g * g;
    float denom = max(1.0 + g2 - 2.0 * g * cosTheta, 1e-4);
    return (1.0 - g2) / (denom * sqrt(denom));
}

// The light an extra point or spot light brings to a point: a windowed inverse square that reaches zero at the
// radius, and the spot's cone. `toLight` is from the point to the light.
vec3 atmosLightAt(int i, vec3 toLight)
{
    float radius = max(atmos.lightPosition[i].w, 0.05);
    float d2 = dot(toLight, toLight);
    float ratio = d2 / (radius * radius);
    float window = clamp(1.0 - ratio * ratio, 0.0, 1.0);
    float falloff = window * window / (1.0 + d2);
    if (atmos.lightSpot[i].w > 0.5) {
        float c = dot(-normalize(toLight), atmos.lightSpot[i].xyz);
        falloff *= smoothstep(atmos.lightCone[i].y, atmos.lightCone[i].x, c);
    }
    return atmos.lightColour[i].rgb * falloff;
}

// Interleaved gradient noise (Jimenez 2014), moved each frame along the golden ratio.
float atmosNoise(vec2 pixel, float frame)
{
    float n = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
    return fract(n + frame * 0.61803398875);
}
