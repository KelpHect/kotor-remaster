#version 450

// Remaster S16-04: physically based bloom, downsample step (Jimenez 2014, 13 taps). The chain is linear
// HDR light (the first step decodes a gamma-encoded scene target). The first step weights its four 2x2 groups by 1 / (1 + luma)
// (Karis average) so single bright pixels do not flicker, then keeps only the light above the threshold (`knee`, linear
// luma, with a soft quadratic knee half as wide; 0 = threshold-free): lit walls do not veil the dark corners.
layout(location = 0) in vec2 vUv;
layout(location = 0) out vec4 outColour;

layout(set = 0, binding = 0) uniform sampler2D source;

layout(push_constant) uniform Push {
    vec2 sourceTexel;
    float firstStep; // 1 on the scene colour
    float knee;      // the threshold (linear luma); 0 = threshold-free
    float sceneGamma; // first step: 0 = linear scene, g = stored as linear^(1/g)
    float pad0;
    float pad1;
    float pad2;
} pc;

float luma(vec3 c)
{
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

// The share of a colour above the threshold: a quadratic soft knee from threshold / 2 to threshold x 1.5, linear above.
// The composite takes the same share off the pixel, so the bloom moves light and adds none.
float bloomHighlightShare(vec3 c, float threshold)
{
    if (threshold <= 0.0) {
        return 1.0;
    }
    float l = luma(c);
    float knee = threshold * 0.5;
    float soft = clamp(l - threshold + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee);
    return max(soft, l - threshold) / max(l, 1e-4);
}

vec3 tap(vec2 offset)
{
    // An overflowed half-float scene texel (Inf, or NaN from Inf * 0) would spread through the whole blur chain
    // and back into the scene: such texels count as black, others are kept finite.
    vec3 c = textureLod(source, vUv + offset * pc.sourceTexel, 0.0).rgb;
    c = mix(c, vec3(0.0), isnan(c));
    c = clamp(c, vec3(0.0), vec3(65000.0));
    return pc.firstStep > 0.5 && pc.sceneGamma > 0.0 ? pow(c, vec3(pc.sceneGamma)) : c;
}

void main()
{
    vec3 a = tap(vec2(-2.0, -2.0)), b = tap(vec2(0.0, -2.0)), c = tap(vec2(2.0, -2.0));
    vec3 d = tap(vec2(-2.0, 0.0)), e = tap(vec2(0.0, 0.0)), f = tap(vec2(2.0, 0.0));
    vec3 g = tap(vec2(-2.0, 2.0)), h = tap(vec2(0.0, 2.0)), i = tap(vec2(2.0, 2.0));
    vec3 j = tap(vec2(-1.0, -1.0)), k = tap(vec2(1.0, -1.0));
    vec3 l = tap(vec2(-1.0, 1.0)), m = tap(vec2(1.0, 1.0));
    vec3 groups[5] = vec3[5]((j + k + l + m) * 0.25, (a + b + d + e) * 0.25, (b + c + e + f) * 0.25,
                             (d + e + g + h) * 0.25, (e + f + h + i) * 0.25);
    float coefficients[5] = float[5](0.5, 0.125, 0.125, 0.125, 0.125);
    vec3 colour = vec3(0.0);
    float total = 0.0;
    for (int n = 0; n < 5; ++n) {
        // Karis average on the first step: a normalised weighted mean, so flat areas keep their energy.
        float w = coefficients[n] * (pc.firstStep > 0.5 ? 1.0 / (1.0 + luma(groups[n])) : 1.0);
        colour += groups[n] * w;
        total += w;
    }
    colour /= total;
    if (pc.firstStep > 0.5) {
        colour *= bloomHighlightShare(colour, pc.knee);
    }
    outColour = vec4(colour, 1.0);
}
