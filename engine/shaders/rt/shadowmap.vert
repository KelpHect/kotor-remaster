#version 460
// Remaster shadow map (raster fallback, S17-01): one cube face of the shadow slot's light, casters
// are the area's creatures, doors and placeables.
layout(location = 0) in vec3 aPosition;
layout(push_constant) uniform ShadowMapPush {
    mat4 faceViewProj;
    vec4 modelRows[3];
    vec4 light; // xyz, w = far
} sm;
layout(location = 0) out vec3 vWorld;
void main()
{
    vec4 local = vec4(aPosition, 1.0);
    vec3 world = vec3(dot(sm.modelRows[0], local), dot(sm.modelRows[1], local), dot(sm.modelRows[2], local));
    vWorld = world;
    gl_Position = sm.faceViewProj * vec4(world, 1.0);
}
