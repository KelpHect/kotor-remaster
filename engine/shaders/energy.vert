#version 450
#extension GL_GOOGLE_include_directive : require

// Remaster sci-fi energy surfaces (lane holo, docs/remaster/scifi.md): the vertex stage of the saber blade's volume,
// the hologram and the force field. scene.vert's remaster path (same inputs, push block and frame block) plus the
// hologram's vertex jitter: a small sideways shake, stronger inside the interference band and in the short glitch
// bursts (energy_common.glsl). The blade's box comes in world space (its rows carry the blade's lines).
// The screen overlay draws with scene_rm.vert itself (same depth as the batch under it).

#include "energy_common.glsl"

layout(location = 0) in vec3 aPosition;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec2 aTexCoord;
layout(location = 3) in vec2 aTexCoord1;
layout(location = 4) in vec4 aTint;
layout(location = 5) in vec3 aPrevious;

layout(location = 0) out vec3 vWorld;
layout(location = 1) out vec3 vNormal;
layout(location = 2) out vec2 vTexCoord;
layout(location = 3) out vec2 vTexCoord1;
layout(location = 4) out vec4 vTint;
layout(location = 5) out vec3 vLit;
layout(location = 6) out vec4 vClip;
layout(location = 7) out vec4 vPreviousClip;

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
    vec4 previousModelRows[3];
    vec4 motion;
    vec4 ambient;
    vec4 lightPositions[3]; // energy draws: ENERGY_* below (energy_common.glsl)
    uint lightColours[4];
    vec4 fogColor;
    vec4 eye;
    vec4 uv;
    vec4 params;
} pc;
layout(set = 4, binding = 0) uniform Frame {
    mat4 viewProjection;
    mat4 unjitteredViewProjection;
    mat4 previousViewProjection;
    vec4 frameParams;
} frame;

void main()
{
    float kind = pc.lightPositions[0].w;
    bool volume = abs(kind - ENERGY_SABER) < 0.5;
    vec4 local = vec4(aPosition, 1.0);
    vec3 world = volume ? aPosition
                        : vec3(dot(pc.modelRows[0], local), dot(pc.modelRows[1], local), dot(pc.modelRows[2], local));
    vNormal = volume ? aNormal
                     : vec3(dot(pc.modelRows[0].xyz, aNormal), dot(pc.modelRows[1].xyz, aNormal), dot(pc.modelRows[2].xyz, aNormal));
    vTexCoord = aTexCoord;
    vTexCoord1 = aTexCoord1;
    vTint = aTint;
    vLit = vec3(1.0);
    vec3 previousWorld;
    if (volume) {
        previousWorld = world; // the box has no motion of its own (the blade's is its trail)
    } else if (pc.motion.x > 0.5) {
        previousWorld = world - aPrevious * pc.motion.z;
    } else {
        vec4 previousLocal = vec4(aPrevious, 1.0);
        previousWorld = vec3(dot(pc.previousModelRows[0], previousLocal), dot(pc.previousModelRows[1], previousLocal),
                             dot(pc.previousModelRows[2], previousLocal));
    }
    float clock = pc.lightPositions[1].x;
    float seed = pc.lightPositions[1].z;
    if (abs(kind - ENERGY_HOLOGRAM) < 0.5) {
        // Sideways to the view, so the shake reads as a tear in the projection, not a wobble in depth.
        vec3 toEye = pc.eye.xyz - world;
        vec3 side = cross(vec3(0.0, 0.0, 1.0), toEye);
        float sideLength = length(side);
        side = sideLength > 1e-4 ? side / sideLength : vec3(1.0, 0.0, 0.0);
        float jitter = pc.lightPositions[2].z;
        float band = hologramBand(world.z, clock, seed);
        float glitch = hologramGlitch(clock, seed);
        float shake = (energyHash(floor(world.z * 40.0) + floor(clock * 30.0) * 7.31 + seed) - 0.5) * 2.0;
        world += side * shake * jitter * (0.002 + 0.012 * band + 0.025 * glitch);
    }
    vWorld = world;
    vec4 position = vec4(world, 1.0);
    vClip = frame.unjitteredViewProjection * position;
    vPreviousClip = frame.previousViewProjection * vec4(previousWorld, 1.0);
    gl_Position = frame.viewProjection * position;
}
