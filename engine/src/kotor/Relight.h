#pragma once

// Remaster relight mode and time of day (lane relight, docs/remaster/relight.md). Data only: the scene light
// file's "relight" and "time_of_day" blocks, the solar model, and the sky state the renderer reads. The
// renderer (render/VulkanRelight.h) lights the world from this state instead of the baked lightmaps.
//
// The shared sun: every pass that needs the sun (relight, haze, objects, ray tracing) reads sunDirection(scene)
// and the scene's sun colour (Scene::diffuse), which the time of day keeps up to date, so everyone agrees.
//
// Units. Colours given in the file are display-referred, as the rest of the scene light file. The sky state
// holds linear radiance scaled so that a white Lambert surface facing the light reflects `radiance` (the 1 / pi
// is folded in), the scene target's gamma (2.2) applied after lighting.

#include "kotor/AtmosSky.h"
#include "kotor/Formats.h"

#include <cstddef>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace ke::kotor {

// The file's "relight": { ... } block. Every key is optional.
struct RelightSettings {
    float lightmapAo = 0.25f;        // share of the baked lightmap kept as an occlusion / detail term (0..1)
    float sunIntensity = 1.0f;       // scales the sun (and the moon)
    float skyIntensity = 1.0f;       // scales the sky / ground hemisphere
    float giFill = 1.0f;             // lane worlds: scales the traced bounce that replaces the hemisphere under RT GI
    float lightmapTint = 0.0f;       // lane worlds: share of the lightmap's chroma kept on the albedo (retail tints sand, rock by the bake)
    std::optional<Vec3> skyColour;   // replaces the time of day's sky colour (display-referred)
    std::optional<Vec3> sunColour;   // lane worlds: replaces the sun's hue at the time of day's brightness (retail's tinted sun)
    std::optional<Vec3> groundColour; // replaces the ground bounce colour
    float retailLights = 1.0f;       // scales the area's own (retail) lights; 0 leaves them out
    float retailLightRadius = 20.0f; // area lights reaching further than this (fill lights for the bake) are left out
    float roughness = 0.8f;          // material defaults where the material table has only a Default record
    float metalness = 0.0f;
    float specular = 1.0f;           // scales the GGX lobe (0 = diffuse only)
    float shadowDistance = 80.0f;    // metres covered by the sun's cascades
    float shadowSoftness = 1.0f;     // scales the sun's angular size (PCSS penumbra)
    bool creatures = true;           // creatures, doors and placeables take the same light
    // Lane worlds: the second of the file's sky.suns discs as a second key light on relit surfaces, this share of the
    // key sun (its colour relative to the first disc's), with its own shadow map. 0 (default): one key light.
    float secondSun = 0.0f;
    // Lane worlds: "sand": {...}: wind-sorted sand grains on the listed textures. Rough diffuse with a back-scatter
    // (opposition) lobe toward the sun behind the eye, and sparse grain glints of the key lights.
    struct Sand {
        std::vector<std::string> textures; // resrefs, lower case
        float retro = 0.0f;   // strength of the back-scatter lobe (0..2)
        float glint = 0.0f;   // brightness of the grain glints (0..8)
        float glintDensity = 1.0f; // x the default share of grains that can glint
    };
    std::optional<Sand> sand;
};

// The file's "time_of_day": { ... } block. With it the sun direction comes from the hours, not "sun".
struct TimeOfDaySettings {
    float hours = 12.0f;             // local solar time, 0..24
    float latitude = 35.0f;          // degrees north
    float northAzimuth = 0.0f;       // where true north lies on the area's compass (0 = +Y, 90 = +X)
    float dayOfYear = 172.0f;        // 1..365 (172: the June solstice)
    // Lane worlds: the planet's day in standard hours. The game's 24 hours are one day, so the sun turns 15 degrees a
    // game hour whatever the planet's day; the day sets the drift of a moon whose orbit is given in standard days
    // (MoonDisc::periodDays).
    float dayHours = 24.0f;
    Vec3 moonColour{0.62f, 0.72f, 1.0f};
    float moonIntensity = 1.0f;      // scales the moon
    // "moon_key": "sky": the moon key light comes from the brightest of the file's sky.moons discs (the moons the
    // player sees) instead of the lunar path, and turns with the time of day (moonDirectionAt). Set by applyRelight.
    bool moonKeyFromSky = false;
    std::optional<MoonDisc> moonKeyDisc;
    // "night": { ... }: the look at full night (SkyState::night 1), blended in by the night factor. A file without
    // it keeps the day look all night (the old behaviour).
    struct Night {
        float exposure = 0.0f;       // stops added to the file's exposure
        float saturation = 1.0f;     // multiplies the grade's saturation
        float temperature = 0.0f;    // added to the grade's temperature (negative: cooler)
        float contrast = 1.0f;       // multiplies the grade's contrast
        float fill = 1.0f;           // multiplies the sky / ground hemisphere (the fill under the moon key)
        float skyGain = 2.5f;        // cap of the procedural sky's night adaptation gain (AtmosSky::skyAdaptation)
        float haze = 1.0f;           // multiplies the haze's key light (the moon's shafts and forward glow)
        // Creatures, doors and placeables a "creatures": false file keeps in Classic's light are relit once the sun
        // is low (SkyState::night > 0): Classic's object light is the area's daytime level, so at night it lit
        // danm14aa's speeders and people as by day over a moonlit meadow.
        bool objects = true;
        // Classic's object light as the relit objects' floor (scene.frag relightObjectFill) at full night, blended
        // from 1 at dusk: 0, they take the moon, the fill and the lamps as the ground does.
        float objectFloor = 0.0f;
    };
    std::optional<Night> night;
};

// The light of the sky at one moment (linear, see Units above).
struct SkyState {
    float hours = 12.0f;
    Vec3 sunDirection{0.0f, 0.0f, 1.0f};  // toward the sun, world space (z up)
    float sunElevation = 90.0f;           // degrees
    Vec3 sunRadiance;                     // after the horizon fade
    Vec3 moonDirection{0.0f, 0.0f, -1.0f};
    float moonElevation = -90.0f;
    Vec3 moonRadiance;
    // The key light: the sun by day, the moon by night (the one the shadow map follows).
    Vec3 keyDirection{0.0f, 0.0f, 1.0f};
    Vec3 keyRadiance;
    bool keyIsMoon = false;
    Vec3 skyRadiance;                     // from straight above
    Vec3 groundRadiance;                  // from straight below (the bounce)
    float night = 0.0f;                   // 0 day .. 1 night: lamps with on_at_night follow it
};

// Direction toward the sun for local solar time `hours` (simple model: declination from the day of the year,
// hour angle 15 degrees an hour, no equation of time). Elevation in degrees through `elevation`.
Vec3 solarDirection(float hours, float latitudeDegrees, float northAzimuthDegrees, float dayOfYear,
                    float* elevationDegrees = nullptr);
// The moon: the sun's path half a day later, mirrored in declination (up by night, a game's moon).
Vec3 lunarDirection(float hours, float latitudeDegrees, float northAzimuthDegrees, float dayOfYear,
                    float* elevationDegrees = nullptr);
// Lane worlds: a sky.moons disc at local time `hours` (toward the moon, z up). It stands at its azimuth and elevation
// at MoonDisc::atHours and turns about the celestial pole with the sun, at the sun's rate (15 degrees a game hour) less
// its orbital drift (0.625 x dayHours / periodDays degrees an hour at night; the day balances it, so each day ends where it
// began). Elevation in degrees through `elevationDegrees`.
Vec3 moonDirectionAt(const MoonDisc& moon, float hours, const TimeOfDaySettings& time, float* elevationDegrees = nullptr);
// The whole sky for a time of day.
SkyState skyAt(const TimeOfDaySettings& time, float hours);
// The sky without a time of day: the scene's own sun (direction and Scene::diffuse) and ambient.
SkyState skyFromScene(const Scene& scene);

// The state relight keeps on the scene (Scene::relight). Mutable: the time of day moves at run time.
struct SceneRelight {
    bool relight = false;                 // the file has a "relight" block: the renderer relights the world
    RelightSettings settings;
    std::optional<TimeOfDaySettings> timeOfDay;
    SkyState sky;
    // The scene light file's lights in Scene::lights: [firstFileLight, firstFileLight + count).
    std::size_t firstFileLight = 0;
    std::size_t fileLightCount = 0;
};

// Applies the file's relight / time of day blocks after applySceneLight (the scene's sun, ambient and the
// file's lights). Creates Scene::relight when the file asks for either. Returns lines for the log.
std::vector<std::string> applyRelight(const SceneLight& file, Scene& scene);
// Moves the time of day (no-op without a time_of_day block): the sky, the scene's sun position and colour,
// its ambient, and the file's lamps that light up at night.
bool setTimeOfDay(Scene& scene, float hours);
// Once a frame: the file lamps with "flicker" set their Scene::lights colour for this moment (the haze and the
// objects' binder read it; the relight pass and the lamps' glow take the same level from lampLevel / scene.clock).
void updateLampFlicker(Scene& scene);
// The one place every pass reads the sun from: toward the key light (sun, or the moon at night).
Vec3 sunDirection(const Scene& scene);

// 0..24, wrapping.
float wrapHours(float hours);

} // namespace ke::kotor
