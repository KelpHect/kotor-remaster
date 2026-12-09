#pragma once

#include <SDL3/SDL.h>

#include <string>

namespace ke {

// What the window's monitor says about HDR (Windows: IDXGIOutput6::GetDesc1 for the output the window is on).
struct DisplayHdrInfo {
    bool known = false;        // the query ran and found the output
    bool hdrActive = false;    // the output's colour space is HDR10 (Windows HDR is on for this monitor)
    float minNits = 0.0f;      // MinLuminance
    float maxNits = 0.0f;      // MaxLuminance (peak, small window)
    float maxFullFrameNits = 0.0f;
    int bitsPerColour = 8;
    std::string name;          // the output's device name ("\\\\.\\DISPLAY1")
};

DisplayHdrInfo queryDisplayHdr(SDL_Window* window);

} // namespace ke
