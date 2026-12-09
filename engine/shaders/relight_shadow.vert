#version 460
// Remaster relight mode (lane relight): one cascade of the key light's shadow map (render/VulkanRelight.cpp), depth
// only, the area's rooms and objects with their alpha cutouts.
layout(location = 0) in vec3 aPosition;
layout(location = 1) in vec2 aUv;

layout(push_constant) uniform RelightShadowPush {
    mat4 viewProj;
    vec4 modelRows[3];
    vec4 alpha; // x: discard at or below this texture alpha (< 0: no test)
} sp;

layout(location = 0) out vec2 vUv;

void main()
{
    vec4 local = vec4(aPosition, 1.0);
    vec3 world = vec3(dot(sp.modelRows[0], local), dot(sp.modelRows[1], local), dot(sp.modelRows[2], local));
    vUv = aUv;
    gl_Position = sp.viewProj * vec4(world, 1.0);
}
