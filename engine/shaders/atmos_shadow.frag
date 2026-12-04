#version 460
// Remaster sun shadow map: alpha cutouts (foliage cards, grates) cast the shape of their texture.
layout(set = 0, binding = 0) uniform sampler2D baseTexture;

layout(push_constant) uniform SunShadowPush {
    mat4 sunViewProj;
    vec4 modelRows[3];
    vec4 alpha;
} sp;

layout(location = 0) in vec2 vUv;

void main()
{
    if (sp.alpha.x >= 0.0 && texture(baseTexture, vUv).a <= sp.alpha.x) {
        discard;
    }
}
