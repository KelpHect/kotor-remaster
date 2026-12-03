#version 460
layout(push_constant) uniform ShadowMapPush {
    mat4 faceViewProj;
    vec4 modelRows[3];
    vec4 light;
} sm;
layout(location = 0) in vec3 vWorld;
layout(location = 0) out float outDistance;
void main()
{
    outDistance = length(vWorld - sm.light.xyz) / sm.light.w;
}
