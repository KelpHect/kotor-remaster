#pragma once

#include <string>

namespace ke {

// Remaster stage 1 options of the rm-post lane (docs/SPRINT16.md S16-01, S16-03, S16-04). Vulkan only;
// every default is Classic, and Classic output stays bit-identical to a build without these options.
struct RemasterPostOptions {
    int msaa = 1;               // --msaa N: world pass samples (1 = off); falls back to the largest the device has
    int anisotropy = 1;         // --anisotropy N: scene texture filtering (1 = off), clamped to the device limit
    bool ao = false;            // --ao: raster ambient occlusion (GTAO) over the world pass
    float aoRadius = 1.0f;      // --ao-radius metres
    float aoStrength = 1.0f;    // --ao-strength 0..2
    // --bloom: physically based bloom on the linear HDR scene colour, before tone mapping (display
    // mapping belongs to rm-frame's output stage). Energy-conserving: the result is a lerp between the
    // scene and its blurred mip chain, so no light is added; no threshold unless a soft knee is asked for.
    bool bloom = false;
    float bloomIntensity = 0.04f; // --bloom-intensity: lerp weight of the blurred chain
    float bloomKnee = 0.0f;       // --bloom-knee: optional soft knee (0 = threshold-free)
    std::string hiresTextures;  // --hires-textures DIR: high-resolution replacements (outside the install)
    // --remaster-fallback a,b,...: behave as a device without these features (msaa, anisotropy, ao,
    // bloom), to test the deterministic fallback.
    std::string fallback;

    bool falls(const std::string& feature) const
    {
        std::size_t start = 0;
        while (start <= fallback.size()) {
            std::size_t end = fallback.find(',', start);
            if (end == std::string::npos) {
                end = fallback.size();
            }
            if (fallback.compare(start, end - start, feature) == 0) {
                return true;
            }
            start = end + 1;
        }
        return false;
    }
    bool any() const { return msaa > 1 || anisotropy > 1 || ao || bloom || !hiresTextures.empty(); }
};

} // namespace ke
