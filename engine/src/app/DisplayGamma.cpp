#include "app/DisplayGamma.h"

#include "core/Log.h"

#include <SDL3/SDL.h>

#include <algorithm>
#include <cmath>
#include <cstdlib>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#endif

namespace ke {

namespace {

constexpr float kGammaMinimum = 0.1f;
constexpr float kGammaMaximum = 2.0f;
constexpr float kGammaDefault = 1.0f;

#if defined(_WIN32)
struct GammaState {
    WORD original[3][256]{};
    bool haveOriginal = false;
    bool changed = false;
    float lastSlider = -1.0f;
    ~GammaState()
    {
        restore();
    }
    void restore()
    {
        if (!changed || !haveOriginal) {
            return;
        }
        if (HDC dc = GetDC(nullptr)) {
            SetDeviceGammaRamp(dc, original);
            ReleaseDC(nullptr, dc);
        }
        changed = false;
        lastSlider = -1.0f;
    }
};

GammaState& state()
{
    static GammaState instance;
    return instance;
}
#endif

} // namespace

float gammaForSlider(float slider)
{
    const float s = std::clamp(slider, 0.0f, 100.0f);
    return s <= 50.0f ? kGammaMinimum + (kGammaDefault - kGammaMinimum) * (s / 50.0f)
                      : kGammaDefault + (kGammaMaximum - kGammaDefault) * ((s - 50.0f) / 50.0f);
}

void applyDisplayGamma(SDL_Window* window, float slider)
{
#if defined(_WIN32)
    GammaState& gamma = state();
    if (window == nullptr || slider == gamma.lastSlider) {
        return;
    }
    gamma.lastSlider = slider;
    HDC dc = GetDC(nullptr); // the display, as retail's SetDeviceGammaRamp call (0044d990) targets it
    if (dc == nullptr) {
        return;
    }
    if (!gamma.haveOriginal) {
        gamma.haveOriginal = GetDeviceGammaRamp(dc, gamma.original) != FALSE;
        if (!gamma.haveOriginal) {
            ReleaseDC(nullptr, dc);
            return;
        }
        std::atexit([] { state().restore(); });
    }
    if (slider == 50.0f) {
        // The table's default: the display's own ramp.
        SetDeviceGammaRamp(dc, gamma.original);
        gamma.changed = false;
        ReleaseDC(nullptr, dc);
        return;
    }
    const double exponent = 1.0 / static_cast<double>(gammaForSlider(slider));
    WORD ramp[3][256];
    for (int channel = 0; channel < 3; ++channel) {
        for (int i = 0; i < 256; ++i) {
            const int level = static_cast<int>(std::pow(static_cast<double>(i) / 255.0, exponent) * 255.0);
            ramp[channel][i] = static_cast<WORD>((std::clamp(level, 0, 255) << 8) | i);
        }
    }
    gamma.changed = SetDeviceGammaRamp(dc, ramp) != FALSE;
    if (!gamma.changed) {
        logWarn("SetDeviceGammaRamp refused the ramp");
    }
    ReleaseDC(nullptr, dc);
#else
    (void)window;
    (void)slider;
#endif
}

void restoreDisplayGamma()
{
#if defined(_WIN32)
    state().restore();
#endif
}

} // namespace ke
