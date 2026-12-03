#pragma once

#include <string>

namespace ke {

// Remaster ray tracing options (docs/remaster/raytracing.md). Every feature is off by default and
// Vulkan-only; with all of them off the renderer takes the Classic path and its output does not change.
// A feature asked for on a device without ray queries falls back: shadows to shadow maps, the others
// to the Classic look.
// rm-frame owns the remaster settings struct; this block joins it when lane/rm-frame is merged.
struct RayTracingSettings {
    bool shadows = false;     // --rt-shadows: ray-traced shadows from the object and area lights
    bool ao = false;          // --rt-ao: ray-traced ambient occlusion
    bool reflections = false; // --rt-reflections: traced mirror reflections on environment-mapped surfaces
    bool gi = false;          // --rt-gi: one-bounce diffuse GI through the radiance cache
    bool shadowMaps = false;  // --shadow-maps: the raster shadow path (also the fallback of --rt-shadows)
    bool forceUnsupported = false; // --rt-unsupported: act as if the device had no ray queries (fallback tests)
    bool stats = false;       // --rt-stats: GPU timestamps of each pass, logged every 60 frames
    std::string denoiser = "auto"; // --rt-denoiser auto|svgf|none|amd (amd falls back until FSR Ray Regeneration has Vulkan)
    int aoRays = 2;           // --rt-ao-rays: rays per pixel per frame
    float aoRadius = 1.2f;    // world units
    float giStrength = 0.6f;
    float shadowStrength = 0.85f; // how much of a blocked light's share leaves a lightmapped surface

    bool rayTracingAsked() const { return shadows || ao || reflections || gi; }
    bool anyAsked() const { return rayTracingAsked() || shadowMaps; }
};

} // namespace ke
