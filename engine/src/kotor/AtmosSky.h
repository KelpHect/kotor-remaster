#pragma once

// Remaster procedural sky (lane atmos, docs/remaster/atmosphere.md "Sky"). The look of the sky only: the sun and
// the moon come from the one shared source, the time of day of lane relight (kotor/Relight.h: Scene::relight's
// SkyState, kotor::sunDirection). sharedSunAndMoon() reads it; the haze, the sky and the sun shadow map all
// follow it, and the time steps (`time`, `timelapse`) move them together.

#include "kotor/Formats.h"

#include <cstdint>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace ke::kotor {

// Lane worlds (docs/remaster/atmosphere.md "Worlds"): one of the scene's own sun discs ("sky": {"suns": [...]}).
// The first is the key light (the time of day's sun, or the file's or retail's); the others sit at an offset
// from it on the sky, so they move with the hours. Drawn over the procedural or the painted sky; retail's
// painted suns are hidden where the procedural sky replaces the painted one ("horizon": {"keep_below"}).
struct SunDisc {
    float azimuthOffset = 0.0f;   // degrees from the key sun, compass (positive = clockwise seen from above)
    float elevationOffset = 0.0f; // degrees above the key sun
    Vec3 colour{1.0f, 0.96f, 0.9f}; // the star's own colour (display-referred, like the file's other colours)
    float intensity = 1.0f;       // the disc's radiance, x the key sun's (the atmosphere's transmittance applies)
    float diameter = 0.53f;       // degrees across as seen from the planet
    float limbDarkening = 0.6f;   // u of the linear law I(mu) = 1 - u (1 - mu)
    float light = 0.0f;           // a second sun's share of the key light it adds to the haze and far terrain
};

// Lane worlds: one of the planet's moons on the sky ("sky": {"moons": [...]}): a disc at its compass azimuth and
// elevation at local time `atHours` (its phase), its phase lit by the key sun, pale against the day sky and brighter
// at night. With a time of day it turns about the celestial pole with the sun, less its orbital drift (Relight.h
// moonDirectionAt). Drawn behind the clouds, over the procedural or the painted sky.
struct MoonDisc {
    float azimuth = 0.0f;          // compass degrees (0 north, 90 east), as the scene's north_azimuth sets north
    float elevation = 30.0f;       // degrees above the horizon
    float atHours = 22.5f;         // the local time at which azimuth and elevation hold (the moon's orbital phase)
    // The sidereal orbit in standard days. The drift against the sky is 15 x day_hours / (24 x period_days) degrees
    // a game hour: the moon turns at 15 less that from 18:00 to 06:00 and at 15 plus that by day, so each day ends where
    // it began (the clock has no day count). 0 = no drift, the moon keeps pace with the sun.
    float periodDays = 0.0f;
    float diameter = 8.0f;         // degrees across (retail paints its moons large)
    Vec3 colour{0.92f, 0.92f, 0.95f}; // albedo tint (display-referred)
    float day = 0.6f;              // the lit side by day: x the sky's own brightness behind it (a pale disc)
    float night = 1.0f;            // the lit side at night: x a full moon's radiance
    float texture = 0.35f;         // contrast of the procedural maria (0 = a flat disc)
    float earthshine = 0.04f;      // the dark side's faint light, x the lit side
};

// Lane worlds: raymarched volumetric clouds ("sky": {"volumetric_clouds": {...}}), weather-map driven, lit by the
// sun(s) with a multiple-scattering approximation; they shadow the ground through a cloud shadow map.
struct VolumetricClouds {
    enum class Type : std::uint8_t { Cumulus, Stratus, Cirrus, Haze };
    bool enabled = false;
    Type type = Type::Cumulus;
    float coverage = 0.3f;        // 0 clear .. 1 overcast
    float bottom = 1500.0f;       // metres above the ground
    float thickness = 1800.0f;    // metres
    float density = 1.0f;         // x the type's extinction
    float scale = 1.0f;           // x the type's feature size (weather cells, puffs)
    float speed = 8.0f;           // wind at the cloud layer, metres per game second
    float direction = 60.0f;      // compass degrees the wind blows toward
    float shadows = 0.8f;         // how much they darken the sunlit ground (0 = no cloud shadows)
    Vec3 colour{1.0f, 1.0f, 1.0f}; // albedo tint (dust-laden clouds are warmer)
    float seed = 0.0f;            // moves the weather map: another sky with the same settings
    // Lane clouds.
    float cirrus = 0.0f;          // 0..1: a thin sheet of cirrus streaks above the layer (0 = none)
    float cirrusHeight = 8000.0f; // metres above the ground
    float moonLight = 1.0f;       // x the moons' light on the clouds by night (sky.moons)
    float erosion = 1.0f;         // x the Worley erosion of the edges (0 = smooth blobs, 2 = ragged)
    float skyLight = 1.0f;        // x the sky's light on the clouds (their shadowed sides)
};

// Lane worlds: the horizon ("horizon": {...}). The painted backdrop (the sky rooms) is taken into the same light
// as the remastered terrain: a colour match measured each frame between the walkable terrain's far edge and the
// backdrop's ground, the scene's grade and the aerial perspective. Optionally a procedural far terrain carries
// the walkable ground on to the horizon.
struct HorizonParams {
    bool enabled = false;
    float match = 1.0f;           // 0..1: how far the backdrop's ground is matched to the terrain's edge colour
    float saturation = 1.0f;      // the backdrop's saturation after the match
    // With the procedural sky: keep the painted backdrop below this elevation (degrees, seen from the dome's
    // centre), the procedural sky above it (retail's painted suns and sky gone). -90 = no painted backdrop.
    float keepBelow = -90.0f;
    float softness = 1.0f;        // degrees of the blend between the two
    float measureFrom = 60.0f;    // metres: terrain this far from the eye (and near the ground) is the "edge"
    float visibility = 30000.0f;  // metres: e-folding distance of the aerial perspective beyond the haze's reach
    struct FarTerrain {
        bool enabled = false;
        std::optional<float> height;  // world z of its mean ground; default the haze's base, else the entry
        float amplitude = 6.0f;       // metres from trough to crest of the large dunes
        float wavelength = 180.0f;    // metres between crests
        float direction = 60.0f;      // compass degrees the crests run across (the wind)
        float ripples = 1.0f;         // strength of the small ripple normals
        float start = 0.0f;           // metres: no far terrain nearer than this (the module edge)
        float fadeStart = 2500.0f;    // metres: faded into the backdrop between these
        float fadeEnd = 7000.0f;
        float sink = 1.0f;            // metres it sits below the height, so the module's own edge stays on top
    } farTerrain;
};

// A scene light file's "sky" block.
struct SkyParams {
    bool enabled = false;          // draws the procedural sky over the area's sky dome (remaster only)
    float turbidity = 1.0f;        // scales the Mie (haze, dust) density of the atmosphere
    float brightness = 1.0f;       // scales the sky's radiance on the scene target
    float stars = 1.0f;            // star field brightness at full night
    float moonBrightness = 1.0f;
    // Lane worlds: "moon_day_face": the sky.moons discs' full face by day, over the sun's glare (retail's painted
    // dome shows its moons whatever the sun does); 0 = the phase and the glare decide (a moon near the sun vanishes).
    float moonDayFace = 0.0f;
    float cloudCoverage = 0.0f;    // 0 clear .. 1 overcast
    float cloudSpeed = 0.01f;      // texture units per second (drift)
    float cloudDirection = 60.0f;  // compass degrees the clouds move toward
    float twilightHaze = 1.5f;     // extra haze density at dawn and dusk (x (1 + this))
    // The area rooms that are sky (the procedural sky replaces them, the haze treats them as infinitely far).
    // Set by the file ("sky": {"rooms": [...]}); without it only rooms named *_sky count. Neither size nor the
    // fog-free header flag is enough: Tatooine's and Korriban's walkable terrain rooms are fog-free and huge.
    std::vector<std::string> rooms;
    bool roomsSet = false;
    // Lane worlds. A file may give "suns" or "volumetric_clouds" with "enabled": false (the painted sky kept).
    std::vector<SunDisc> suns;
    std::vector<MoonDisc> moons; // lane worlds: at most 4
    // Lane worlds: the procedural sky's colour multiplied toward the zenith (1 at the horizon, this straight up):
    // the deep zenith blue of the painted sky it replaces. {1,1,1} = none.
    Vec3 zenithTint{1.0f, 1.0f, 1.0f};
    VolumetricClouds clouds;
    // Lane worlds: "mode": "hybrid" keeps the painted dome (retail's, or a texture pack's) as the far layer, graded by
    // the time of day and crossfaded to the procedural night sky; our suns, moons, clouds and haze go over it.
    bool hybrid = false;
    bool paintedSunSet = false;    // "painted_sun": the painted sun masked out (ours is the only sun)
    float paintedSunAzimuth = 0.0f;   // degrees, as the moons (0 toward +y, 90 toward +x)
    float paintedSunElevation = 30.0f;
    float paintedSunRadius = 10.0f;   // degrees: the mask's radius (soft over its outer 40 %)
    float highlightLift = 0.5f;       // the painted highlights lifted into HDR (x (1 + this) at white)
    float horizonBlend = 0.0f;        // degrees above the horizon over which the painted sky meets our aerial blue (0 off)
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
