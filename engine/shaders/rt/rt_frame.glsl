// The remaster frame block (VulkanRemaster.h RmFrame). std140.
const uint kFeatureShadows = 1u;
const uint kFeatureReflections = 2u;
const uint kFeatureAo = 4u;
const uint kFeatureGi = 8u;
const uint kFeatureShadowMap = 16u;
const uint kFeatureEmissive = 32u;
const uint kFeatureSoftShadows = 64u;
const int kMaxRtLights = 32;

layout(set = RT_SET, binding = 1, std140) uniform RtFrame {
    mat4 viewProj;
    mat4 invViewProj;
    mat4 prevViewProj;
    vec4 eye;          // xyz, w = the angle one pixel spans (radians)
    vec4 ambient;      // rgb the area ambient, w = light count
    vec4 fogColour;    // rgb, w = fog on
    vec4 fogRange;     // near, far, longest traced ray, unused
    vec4 tuning;       // shadow strength, AO radius, GI strength, AO rays
    uvec4 frame;       // feature bits, frame index, width, height
    vec4 shadowLight;  // shadow map: xyz the light, w = far (0: no shadow light)
    vec4 shadowParams; // x the shadow slot's intensity
    vec4 sky;          // rgb: what a GI ray that leaves the area sees
    vec4 lightPos[kMaxRtLights];    // xyz, w = quadratic attenuation
    vec4 lightColour[kMaxRtLights]; // rgb, w = 1 when the light casts shadows (MDL shadow flag)
    uvec4 counts;      // x lights[] count, y emissive[] count, z shadow rays per light, w textures[] written
    vec4 tuning2;      // x emissive strength, y default light source radius, z 1 = no history this frame, w unused
} rtFrame;

// rtFrame.lightPos / lightColour entries in use: the count in ambient.w, never past the arrays.
int rtFrameLightCount() { return clamp(int(rtFrame.ambient.w), 0, kMaxRtLights); }
