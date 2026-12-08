// Remaster atmosphere (lane atmos, render/VulkanAtmosphere.h, docs/remaster/atmosphere.md): the frame block the
// volumetric passes and the composite share. Mirrors VulkanAtmosphere.cpp AtmosFrame (std140).

const int kAtmosMaxLights = 16;
const int kAtmosMaxVolumes = 16;
const int kAtmosMaxSources = 16;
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
    vec4 range;            // x clear distance (metres, 0 = none), y sky veil (share of the haze before the sky), z the
                           // lights' haze strength, w the cap of their glow (linear luminance, 0 = none)
    vec4 skySun;           // procedural sky (kotor/SkyState.h): xyz toward the sun, w turbidity
    vec4 skyMoon;          // xyz toward the moon, w phase (0 new, 0.5 full)
    vec4 skyMoonLight;     // rgb the moon's light above the atmosphere, w the disc's brightness
    vec4 skySunDisc;       // rgb the sun disc (after the atmosphere), w 1 = the procedural sky is on
    vec4 skyParams;        // x radiance scale, y stars, z night (0..1), w seconds (clouds, twinkle)
    vec4 skyClouds;        // x coverage, y speed, z direction (radians, compass), w twilight (0..1)
    vec4 skyDaylight;      // x lane worlds' moon_day_face (0..1), yz unused (1), w the sky's adaptation gain
    // Lane worlds (docs/remaster/atmosphere.md "Worlds").
    vec4 worldTime;        // x game seconds (the scene clock), y 1 = history (no cut), z 1 = far terrain, w 1 = clouds
    vec4 sun2Direction;    // xyz toward the second sun, w its share of the key light (haze, far terrain, clouds)
    vec4 sunDisc[4];       // xyz toward the disc, w its angular radius (radians)
    vec4 sunDiscColour[4]; // rgb radiance on the scene target (before exposure), w limb darkening u
    vec4 keyLight;         // rgb the key sun's irradiance for clouds and far terrain (scene scale), w disc count
    vec4 skyAmbient;       // rgb the sky's light from above (clouds, far terrain), w 1 = procedural sky
    vec4 dust0;            // ground dust: x extinction per metre, y e-folding height, z wisp scale (m), w contrast
    vec4 dust1;            // xy wind offset (m, the clock x the wind), z reach (m), w 1 = on
    vec4 dustColour;       // rgb scattering albedo, w unused
    vec4 shaft;            // x limit (x the scene's mean luminance, 0 = off), y phase cap (0 = none), z forward distance
    vec4 horizon0;         // x match, y saturation, z sin(keep below), w softness (radians)
    vec4 horizon1;         // xyz the backdrop's centre (z = the ground), w 1 = horizon block
    vec4 horizon2;         // x measure from (m), y visibility (m), z ground z, w 1 = keep the painted backdrop
    vec4 far0;             // far terrain: x height, y amplitude, z wavelength, w crest direction (radians)
    vec4 far1;             // x ripples, y start (m), z fade start (m), w fade end (m)
    vec4 far2;             // x sink (m), y 1 = far terrain, z cloud history blend (0 = none), w cloud wind (radians)
    vec4 cloud0;           // x coverage, y bottom (m), z thickness (m), w density
    vec4 cloud1;           // x type (0 cumulus, 1 stratus, 2 cirrus, 3 haze), y scale, zw wind offset (m)
    vec4 cloud2;           // rgb albedo, w ground shadows
    vec4 cloud3;           // x cloud shadow map half size (m), yz its centre, w seed
    vec4 skyZenith;        // rgb the procedural sky's tint straight up (1 at the horizon)
    vec4 moonDisc[4];      // lane worlds moons: xyz toward the moon, w angular radius (radians)
    vec4 moonColour[4];    // rgb albedo x the night radiance (scene scale), w the day share of the sky behind
    vec4 moonParams[4];    // [0]: x count, y night (0..1); [i]: unused; moonDisc's moon i: moonParams[i].z texture, w earthshine
    vec4 lightPosition[kAtmosMaxLights]; // xyz, w radius
    vec4 lightColour[kAtmosMaxLights];   // linear rgb x intensity, w flags (1 volumetric, 2 relight)
    vec4 lightSpot[kAtmosMaxLights];     // xyz direction, w 1 = spot
    vec4 lightCone[kAtmosMaxLights];     // x cos inner, y cos outer
    vec4 vfx;                            // lane vfx: x particle volumes
    vec4 volume[kAtmosMaxVolumes];       // xyz centre, w radius (m): smoke and steam emitters (kotor/ParticleVfx.h)
    vec4 volumeInfo[kAtmosMaxVolumes];   // rgb albedo, w extinction per metre at the centre
    vec4 hybrid0;                        // lane worlds hybrid sky: xyz toward the painted sun, w cos of its mask radius
    vec4 hybrid1;                        // x highlight lift, y sin of the horizon blend, z unused, w 1 = hybrid
    // Lane headlights: the lamps' visible sources (SceneLight::Light::Source; atmos_composite.frag lampSources).
    mat4 sourceViewProj;                         // this frame's jittered world -> clip
    vec4 sourcePosition[kAtmosMaxSources];       // xyz the lens centre, w half width (m)
    vec4 sourceAxis[kAtmosMaxSources];           // xyz the facing direction (0 = a disc facing the eye), w half height (m)
    vec4 sourceColour[kAtmosMaxSources];         // rgb lens radiance (linear, x level, before exposure), w glare strength
    vec4 sourceShape[kAtmosMaxSources];          // x cos facing outer (glare gone), y cos inner (full), z side level,
                                                 // w glare size (radians)
    vec4 sourceStreak[kAtmosMaxSources];         // x strength, y length (share of the screen width), zw unused
    vec4 sourceInfo;                             // x count
    vec4 dust2;                          // ground dust gusts: x strength (0 = none), y the fronts' travel (m), zw the wind's direction
    // Lane clouds (docs/remaster/atmosphere.md "Clouds").
    vec4 cloud4;                         // x cirrus coverage (0 = none), y cirrus height (m), z unused, w the sun's
                                         // scale on the sky (radiance scale x adaptation; 0 = keyLight as it is)
    vec4 cloud5;                         // x erosion strength, y sky light strength, zw unused
    vec4 cloudMoon[4];                   // rgb the light of sky.moons[i] on the clouds (0 by day, below the horizon)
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
