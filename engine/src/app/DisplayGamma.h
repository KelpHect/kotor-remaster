#pragma once

struct SDL_Window;

namespace ke {

// The options' Gamma slider (SLI_GAMMA, swkotor.ini "Brightness" 0..100). Retail sets the display's gamma ramp with
// SetDeviceGammaRamp (swkotor.exe 0044d990: ramp[c][i] = (ftol(pow(i / 255, g) * 255) << 8) | i for the three
// channels) and puts the original ramp back on exit. The slider maps onto gamma.2da's range (minimum 0.1, maximum
// 2.0, default 1.0; the reader of the slider was not located, so the mapping is an ENGINE CHOICE: the slider centre
// is the table's default, the ends are its minimum and maximum) and the ramp's exponent is 1 / gamma.
// A no-op on platforms without a gamma ramp or for a window with no device context.
void applyDisplayGamma(SDL_Window* window, float slider);
// Puts the display's own ramp back (also done at process exit).
void restoreDisplayGamma();
// The gamma value (not the exponent) a slider position stands for.
float gammaForSlider(float slider);

} // namespace ke
