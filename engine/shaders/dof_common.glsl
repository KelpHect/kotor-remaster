// Capture tooling (app/Cinema.h `dof`, render/VulkanDof.h): what the depth of field passes share.
layout(push_constant) uniform Push {
    vec2 texel;       // the source's texel size
    float nearClip;
    float farClip;
    float focus;      // metres
    float cocScale;   // thin lens: CoC radius in full-resolution pixels = cocScale * (z - focus) / z
    float maxCoc;     // radius clamp, in the pass's own pixels
    float sceneGamma; // 0: linear scene; g: the scene is stored as linear^(1/g)
} pc;

float linearDepth(float d)
{
    return pc.nearClip * pc.farClip / (pc.farClip - d * (pc.farClip - pc.nearClip));
}

// Signed: negative in front of the focus plane (near field), positive behind it (far field).
float cocRadius(float z)
{
    return pc.cocScale * (z - pc.focus) / max(z, 1e-3);
}

vec3 decodeScene(vec3 c)
{
    return pc.sceneGamma > 0.0 ? pow(max(c, vec3(0.0)), vec3(pc.sceneGamma)) : c;
}

vec3 encodeScene(vec3 c)
{
    return pc.sceneGamma > 0.0 ? pow(max(c, vec3(0.0)), vec3(1.0 / pc.sceneGamma)) : c;
}
