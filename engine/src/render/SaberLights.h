#pragma once

// Remaster only: the light an ignited lightsaber blade gives (retail's blades light nothing). Each lit blade
// becomes a few point lights along its length, in the blade's colour, with a short reach and a gentle flicker;
// VulkanRemaster puts them in the frame's light lists (rt_lights.glsl lights[], the frame lights) beside the
// area's lights, so the path tracer and the ray tracing passes see them. Classic never calls this.

#include "kotor/Formats.h"

#include <cstdint>
#include <vector>

namespace ke {

struct SaberBladeLight {
    kotor::Vec3 position;
    kotor::Vec3 colour;  // the blade's colour, brightest channel 1, times the strength and flicker
    float radius = 3.5f; // GL attenuation reach (quadratic 9 / (2 r^2)), as the area lights
    std::uint64_t mesh = 0; // the item mesh's uid (EntityMesh::uid), the RemasterInstance key of its blade
};

// Lights per blade point and their reach.
inline constexpr float kSaberLightRadius = 3.5f;
inline constexpr float kSaberLightStrength = 1.6f; // the whole blade's colour x multiplier, shared by its points
inline constexpr int kSaberLightMaxPoints = 5;
// What a lit blade's own triangles give the emissive lights (rt_emissive.comp, the path tracer's emitters) over the
// white an additive batch gets: a thin blade is a small area, and the RT emissive pass is the only path that lights
// a lightmapped wall with it.
inline constexpr float kSaberEmissiveGain = 40.0f;

// The blade colour a texture gives: the mean of its texels weighted by alpha and saturation (the coloured rim
// of the white core), brightest channel 1; by the texture's name (w_lsabre<colour>01) when the texels are not
// kept or are grey.
kotor::Vec3 saberBladeColour(const kotor::Texture& texture);

// The lit blades of the scene's hand items: an item mesh whose model has lightsaber blade nodes and whose
// power clip is powerup, powered or powerdown (00647130), placed as the renderer places it (entity position,
// draw bearing). The points follow the posed blade every frame, swings included.
std::vector<SaberBladeLight> saberBladeLights(const kotor::Scene& scene);

// The points along one blade: `positions` are its world-space vertices; `scale` the power clip's share
// (0..1); `phase` keeps blades from flickering together. Exposed for the tests.
void saberPointsAlong(const std::vector<kotor::Vec3>& positions, kotor::Vec3 colour, float scale, float clock,
                      float phase, std::vector<SaberBladeLight>& out);

} // namespace ke
