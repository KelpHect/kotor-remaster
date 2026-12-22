#pragma once

#include "kotor/Formats.h"

#include <cstdint>
#include <map>

namespace ke {

class MiniGameWorld;
struct MiniGameView;
struct MiniGameInput;

// Test driver shared by the minigame gate and continuous gameplay walks.
struct TurretPilot {
    MiniGameInput aim(const MiniGameView& view, const MiniGameWorld& world, float dt);
    float bestScore = 0.0f;
    float headingError = 0.0f;
    float pitchError = 0.0f;

private:
    std::uint32_t chosen = 0;
    bool haveChosen = false;
    std::map<std::uint32_t, kotor::Vec3> smoothed;
};

} // namespace ke
