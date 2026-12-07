#version 450

// Remaster S16-04: the last post step on the HDR scene target, in linear light.
//   bloom:   threshold-free: linear = mix(linear, bloom, intensity); with a threshold the chain holds only the light
//            above it, and the composite moves that share: linear += intensity x (bloom - this pixel's share). Both
//            conserve energy (no light added); the threshold keeps lit walls from veiling the dark corners;
//   tonemap: the highlight compression of the Khronos PBR Neutral operator (identity below 0.76, highlights
//            compressed into 0..1 with a little desaturation), for SDR output only. PBR Neutral's black
//            offset (-0.04, made for PBR base colours) is left out: Classic colours stay as they are. An HDR
//            (HDR10 / scRGB) output stage keeps the linear values and maps them to the display itself, so it
//            leaves this off.
// Reads a copy of the scene (binding 0), writes the scene target with no blending; alpha is untouched.
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D sceneTexture;
layout(set = 0, binding = 1) uniform sampler2D bloomTexture;

layout(push_constant) uniform Push {
    float intensity;  // 0 = no bloom
    float sceneGamma; // 0: linear scene; g: the scene is stored as linear^(1/g)
    float tonemap;    // 1 = PBR Neutral
    float threshold;  // the bloom threshold (linear luma, post_bloom_down.frag); 0 = threshold-free
} pc;

vec3 pbrNeutral(vec3 colour)
{
    const float startCompression = 0.8 - 0.04;
    const float desaturation = 0.15;
    float peak = max(colour.r, max(colour.g, colour.b));
    if (peak < startCompression) {
        return colour;
    }
    const float d = 1.0 - startCompression;
    float newPeak = 1.0 - d * d / (peak + d - startCompression);
    colour *= newPeak / peak;
    float g = 1.0 - 1.0 / (desaturation * (peak - newPeak) + 1.0);
    return mix(colour, vec3(newPeak), g);
}

void main()
{
    vec3 stored = max(textureLod(sceneTexture, vUv, 0.0).rgb, vec3(0.0));
    vec3 linear = pc.sceneGamma > 0.0 ? pow(stored, vec3(pc.sceneGamma)) : stored;
    if (pc.intensity > 0.0) {
        vec3 bloom = textureLod(bloomTexture, vUv, 0.0).rgb;
        if (pc.threshold > 0.0) {
            float l = dot(linear, vec3(0.2126, 0.7152, 0.0722));
            float knee = pc.threshold * 0.5;
            float soft = clamp(l - pc.threshold + knee, 0.0, 2.0 * knee);
            soft = soft * soft / (4.0 * knee);
            float share = max(soft, l - pc.threshold) / max(l, 1e-4);
            linear = max(linear + pc.intensity * (bloom - linear * share), vec3(0.0));
        } else {
            linear = mix(linear, bloom, pc.intensity);
        }
    }
    if (pc.tonemap > 0.5) {
        linear = pbrNeutral(linear);
    }
    vec3 encoded = pc.sceneGamma > 0.0 ? pow(max(linear, vec3(0.0)), vec3(1.0 / pc.sceneGamma)) : linear;
    outColour = vec4(encoded, 1.0);
}
