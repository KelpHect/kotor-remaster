#version 460

// Remaster G-buffer prepass (VulkanRemaster): the solid surfaces' normal and albedo for the
// screen-space ray passes (AO, GI). Drawn with shaders/scene.vert and the Classic push block.

layout(location = 0) in vec3 vWorld;
layout(location = 1) in vec3 vNormal;
layout(location = 2) in vec2 vTexCoord;
layout(location = 3) in vec2 vTexCoord1;
layout(location = 4) in vec4 vTint;
layout(location = 5) in vec3 vLit;

layout(location = 0) out vec4 outNormal; // xyz world normal facing the eye, w = 1 lightmapped, 0.5 lit, 0.25 unlit
layout(location = 1) out vec4 outAlbedo; // rgb texel x material, a = 1 where a surface is

layout(push_constant) uniform PushConstants {
    vec4 modelRows[3];
    mat4 viewProjection;
    vec4 ambient;
    vec4 lightPositions[3];
    uint lightColours[4];
    vec4 fogColor;
    vec4 eye;
    vec4 uv;
    vec4 params;
} pc;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;

void main()
{
    vec4 texel = texture(sceneTexture, vTexCoord * pc.uv.xy + pc.uv.zw);
    if (pc.params.x >= 0.0 && texel.a <= pc.params.x) {
        discard;
        return; // OpKill (SPIR-V 1.5, scripts/shaders.py KILL); ends a demoted fragment should it run at 1.6
    }
    vec3 normal = normalize(vNormal);
    if (!gl_FrontFacing) {
        normal = -normal;
    }
    vec3 toEye = pc.eye.xyz - vWorld;
    if (dot(normal, toEye) < 0.0) {
        vec3 geometric = normalize(cross(dFdx(vWorld), dFdy(vWorld)));
        normal = dot(geometric, toEye) < 0.0 ? -geometric : geometric;
    }
    // A self-illuminated surface (a lamp, a light panel: vertex self-illumination at or above half, the
    // emissive list's default threshold) glows by itself, so it counts as unlit: no AO, GI or emissive light.
    bool glowing = max(vTint.r, max(vTint.g, vTint.b)) >= 0.5;
    float kind = pc.params.w > 0.5 || glowing ? 0.25 : (pc.params.y > 0.5 ? 1.0 : 0.5);
    outNormal = vec4(normal, kind);
    outAlbedo = vec4(texel.rgb, 1.0);
}
