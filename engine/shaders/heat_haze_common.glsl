// Remaster heat haze (lane vfx, render/VulkanHeatHaze.h): the frame block. Mirrors VulkanHeatHaze.cpp HazeFrame
// (std140).

const int kHazeMaxSources = 16;

layout(set = 0, binding = 2, std140) uniform HazeFrame {
    mat4 invViewProj;  // this frame's jittered clip -> world (the depth was drawn with it)
    vec4 eye;          // xyz, w = scene seconds
    vec4 shape;        // x strength (pixels at 1080p), y layer height (m), z speed, w distance for full strength (m)
    vec4 params;       // x base height (world z), y near distance (m), z unused, w source count
    vec4 extent;       // render width, height, 1 / width, 1 / height
    vec4 source[kHazeMaxSources];      // xyz base of the hot column, w radius (m)
    vec4 sourceShape[kHazeMaxSources]; // x height (m), y strength
    vec4 mirage;       // lane worlds: x strength, y tan of the band's depth below the horizon, z start (m), w far (m)
} haze;

vec3 hazeWorldAt(vec2 uv, float depth)
{
    vec4 world = haze.invViewProj * vec4(uv * 2.0 - 1.0, depth, 1.0);
    return world.xyz / world.w;
}
