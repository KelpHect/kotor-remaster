#pragma once

// Remaster procedural sky (lane atmos, docs/remaster/atmosphere.md "Sky"). The look of the sky only: the sun and
// the moon come from the one shared source, the time of day of lane relight (kotor/Relight.h: Scene::relight's
// SkyState, kotor::sunDirection). sharedSunAndMoon() reads it; the haze, the sky and the sun shadow map all
// follow it, and the time steps (`time`, `timelapse`) move them together.

#include <string>
#include <vector>
#include "kotor/Formats.h"

#include <utility>

namespace ke::kotor {

// A scene light file's "sky" block.
struct SkyParams {
    bool enabled = false;          // draws the procedural sky over the area's sky dome (remaster only)
    float turbidity = 1.0f;        // scales the Mie (haze, dust) density of the atmosphere
    float brightness = 1.0f;       // scales the sky's radiance on the scene target
    float stars = 1.0f;            // star field brightness at full night
    float moonBrightness = 1.0f;
    float cloudCoverage = 0.0f;    // 0 clear .. 1 overcast
    float cloudSpeed = 0.01f;      // texture units per second (drift)
    float cloudDirection = 60.0f;  // compass degrees the clouds move toward
    float twilightHaze = 1.5f;     // extra haze density at dawn and dusk (x (1 + this))
    // The area rooms that are sky (the procedural sky replaces them, the haze treats them as infinitely far).
    // Set by the file ("sky": {"rooms": [...]}); without it only rooms named *_sky count. Neither size nor the
    // fog-free header flag is enough: Tatooine's and Korriban's walkable terrain rooms are fog-free and huge.
    std::vector<std::string> rooms;
    bool roomsSet = false;
};

// The sky for one sun and moon position.
struct AtmosSky {
    bool active = false;
    Vec3 sunDirection{0.0f, 0.0f, 1.0f};
    float sunElevation = 90.0f;       // degrees
    Vec3 sunColour{1.0f, 1.0f, 1.0f}; // linear, after the atmosphere; a zenith sun is white 1
    Vec3 moonDirection{0.0f, 0.0f, -1.0f};
    float moonElevation = -90.0f;
    Vec3 moonColour;
    Vec3 horizon{0.6f, 0.7f, 0.85f};  // linear horizon colour on the scene target (the haze's in-scatter)
    float night = 0.0f;               // 0 day .. 1 full night (sun below -12 degrees)
    float twilight = 0.0f;            // 1 around sunrise and sunset
    float hazeDensityScale = 1.0f;    // what the haze multiplies its density by
    float radianceScale = 1.0f;       // sky radiance (top-of-atmosphere sun = 1) to the scene target
    float skyAdaptation = 1.0f;       // the eye's partial adaptation: the sky's extra gain at dusk and night
};

// Hillaire 2020 atmosphere, single scattering and a flat multiple-scattering term, integrated on the CPU for the
// sun's colour, the horizon and the adaptation (the shader integrates the same per direction).
AtmosSky computeAtmosSky(const SkyParams& params, Vec3 sunDirection, Vec3 moonDirection);
// Toward the sun and toward the moon this frame: the time of day's when the file has one, else the scene's sun
// (the file's or retail's) and the moon opposite.
std::pair<Vec3, Vec3> sharedSunAndMoon(const Scene& scene);

} // namespace ke::kotor
