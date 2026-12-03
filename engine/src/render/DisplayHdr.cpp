#include "render/DisplayHdr.h"

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <dxgi1_6.h>
#endif

namespace ke {

DisplayHdrInfo queryDisplayHdr(SDL_Window* window)
{
    DisplayHdrInfo info;
#if defined(_WIN32)
    if (window == nullptr) {
        return info;
    }
    HWND hwnd = static_cast<HWND>(
        SDL_GetPointerProperty(SDL_GetWindowProperties(window), SDL_PROP_WINDOW_WIN32_HWND_POINTER, nullptr));
    if (hwnd == nullptr) {
        return info;
    }
    const HMONITOR monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    IDXGIFactory1* factory = nullptr;
    if (FAILED(CreateDXGIFactory1(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory))) || factory == nullptr) {
        return info;
    }
    IDXGIAdapter1* adapter = nullptr;
    for (UINT a = 0; !info.known && factory->EnumAdapters1(a, &adapter) != DXGI_ERROR_NOT_FOUND; ++a) {
        IDXGIOutput* output = nullptr;
        for (UINT o = 0; !info.known && adapter->EnumOutputs(o, &output) != DXGI_ERROR_NOT_FOUND; ++o) {
            IDXGIOutput6* output6 = nullptr;
            DXGI_OUTPUT_DESC1 desc{};
            if (SUCCEEDED(output->QueryInterface(__uuidof(IDXGIOutput6), reinterpret_cast<void**>(&output6)))
                && output6 != nullptr && SUCCEEDED(output6->GetDesc1(&desc)) && desc.Monitor == monitor) {
                info.known = true;
                info.hdrActive = desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                info.minNits = desc.MinLuminance;
                info.maxNits = desc.MaxLuminance;
                info.maxFullFrameNits = desc.MaxFullFrameLuminance;
                info.bitsPerColour = static_cast<int>(desc.BitsPerColor);
                for (const WCHAR* c = desc.DeviceName; *c != 0; ++c) {
                    info.name.push_back(*c < 128 ? static_cast<char>(*c) : '?');
                }
            }
            if (output6 != nullptr) {
                output6->Release();
            }
            output->Release();
        }
        adapter->Release();
    }
    factory->Release();
#else
    (void)window;
#endif
    return info;
}

} // namespace ke
