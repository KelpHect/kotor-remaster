// retailcap.dll - capture mod for the RETAIL 2003 swkotor.exe (KotOR 1), loaded by retailcap_launch.exe into a
// private copy of the game. It never patches code: every hook is an import-address-table (IAT) entry of
// swkotor.exe, and every engine address it reads or calls is checked against the build below before use.
//
// Build under test: swkotor.exe SHA-256 0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6
// (PE TimeDateStamp 0x402bc2d9, SizeOfImage 0x46d000, fixed base 0x400000, no ASLR). Evidence for each address is
// the IDA listing of that build; the line is quoted next to the address in kAddr below.
//
// What it does, driven by a step script (RETAILCAP_CFG names the config file, see parseConfig):
//   - steps run at the end of each main-loop frame (SwapBuffers called from WinMain, return 0x4048c7), on the
//     game's main thread: wait, post synthetic mouse clicks to the game window, run a cheat-console command line
//     (sub_44c1f0, retail's own command interpreter: `warp`, `giveitem` ...), run an NCS script from Override
//     (RunScript 0x5d0fc0, the call ExecuteScript makes), wait for a module, then capture;
//   - capture: the game clock (QueryPerformanceCounter / GetTickCount, the only time sources of the game timer
//     0x5ec210) advances by exactly 1/fps per captured frame; the world camera takes the pose of the camera CSV
//     row for that frame (position, orientation, vertical FOV written into the scene camera just before its
//     projection is set up); the frame is read back after the world draw and before the GUI draw (the last
//     glPopMatrix of the camera render 0x45c540) and piped to ffmpeg.
//
// Never fault the host: pointers from the engine are range-checked with VirtualQuery before reads, and a
// mismatch in any address check disables the mod (all hooks pass through).

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <intrin.h>
#include <GL/gl.h>

#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#pragma intrinsic(_ReturnAddress)
#pragma intrinsic(_AddressOfReturnAddress)

#ifndef GL_BGRA_EXT
#define GL_BGRA_EXT 0x80E1
#endif

namespace {

// ---------------------------------------------------------------------------------------------------------------
// Build-checked addresses (swkotor.exe 0290889e...74e6). `expect` bytes are verified before anything is hooked.
// ---------------------------------------------------------------------------------------------------------------
struct Pin {
    const char* name;
    std::uintptr_t address;
    const char* expect; // hex bytes at address
};
const Pin kPins[] = {
    // 0x45c300: cdecl wrapper `gluPerspective(fovy, aspect, zNear, zFar)`; its call `0x45c328 call gluPerspective`
    // returns to 0x45c32d `retn`. ESI is not touched, so it still holds the camera of 0x45c540.
    {"persp_wrapper", 0x45c300, "8b4424208b4c241c8b542418508b4424"},
    {"persp_wrapper_ret", 0x45c32d, "c3"},
    // 0x45c540: scene camera render (`mov esi, ecx` at 0x45c54c), vtable 0x741b20 slot 2. Reads fovy +0x1d0,
    // near +0x1dc, far +0x1e0, position +0x7c (124), orientation quaternion (w,x,y,z) +0x88 (136).
    {"camera_render", 0x45c540, "558bec83e4f883ec68535556"},
    {"camera_persp_call", 0x45c70f, "e8ecfbffff"},
    // 0x45cc37 `call edi ; glMatrixMode`, 0x45cc39 `call ebx ; glPopMatrix` -> returns to 0x45cc3b: the end of the
    // world draw, before WinMain draws the GUI.
    {"camera_last_pop", 0x45cc36, "52ffd7ffd3"},
    // 0x44c1f0: command interpreter `char* sub_44c1f0(const char* line)` (`mov eax, 0C080h; call __alloca_probe`).
    {"console_exec", 0x44c1f0, "b880c00000e8"},
    // 0x5d0fc0: `mov ecx, [ecx]; jmp sub_5d45d0` - RunScript(CExoString* name, objectId self, int flag), thiscall
    // on the object at [0x7a3a00], retn 0Ch (ExecuteScript 0x535b70 calls it the same way).
    {"run_script", 0x5d0fc0, "8b09e9"},
    {"run_script_body", 0x5d45d0, "535556578b7c2414"},
    // 0x5ed530: `mov ecx, [ecx+4]; jmp ...` - client -> current module; module name CExoString at +56 (whereami).
    {"current_module", 0x5ed530, "8b4904e9"},
    // 0x4048c1 `call ds:SwapBuffers` in WinMain's frame loop (6 bytes) -> returns to 0x4048c7.
    {"main_swap", 0x4048c1, "ff150cd07300"},
    // 0x5f0c60: `int __stdcall valid_mode(w, h)` (`mov eax, [esp+4]; cmp eax, 320h; jnz`), retn 8. Accepts only
    // 800x600, 1024x768, 1280x960, 1280x1024, 1600x1200; anything else in swkotor.ini becomes 800x600 (recon 16).
    {"valid_mode", 0x5f0c60, "8b4424043d20030000"},
    // 0x5e0960 (input warp: SetCursorPos, then `mov dword ptr [edi+384h], 1`) arms "swallow the next mouse
    // message", which 0x5e12a0 (the window's mouse queue, `mov eax, [esi+384h]`) consumes instead of the event.
    // The input object is [[0x7a39e4]+4] (wndproc 0x402e7f `mov ecx, dword_7A39E4; call 0x5df590` -> `mov ecx,
    // [ecx+4]; jmp 0x5e12a0`). Our SetCursorPos stub sends no real move, so the flag would eat a synthetic one.
    {"mouse_swallow_set", 0x5e09a9, "c7878403000001000000"},
    // 0x603d21 in the in-game client frame 0x602eb0: `mov ecx, [esi+274h]; push flt_78E574; call 0x40cc50`, the
    // in-game GUI manager's render (walks its panel lists and calls each panel's render, vtable +52; then the
    // cursor), `retn 4`. Menus and load screens render through other call sites (0x401c64, 0x4b3...), untouched.
    {"ingame_gui_call", 0x603d21, "e82a8fe0ff"},
    {"gui_render", 0x40cc50, "83ec1053555657"},
    {"gui_render_ret", 0x40ce63, "c20400"},
    {"mouse_swallow_test", 0x5e12c2, "8b8684030000"},
};
constexpr std::uintptr_t kValidMode = 0x5f0c60;
constexpr std::uintptr_t kInGameGuiCall = 0x603d21; // call rel32 -> kGuiRender
constexpr std::uintptr_t kGuiRender = 0x40cc50;

constexpr std::uintptr_t kMainSwapReturn = 0x4048c7;
constexpr std::uintptr_t kLoadSwapReturn = 0x401cc8; // 0x401cc2 `call ds:SwapBuffers` in the loading screen 0x401c10
constexpr std::uintptr_t kPerspReturn = 0x45c32d;
constexpr std::uintptr_t kLastPopReturn = 0x45cc3b;
constexpr std::uintptr_t kCameraVtable = 0x741b20; // ctor 0x45c353 `mov [esi], offset 0x741b20`
constexpr std::uintptr_t kBlock = 0x7a39fc;        // global app object (WinMain `Block`): +4 client, +8 server
constexpr std::uintptr_t kScriptVmHolder = 0x7a3a00; // `mov ecx, dword_7A3A00` before RunScript
constexpr std::uintptr_t kAppObject = 0x7a39e4;   // [[kAppObject]+4] = input object (see kPins mouse_swallow_*)
constexpr std::uintptr_t kInputSwallow = 0x384;
constexpr std::uintptr_t kQuitFlag = 0x7a39b8;     // WinMain loop runs `while (dword_7A39B8 == 0)`
constexpr std::uintptr_t kConsoleExec = 0x44c1f0;
constexpr std::uintptr_t kRunScript = 0x5d0fc0;
constexpr std::uintptr_t kCurrentModule = 0x5ed530;
constexpr int kCamPos = 124, kCamQuat = 136, kCamFov = 464, kCamSize = 512;

// IAT slots of swkotor.exe (IDA import table of this build).
struct IatSlot {
    std::uintptr_t slot;
    const char* dll;
    const char* name;
};
const IatSlot kIatSwap = {0x73d00c, "gdi32.dll", "SwapBuffers"};
const IatSlot kIatQpc = {0x73d1a8, "kernel32.dll", "QueryPerformanceCounter"};
const IatSlot kIatTick = {0x73d0f8, "kernel32.dll", "GetTickCount"};
const IatSlot kIatPersp = {0x73d02c, "glu32.dll", "gluPerspective"};
const IatSlot kIatPop = {0x73d2fc, "opengl32.dll", "glPopMatrix"};
const IatSlot kIatSetCursor = {0x73d3c8, "user32.dll", "SetCursorPos"};
const IatSlot kIatCursorInfo = {0x73d3cc, "user32.dll", "GetCursorInfo"};
const IatSlot kIatGammaRamp = {0x73d020, "gdi32.dll", "SetDeviceGammaRamp"};
const IatSlot kIatDrawElements = {0x73d258, "opengl32.dll", "glDrawElements"};
const IatSlot kIatGetString = {0x73d290, "opengl32.dll", "glGetString"};

// ---------------------------------------------------------------------------------------------------------------
// Log
// ---------------------------------------------------------------------------------------------------------------
FILE* g_log = nullptr;
volatile std::uint64_t g_frame = 0; // main-loop frames seen (the watchdog reads it from its own thread)

void logf(const char* fmt, ...)
{
    if (!g_log) {
        return;
    }
    SYSTEMTIME t;
    GetLocalTime(&t);
    std::fprintf(g_log, "%02d:%02d:%02d.%03d f%llu ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds,
                 static_cast<unsigned long long>(g_frame));
    va_list a;
    va_start(a, fmt);
    std::vfprintf(g_log, fmt, a);
    va_end(a);
    std::fputc('\n', g_log);
    std::fflush(g_log);
}

// ---------------------------------------------------------------------------------------------------------------
// Safe reads
// ---------------------------------------------------------------------------------------------------------------
bool readable(const void* p, std::size_t n)
{
    if (!p) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    std::uintptr_t a = reinterpret_cast<std::uintptr_t>(p);
    const std::uintptr_t end = a + n;
    while (a < end) {
        if (VirtualQuery(reinterpret_cast<void*>(a), &mbi, sizeof mbi) != sizeof mbi) {
            return false;
        }
        if (mbi.State != MEM_COMMIT || (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0) {
            return false;
        }
        const DWORD rw = PAGE_READWRITE | PAGE_READONLY | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE |
                         PAGE_WRITECOPY | PAGE_EXECUTE_WRITECOPY;
        if ((mbi.Protect & rw) == 0) {
            return false;
        }
        a = reinterpret_cast<std::uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
    }
    return true;
}
bool writable(const void* p, std::size_t n)
{
    if (!readable(p, n)) {
        return false;
    }
    MEMORY_BASIC_INFORMATION mbi{};
    VirtualQuery(p, &mbi, sizeof mbi);
    return (mbi.Protect & (PAGE_READWRITE | PAGE_EXECUTE_READWRITE)) != 0 &&
           reinterpret_cast<std::uintptr_t>(p) + n <= reinterpret_cast<std::uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
}
template <class T> bool readValue(std::uintptr_t a, T& out)
{
    if (!readable(reinterpret_cast<void*>(a), sizeof(T))) {
        return false;
    }
    std::memcpy(&out, reinterpret_cast<void*>(a), sizeof(T));
    return true;
}

// ---------------------------------------------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------------------------------------------
struct Step {
    std::string op;
    std::vector<std::string> args;
    std::string line;
};
struct CamRow {
    float eye[3];
    float target[3];
    float fovy;
    float roll;
};
struct Config {
    std::string ffmpeg;
    std::string out;
    std::string crf = "16";
    std::string preset = "slow";
    int fps = 30;
    std::string capturePoint = "world"; // world | swap
    std::vector<Step> steps;
    std::vector<CamRow> camera;
    int prerollMs = -1; // camera csv "#preroll_ms,N": module time of the clip's first frame (-1: not given)
    std::string shotDir;
    bool blockUserInput = true;
    int modeW = 0, modeH = 0; // an extra display mode retail should accept (window size, e.g. 1920x1080)
    bool diagDraws = false;   // log GL array state of suspicious glDrawElements calls (read-only)
    std::vector<std::string> hideExt; // GL extensions retail must not see (it then takes its other code path)
};
Config g_cfg;
bool g_enabled = false; // every address check passed

std::vector<std::string> split(const std::string& s)
{
    std::vector<std::string> w;
    std::size_t i = 0;
    while (i < s.size()) {
        while (i < s.size() && (s[i] == ' ' || s[i] == '\t')) {
            ++i;
        }
        if (i >= s.size()) {
            break;
        }
        std::size_t j = i;
        while (j < s.size() && s[j] != ' ' && s[j] != '\t') {
            ++j;
        }
        w.push_back(s.substr(i, j - i));
        i = j;
    }
    return w;
}

bool loadCamera(const std::string& path)
{
    FILE* f = std::fopen(path.c_str(), "r");
    if (!f) {
        logf("ERROR camera csv %s: cannot open", path.c_str());
        return false;
    }
    char line[512];
    while (std::fgets(line, sizeof line, f)) {
        int preroll = 0;
        if (std::sscanf(line, "#preroll_ms,%d", &preroll) == 1 && preroll >= 0) {
            g_cfg.prerollMs = preroll;
            continue;
        }
        if (line[0] == '#' || line[0] == 'f') { // comment or header "frame,..."
            continue;
        }
        CamRow r{};
        int frame = 0;
        if (std::sscanf(line, "%d,%f,%f,%f,%f,%f,%f,%f,%f", &frame, &r.eye[0], &r.eye[1], &r.eye[2], &r.target[0],
                        &r.target[1], &r.target[2], &r.fovy, &r.roll) == 9) {
            if (frame != static_cast<int>(g_cfg.camera.size())) {
                logf("ERROR camera csv %s: frame %d out of order", path.c_str(), frame);
                std::fclose(f);
                return false;
            }
            g_cfg.camera.push_back(r);
        }
    }
    std::fclose(f);
    logf("camera csv %s: %zu frames, pre-roll %d ms%s", path.c_str(), g_cfg.camera.size(), g_cfg.prerollMs,
         g_cfg.prerollMs < 0 ? " (none: the capture starts whenever the capture step runs)" : "");
    return !g_cfg.camera.empty();
}

bool parseConfig(const char* path)
{
    FILE* f = std::fopen(path, "r");
    if (!f) {
        logf("ERROR config %s: cannot open", path);
        return false;
    }
    char buf[1024];
    bool ok = true;
    while (std::fgets(buf, sizeof buf, f)) {
        std::string line(buf);
        while (!line.empty() && (line.back() == '\n' || line.back() == '\r')) {
            line.pop_back();
        }
        if (line.empty() || line[0] == '#') {
            continue;
        }
        const std::size_t eq = line.find('=');
        const std::size_t sp = line.find(' ');
        if (eq != std::string::npos && (sp == std::string::npos || eq < sp)) {
            const std::string k = line.substr(0, eq), v = line.substr(eq + 1);
            if (k == "ffmpeg") g_cfg.ffmpeg = v;
            else if (k == "out") g_cfg.out = v;
            else if (k == "crf") g_cfg.crf = v;
            else if (k == "preset") g_cfg.preset = v;
            else if (k == "fps") g_cfg.fps = std::atoi(v.c_str());
            else if (k == "capture_point") g_cfg.capturePoint = v;
            else if (k == "shot_dir") g_cfg.shotDir = v;
            else if (k == "block_user_input") g_cfg.blockUserInput = v != "0";
            else if (k == "diag_draws") g_cfg.diagDraws = v != "0";
            else if (k == "hide_ext") {
                std::string list = v;
                for (char& ch : list) {
                    if (ch == ',') ch = ' ';
                }
                g_cfg.hideExt = split(list);
            }
            else if (k == "mode") ok = std::sscanf(v.c_str(), "%dx%d", &g_cfg.modeW, &g_cfg.modeH) == 2 && ok;
            else if (k == "camera") ok = loadCamera(v) && ok;
            else {
                logf("ERROR config: unknown key '%s'", k.c_str());
                ok = false;
            }
            continue;
        }
        Step s;
        s.line = line;
        std::vector<std::string> w = split(line);
        s.op = w[0];
        s.args.assign(w.begin() + 1, w.end());
        g_cfg.steps.push_back(s);
    }
    std::fclose(f);
    if (g_cfg.fps <= 0 || g_cfg.fps > 240) {
        logf("ERROR config: fps %d", g_cfg.fps);
        ok = false;
    }
    logf("config %s: %zu steps, capture point %s, fps %d", path, g_cfg.steps.size(), g_cfg.capturePoint.c_str(), g_cfg.fps);
    return ok;
}

// ---------------------------------------------------------------------------------------------------------------
// Address self-test
// ---------------------------------------------------------------------------------------------------------------
bool hexBytes(const char* hex, std::vector<unsigned char>& out)
{
    out.clear();
    for (const char* p = hex; p[0] && p[1]; p += 2) {
        char b[3] = {p[0], p[1], 0};
        out.push_back(static_cast<unsigned char>(std::strtoul(b, nullptr, 16)));
    }
    return true;
}

bool selfTest()
{
    const auto base = reinterpret_cast<std::uintptr_t>(GetModuleHandleA(nullptr));
    const auto* dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    const auto* nt = reinterpret_cast<const IMAGE_NT_HEADERS32*>(base + dos->e_lfanew);
    logf("host base 0x%08x timestamp 0x%08x size 0x%08x", static_cast<unsigned>(base), nt->FileHeader.TimeDateStamp,
         nt->OptionalHeader.SizeOfImage);
    if (base != 0x400000 || nt->FileHeader.TimeDateStamp != 0x402bc2d9 || nt->OptionalHeader.SizeOfImage != 0x46d000) {
        logf("ERROR self-test: not the swkotor.exe build this mod was written for; mod disabled");
        return false;
    }
    bool ok = true;
    for (const Pin& pin : kPins) {
        std::vector<unsigned char> want;
        hexBytes(pin.expect, want);
        const void* at = reinterpret_cast<const void*>(pin.address);
        const bool match = readable(at, want.size()) && std::memcmp(at, want.data(), want.size()) == 0;
        logf("pin %-18s 0x%08x %s", pin.name, static_cast<unsigned>(pin.address), match ? "OK" : "MISMATCH");
        ok = ok && match;
    }
    if (!ok) {
        logf("ERROR self-test: prologue mismatch; mod disabled");
    }
    return ok;
}

// ---------------------------------------------------------------------------------------------------------------
// IAT hooks
// ---------------------------------------------------------------------------------------------------------------
bool patchIat(const IatSlot& s, void* hook, void** original)
{
    HMODULE m = GetModuleHandleA(s.dll); // static imports of swkotor.exe: loaded before this DLL
    void* real = m ? reinterpret_cast<void*>(GetProcAddress(m, s.name)) : nullptr;
    void** slot = reinterpret_cast<void**>(s.slot);
    if (!real || !readable(slot, 4)) {
        logf("ERROR iat %s!%s: unresolved", s.dll, s.name);
        return false;
    }
    if (*slot != real) {
        // Before the loader binds imports the slot holds the hint/name RVA; this mod runs after binding.
        logf("ERROR iat %s!%s: slot 0x%08x holds %p, expected %p", s.dll, s.name, static_cast<unsigned>(s.slot), *slot, real);
        return false;
    }
    *original = real;
    DWORD old = 0;
    if (!VirtualProtect(slot, 4, PAGE_READWRITE, &old)) {
        logf("ERROR iat %s!%s: VirtualProtect failed", s.dll, s.name);
        return false;
    }
    InterlockedExchange(reinterpret_cast<volatile LONG*>(slot), static_cast<LONG>(reinterpret_cast<std::uintptr_t>(hook)));
    VirtualProtect(slot, 4, old, &old);
    logf("iat %s!%s hooked", s.dll, s.name);
    return true;
}

using SwapBuffers_t = BOOL(WINAPI*)(HDC);
using Qpc_t = BOOL(WINAPI*)(LARGE_INTEGER*);
using Tick_t = DWORD(WINAPI*)();
using Persp_t = void(WINAPI*)(double, double, double, double);
using Pop_t = void(WINAPI*)();
using SetCursorPos_t = BOOL(WINAPI*)(int, int);
using GetCursorInfo_t = BOOL(WINAPI*)(PCURSORINFO);
SwapBuffers_t g_realSwap = nullptr;
Qpc_t g_realQpc = nullptr;
Tick_t g_realTick = nullptr;
Persp_t g_realPersp = nullptr;
Pop_t g_realPop = nullptr;
SetCursorPos_t g_realSetCursorPos = nullptr;
GetCursorInfo_t g_realGetCursorInfo = nullptr;

// ---------------------------------------------------------------------------------------------------------------
// Virtual clock
// ---------------------------------------------------------------------------------------------------------------
volatile bool g_vclock = false;
LARGE_INTEGER g_qpcFreq{};
std::int64_t g_vQpcBase = 0;
DWORD g_vTickBase = 0;
std::uint64_t g_vFrames = 0;      // frames stepped on the virtual clock
std::uint64_t g_qpcCallsThisFrame = 0;
DWORD g_mainThread = 0;

std::int64_t virtualQpc()
{
    // base + frames * freq / fps, rounded once per frame (no drift).
    return g_vQpcBase + static_cast<std::int64_t>((g_vFrames * static_cast<std::uint64_t>(g_qpcFreq.QuadPart) +
                                                   static_cast<std::uint64_t>(g_cfg.fps) / 2) /
                                                  static_cast<std::uint64_t>(g_cfg.fps));
}

BOOL WINAPI hkQpc(LARGE_INTEGER* out)
{
    if (!g_vclock || GetCurrentThreadId() != g_mainThread) {
        return g_realQpc(out);
    }
    if (++g_qpcCallsThisFrame == 2000000) {
        // A loop waiting for time to pass would never end on a frozen clock: give real time back and say so.
        logf("ERROR virtual clock: 2M timer reads in one frame (a wait loop?); virtual clock OFF, capture invalid");
        g_vclock = false;
        return g_realQpc(out);
    }
    if (!out) {
        return FALSE;
    }
    out->QuadPart = virtualQpc();
    return TRUE;
}

DWORD WINAPI hkTick()
{
    if (!g_vclock || GetCurrentThreadId() != g_mainThread) {
        return g_realTick();
    }
    return g_vTickBase + static_cast<DWORD>((g_vFrames * 1000ull + g_cfg.fps / 2) / g_cfg.fps);
}

void startVirtualClock()
{
    LARGE_INTEGER now{};
    g_realQpc(&now);
    g_vQpcBase = now.QuadPart;
    g_vTickBase = g_realTick();
    g_vFrames = 0;
    g_qpcCallsThisFrame = 0;
    g_vclock = true;
    logf("virtual clock ON: qpc base %lld freq %lld, %d fps", now.QuadPart, g_qpcFreq.QuadPart, g_cfg.fps);
}

// ---------------------------------------------------------------------------------------------------------------
// Camera
// ---------------------------------------------------------------------------------------------------------------
HWND g_hwnd = nullptr; // the game window (first SwapBuffers)
volatile std::uint32_t g_hideGui = 0; // hide_gui step: skip the in-game GUI render (see redirectInGameGui)
volatile std::uintptr_t g_perspEsi = 0;
bool g_camOverride = false; // write the pose this frame
int g_camRow = 0;
int g_cameraRenders = 0;      // camera renders (0x45c540 via 0x45c32d) this frame, GUI views included
int g_worldRenders = 0;       // full-window (world) camera renders this frame
bool g_inWorldRender = false; // between the world camera's projection setup and its final glPopMatrix
std::uintptr_t g_worldCamera = 0;
bool g_posedThisFrame = false;
bool g_capturedThisFrame = false;

// Rotation matrix columns (right, up, back) -> quaternion (w, x, y, z), retail's layout at camera +0x88:
// 0x425ca0 builds the view as glRotatef(-2 acos(w) deg, axis) then glTranslatef(-pos), and 0x4a9bb0 rotates a vector
// with R00 = 1 - 2(y^2 + z^2), R01 = 2(xy - wz), R02 = 2(xz + wy), so q = (w, x, y, z) is the camera's world rotation:
// the camera looks down its local -Z with +Y up (OpenGL convention).
void poseToRetail(const CamRow& r, float pos[3], float q[4])
{
    float f[3] = {r.target[0] - r.eye[0], r.target[1] - r.eye[1], r.target[2] - r.eye[2]};
    float fl = std::sqrt(f[0] * f[0] + f[1] * f[1] + f[2] * f[2]);
    for (float& c : f) c /= fl;
    // Our engine (Application.cpp, cinema pose): right = forward x (0,0,1), up = right x forward, then roll.
    float rt[3] = {f[1] * 1.0f - f[2] * 0.0f, f[2] * 0.0f - f[0] * 1.0f, f[0] * 0.0f - f[1] * 0.0f};
    float rl = std::sqrt(rt[0] * rt[0] + rt[1] * rt[1] + rt[2] * rt[2]);
    if (rl > 1e-4f) {
        for (float& c : rt) c /= rl;
    } else {
        rt[0] = 1; rt[1] = 0; rt[2] = 0;
    }
    float up[3] = {rt[1] * f[2] - rt[2] * f[1], rt[2] * f[0] - rt[0] * f[2], rt[0] * f[1] - rt[1] * f[0]};
    const float roll = r.roll * 3.14159265f / 180.0f;
    float up2[3], rt2[3];
    for (int i = 0; i < 3; ++i) {
        up2[i] = up[i] * std::cos(roll) + rt[i] * std::sin(roll);
    }
    // right after roll = forward x up2
    rt2[0] = f[1] * up2[2] - f[2] * up2[1];
    rt2[1] = f[2] * up2[0] - f[0] * up2[2];
    rt2[2] = f[0] * up2[1] - f[1] * up2[0];
    // Columns: X = right, Y = up, Z = -forward.
    const float m00 = rt2[0], m10 = rt2[1], m20 = rt2[2];
    const float m01 = up2[0], m11 = up2[1], m21 = up2[2];
    const float m02 = -f[0], m12 = -f[1], m22 = -f[2];
    const float tr = m00 + m11 + m22;
    float w, x, y, z;
    if (tr > 0.0f) {
        const float s = std::sqrt(tr + 1.0f) * 2.0f;
        w = 0.25f * s; x = (m21 - m12) / s; y = (m02 - m20) / s; z = (m10 - m01) / s;
    } else if (m00 > m11 && m00 > m22) {
        const float s = std::sqrt(1.0f + m00 - m11 - m22) * 2.0f;
        w = (m21 - m12) / s; x = 0.25f * s; y = (m01 + m10) / s; z = (m02 + m20) / s;
    } else if (m11 > m22) {
        const float s = std::sqrt(1.0f + m11 - m00 - m22) * 2.0f;
        w = (m02 - m20) / s; x = (m01 + m10) / s; y = 0.25f * s; z = (m12 + m21) / s;
    } else {
        const float s = std::sqrt(1.0f + m22 - m00 - m11) * 2.0f;
        w = (m10 - m01) / s; x = (m02 + m20) / s; y = (m12 + m21) / s; z = 0.25f * s;
    }
    if (w < 0.0f) { // acos(w) in 0x425ca0: keep the short rotation
        w = -w; x = -x; y = -y; z = -z;
    }
    const float n = std::sqrt(w * w + x * x + y * y + z * z);
    q[0] = w / n; q[1] = x / n; q[2] = y / n; q[3] = z / n;
    pos[0] = r.eye[0]; pos[1] = r.eye[1]; pos[2] = r.eye[2];
}

void __stdcall hkPerspective(double fovy, double aspect, double zNear, double zFar)
{
    const std::uintptr_t ret = reinterpret_cast<std::uintptr_t>(_ReturnAddress());
    const std::uintptr_t cam = g_perspEsi;
    if (g_enabled && ret == kPerspReturn && GetCurrentThreadId() == g_mainThread) {
        ++g_cameraRenders;
        std::uint32_t vt = 0;
        // GUI 3D views use the same camera class: the main menu's model (fovy 22.7) renders with its own explicit
        // viewport (+492/+496, 0x45c540 `if (this+492 || this+496) sub_459170(...)`) or inside the GUI's 4:3 GL viewport
        // (aspect 1.3333 with +492/+496 zero, retailcap log 8 Dec). The world camera has no explicit viewport and
        // takes the whole window, so its aspect (width / height of GL_VIEWPORT, 0x45c540) is the window's.
        std::int32_t vpW = -1, vpH = -1;
        RECT client{};
        const bool fullWindow = g_hwnd && GetClientRect(g_hwnd, &client) && client.bottom > 0 &&
                                std::fabs(aspect - static_cast<double>(client.right) / client.bottom) < 0.002;
        const bool isCamera = readValue(cam, vt) && vt == kCameraVtable && writable(reinterpret_cast<void*>(cam), kCamSize) &&
                              readValue(cam + 492, vpW) && readValue(cam + 496, vpH) && vpW == 0 && vpH == 0 && fullWindow;
        g_inWorldRender = isCamera;
        if (isCamera) {
            ++g_worldRenders;
        }
        if (isCamera || g_cameraRenders == 1) {
            static std::uintptr_t lastLogged = 0;
            if (cam != lastLogged) {
                lastLogged = cam;
                logf("camera render: object 0x%08x vtable 0x%08x viewport %dx%d %s, fovy %.3f aspect %.4f near %.3f far %.1f",
                     static_cast<unsigned>(cam), vt, vpW, vpH, isCamera ? "world camera" : "not the world camera", fovy,
                     aspect, zNear, zFar);
            }
        }
        if (g_camOverride && isCamera && g_worldRenders == 1 && g_camRow >= 0 &&
            g_camRow < static_cast<int>(g_cfg.camera.size())) {
            const CamRow& row = g_cfg.camera[g_camRow];
            float pos[3], q[4];
            poseToRetail(row, pos, q);
            auto* p = reinterpret_cast<float*>(cam + kCamPos);
            auto* o = reinterpret_cast<float*>(cam + kCamQuat);
            auto* fv = reinterpret_cast<float*>(cam + kCamFov);
            p[0] = pos[0]; p[1] = pos[1]; p[2] = pos[2];
            o[0] = q[0]; o[1] = q[1]; o[2] = q[2]; o[3] = q[3];
            *fv = row.fovy;
            fovy = row.fovy;
            g_worldCamera = cam;
            g_posedThisFrame = true;
        }
    }
    g_realPersp(fovy, aspect, zNear, zFar);
}

// Captures ESI (the camera, see kPins persp_wrapper) and tail-jumps to hkPerspective with the stack untouched, so its
// return address is the caller's (0x45c32d for the scene camera).
__declspec(naked) void hkPerspectiveStub()
{
    __asm {
        mov g_perspEsi, esi
        jmp hkPerspective
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Capture (ffmpeg pipe)
// ---------------------------------------------------------------------------------------------------------------
HANDLE g_ffIn = nullptr;
PROCESS_INFORMATION g_ffProc{};
std::vector<unsigned char> g_pixels;
int g_capW = 0, g_capH = 0;
int g_captured = 0;
bool g_capturing = false;
int g_prerollLeft = 0;          // virtual-clock frames still to step before capture frame 0
std::int64_t g_moduleStartQpc = 0; // real QPC of the first world render of the wait_module module
bool g_captureFailed = false;

bool startFfmpeg(int w, int h)
{
    SECURITY_ATTRIBUTES sa{sizeof sa, nullptr, TRUE};
    HANDLE readEnd = nullptr, writeEnd = nullptr;
    if (!CreatePipe(&readEnd, &writeEnd, &sa, 64 << 20)) {
        logf("ERROR ffmpeg: CreatePipe failed");
        return false;
    }
    SetHandleInformation(writeEnd, HANDLE_FLAG_INHERIT, 0);
    char cmd[4096];
    std::snprintf(cmd, sizeof cmd,
                  "\"%s\" -hide_banner -loglevel warning -y -f rawvideo -pix_fmt bgra -s %dx%d -framerate %d -i - "
                  "-vf vflip -c:v libx264 -preset %s -crf %s -pix_fmt yuv420p -movflags +faststart \"%s\"",
                  g_cfg.ffmpeg.c_str(), w, h, g_cfg.fps, g_cfg.preset.c_str(), g_cfg.crf.c_str(), g_cfg.out.c_str());
    std::string logPath = g_cfg.out + ".ffmpeg.log";
    HANDLE errLog = CreateFileA(logPath.c_str(), GENERIC_WRITE, FILE_SHARE_READ, &sa, CREATE_ALWAYS, 0, nullptr);
    STARTUPINFOA si{sizeof si};
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = readEnd;
    si.hStdOutput = errLog;
    si.hStdError = errLog;
    const BOOL ok = CreateProcessA(nullptr, cmd, nullptr, nullptr, TRUE, CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS,
                                   nullptr, nullptr, &si, &g_ffProc);
    CloseHandle(readEnd);
    if (errLog != INVALID_HANDLE_VALUE) {
        CloseHandle(errLog);
    }
    if (!ok) {
        logf("ERROR ffmpeg: CreateProcess failed (%lu): %s", GetLastError(), cmd);
        CloseHandle(writeEnd);
        return false;
    }
    g_ffIn = writeEnd;
    logf("ffmpeg pid %lu: %s", g_ffProc.dwProcessId, cmd);
    return true;
}

void stopFfmpeg()
{
    if (g_ffIn) {
        CloseHandle(g_ffIn);
        g_ffIn = nullptr;
    }
    if (g_ffProc.hProcess) {
        const DWORD w = WaitForSingleObject(g_ffProc.hProcess, 600000);
        DWORD code = 0;
        GetExitCodeProcess(g_ffProc.hProcess, &code);
        logf("ffmpeg finished (%s), exit %lu", w == WAIT_OBJECT_0 ? "ok" : "TIMEOUT", code);
        if (w != WAIT_OBJECT_0) {
            TerminateProcess(g_ffProc.hProcess, 1); // our own child
        }
        CloseHandle(g_ffProc.hProcess);
        CloseHandle(g_ffProc.hThread);
        g_ffProc = {};
    }
}

bool readBack(std::vector<unsigned char>& px, int& w, int& h)
{
    GLint vp[4] = {0, 0, 0, 0};
    glGetIntegerv(GL_VIEWPORT, vp);
    w = vp[2];
    h = vp[3];
    if (w <= 0 || h <= 0 || w > 8192 || h > 8192) {
        return false;
    }
    px.resize(static_cast<std::size_t>(w) * h * 4);
    // Errors the game (or a driver patch) left pending are not ours: drain them, so the check below sees only the read.
    for (int i = 0; i < 16 && glGetError() != GL_NO_ERROR; ++i) {
    }
    GLint packAlign = 4;
    glGetIntegerv(GL_PACK_ALIGNMENT, &packAlign);
    glPixelStorei(GL_PACK_ALIGNMENT, 4);
    glReadBuffer(GL_BACK);
    glReadPixels(vp[0], vp[1], w, h, GL_BGRA_EXT, GL_UNSIGNED_BYTE, px.data());
    glPixelStorei(GL_PACK_ALIGNMENT, packAlign);
    const GLenum err = glGetError();
    if (err != GL_NO_ERROR) {
        GLint fbo = 0;
        glGetIntegerv(0x8CA6, &fbo); // GL_FRAMEBUFFER_BINDING
        logf("readback: GL error 0x%04x (viewport %d,%d %dx%d, framebuffer %d)", err, vp[0], vp[1], w, h, fbo);
    }
    return err == GL_NO_ERROR;
}

void writeBmp(const std::string& path, const std::vector<unsigned char>& px, int w, int h)
{
    FILE* f = std::fopen(path.c_str(), "wb");
    if (!f) {
        return;
    }
    BITMAPFILEHEADER fh{};
    BITMAPINFOHEADER ih{};
    ih.biSize = sizeof ih;
    ih.biWidth = w;
    ih.biHeight = h; // bottom-up, as GL reads
    ih.biPlanes = 1;
    ih.biBitCount = 32;
    ih.biCompression = BI_RGB;
    fh.bfType = 0x4d42;
    fh.bfOffBits = sizeof fh + sizeof ih;
    fh.bfSize = fh.bfOffBits + static_cast<DWORD>(px.size());
    std::fwrite(&fh, sizeof fh, 1, f);
    std::fwrite(&ih, sizeof ih, 1, f);
    std::fwrite(px.data(), 1, px.size(), f);
    std::fclose(f);
}

// ---------------------------------------------------------------------------------------------------------------
// Display gamma: retail's brightness is a hardware gamma ramp (0x44d990: ramp[i] = pow(i / 255, g) * 255 per channel,
// SetDeviceGammaRamp), which would change the screen but not the framebuffer. Logged only, passed through unchanged:
// in our windowed runs the game never sets it (no log line, runs 8 Dec), so the readback is what the screen shows.
// ---------------------------------------------------------------------------------------------------------------
using GammaRamp_t = BOOL(WINAPI*)(HDC, LPVOID);
GammaRamp_t g_realGammaRamp = nullptr;

BOOL WINAPI hkGammaRamp(HDC dc, LPVOID ramp)
{
    if (ramp && readable(ramp, 3 * 256 * 2)) {
        const auto* r = static_cast<const WORD*>(ramp);
        logf("WARNING gamma ramp set by the game (red 64->%u 128->%u 192->%u): the screen differs from the capture",
             r[64] >> 8, r[128] >> 8, r[192] >> 8);
    }
    return g_realGammaRamp(dc, ramp);
}

void captureFrame(const char* where)
{
    if (!g_capturing || g_capturedThisFrame) {
        return;
    }
    g_capturedThisFrame = true;
    if (!g_posedThisFrame) {
        logf("ERROR capture frame %d (%s): the scene camera was not posed this frame", g_captured, where);
        g_captureFailed = true;
        return;
    }
    int w = 0, h = 0;
    if (!readBack(g_pixels, w, h)) {
        logf("ERROR capture frame %d: glReadPixels failed", g_captured);
        g_captureFailed = true;
        return;
    }
    if (!g_ffIn) {
        g_capW = w;
        g_capH = h;
        if (!startFfmpeg(w, h)) {
            g_captureFailed = true;
            return;
        }
    }
    if (w != g_capW || h != g_capH) {
        logf("ERROR capture frame %d: size changed to %dx%d", g_captured, w, h);
        g_captureFailed = true;
        return;
    }
    DWORD done = 0;
    if (!WriteFile(g_ffIn, g_pixels.data(), static_cast<DWORD>(g_pixels.size()), &done, nullptr) || done != g_pixels.size()) {
        logf("ERROR capture frame %d: pipe write failed (%lu)", g_captured, GetLastError());
        g_captureFailed = true;
        return;
    }
    if (g_captured == 0 || (g_captured + 1) % 60 == 0) {
        const CamRow& r = g_cfg.camera[g_camRow];
        logf("captured frame %d (%s, %dx%d) row %d eye %.3f %.3f %.3f target %.3f %.3f %.3f fovy %.2f", g_captured, where,
             w, h, g_camRow, r.eye[0], r.eye[1], r.eye[2], r.target[0], r.target[1], r.target[2], r.fovy);
    }
    ++g_captured;
}

void WINAPI hkPop()
{
    const std::uintptr_t ret = reinterpret_cast<std::uintptr_t>(_ReturnAddress());
    g_realPop();
    if (g_enabled && ret == kLastPopReturn && GetCurrentThreadId() == g_mainThread) {
        const bool world = g_inWorldRender;
        g_inWorldRender = false;
        if (world && g_capturing && g_cfg.capturePoint == "world" && g_worldRenders == 1) {
            captureFrame("world");
        }
    }
}

BOOL WINAPI hkSetCursorPos(int, int)
{
    return TRUE; // the game must never move the user's cursor
}

// ---------------------------------------------------------------------------------------------------------------
// Window: keep the game running unfocused, keep the user's input out, deliver synthetic clicks.
// ---------------------------------------------------------------------------------------------------------------
WNDPROC g_realWndProc = nullptr;
POINT g_synthCursor = {8, 8}; // client coordinates of the synthetic mouse

// The game's view of the cursor is the synthetic one: the user's real cursor never steers it.
BOOL WINAPI hkGetCursorInfo(PCURSORINFO info)
{
    const BOOL ok = g_realGetCursorInfo(info);
    if (ok && info && g_hwnd && g_cfg.blockUserInput) {
        POINT p = g_synthCursor;
        ClientToScreen(g_hwnd, &p);
        info->ptScreenPos = p;
    }
    return ok;
}
constexpr UINT kMsgMove = WM_APP + 0x51, kMsgDown = WM_APP + 0x52, kMsgUp = WM_APP + 0x53;

// Disarm the input's "swallow next mouse message" flag (set by the game's cursor warps) before a synthetic event.
void disarmMouseSwallow()
{
    std::uint32_t app = 0, input = 0;
    if (!readValue(kAppObject, app) || app == 0 || !readValue(app + 4, input) || input == 0) {
        return;
    }
    auto* flag = reinterpret_cast<std::uint32_t*>(input + kInputSwallow);
    std::uint32_t v = 0;
    if (writable(flag, 4) && readValue(input + kInputSwallow, v) && v != 0) {
        *flag = 0;
        logf("mouse: disarmed the input's swallow-next-message flag");
    }
}

LRESULT CALLBACK hkWndProc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == kMsgMove || m == kMsgDown || m == kMsgUp) {
        disarmMouseSwallow();
    }
    switch (m) {
    case kMsgMove:
        g_synthCursor = {static_cast<short>(LOWORD(l)), static_cast<short>(HIWORD(l))};
        return CallWindowProcA(g_realWndProc, h, WM_MOUSEMOVE, 0, l);
    case kMsgDown:
        return CallWindowProcA(g_realWndProc, h, WM_LBUTTONDOWN, MK_LBUTTON, l);
    case kMsgUp:
        return CallWindowProcA(g_realWndProc, h, WM_LBUTTONUP, 0, l);
    case WM_ACTIVATEAPP:
        if (w == FALSE) {
            return 0; // never "lose focus": the game keeps rendering in the background
        }
        break;
    case WM_ACTIVATE:
        if (LOWORD(w) == WA_INACTIVE) {
            return 0;
        }
        break;
    case WM_KILLFOCUS:
        return 0;
    default:
        break;
    }
    if (g_cfg.blockUserInput && ((m >= WM_MOUSEFIRST && m <= WM_MOUSELAST) || (m >= WM_KEYFIRST && m <= WM_KEYLAST))) {
        return 0; // the user's own mouse and keys never reach the game
    }
    return CallWindowProcA(g_realWndProc, h, m, w, l);
}

// ---------------------------------------------------------------------------------------------------------------
// Engine calls (main thread only)
// ---------------------------------------------------------------------------------------------------------------
struct ExoString {
    char* text;
    std::uint32_t size;
};

std::string currentModule()
{
    std::uint32_t block = 0, client = 0;
    if (!readValue(kBlock, block) || !readValue(block + 4, client) || client == 0) {
        return {};
    }
    std::uint32_t inner = 0;
    if (!readValue(client + 4, inner) || inner == 0) {
        return {};
    }
    using Fn = std::uint32_t(__fastcall*)(std::uint32_t self, std::uint32_t);
    const std::uint32_t module = reinterpret_cast<Fn>(kCurrentModule)(client, 0);
    if (module == 0) {
        return {};
    }
    std::uint32_t text = 0;
    if (!readValue(module + 56, text) || text == 0 || !readable(reinterpret_cast<void*>(text), 1)) {
        return {};
    }
    char name[64] = {};
    for (int i = 0; i < 63; ++i) {
        if (!readable(reinterpret_cast<void*>(text + i), 1)) {
            break;
        }
        name[i] = *reinterpret_cast<char*>(text + i);
        if (!name[i]) {
            break;
        }
    }
    return name;
}

void consoleExec(const std::string& line)
{
    using Fn = const char*(__cdecl*)(const char*);
    const char* reply = reinterpret_cast<Fn>(kConsoleExec)(line.c_str());
    logf("console '%s' -> '%s'", line.c_str(), reply && readable(reply, 1) ? reply : "");
}

void runScript(const std::string& resref)
{
    std::uint32_t holder = 0;
    if (!readValue(kScriptVmHolder, holder) || holder == 0) {
        logf("ERROR script %s: no script VM yet", resref.c_str());
        return;
    }
    char* text = static_cast<char*>(std::malloc(resref.size() + 1)); // engine strings own heap memory; leaked on purpose
    std::memcpy(text, resref.c_str(), resref.size() + 1);
    ExoString name{text, static_cast<std::uint32_t>(resref.size() + 1)};
    using Fn = int(__fastcall*)(std::uint32_t self, std::uint32_t, ExoString*, std::uint32_t object, int flag);
    // self 0x7f000000 = OBJECT_INVALID, flag 0: the ExecuteScript path for an invalid target (0x535c2c).
    const int rc = reinterpret_cast<Fn>(kRunScript)(holder, 0, &name, 0x7f000000u, 0);
    logf("script %s -> %d", resref.c_str(), rc);
}

// ---------------------------------------------------------------------------------------------------------------
// Step machine (end of each main-loop frame)
// ---------------------------------------------------------------------------------------------------------------
std::size_t g_step = 0;
std::uint64_t g_stepFrame = 0; // frames spent in the current step
int g_ingameStreak = 0;
bool g_done = false;
DWORD g_stepStartTick = 0;

void nextStep()
{
    ++g_step;
    g_stepFrame = 0;
    g_stepStartTick = g_realTick();
    if (g_step < g_cfg.steps.size()) {
        logf("step %zu: %s", g_step, g_cfg.steps[g_step].line.c_str());
    } else {
        logf("steps done");
    }
}

void shot(const std::string& name)
{
    int w = 0, h = 0;
    if (readBack(g_pixels, w, h)) {
        const std::string path = g_cfg.shotDir + "\\" + name + ".bmp";
        writeBmp(path, g_pixels, w, h);
        logf("shot %s (%dx%d)", path.c_str(), w, h);
    }
}

void quitGame(const char* why)
{
    logf("quit: %s", why);
    g_done = true;
    *reinterpret_cast<volatile std::uint32_t*>(kQuitFlag) = 1;
}

void runSteps()
{
    if (g_done) {
        return;
    }
    if (g_step >= g_cfg.steps.size()) {
        quitGame("end of steps");
        return;
    }
    const Step& s = g_cfg.steps[g_step];
    const std::uint64_t n = g_stepFrame++;
    const auto arg = [&](std::size_t i) -> std::string { return i < s.args.size() ? s.args[i] : std::string(); };
    const auto num = [&](std::size_t i, double d) { return i < s.args.size() ? std::atof(s.args[i].c_str()) : d; };
    const DWORD elapsedMs = g_realTick() - g_stepStartTick;

    if (s.op == "wait_frames") {
        if (n >= static_cast<std::uint64_t>(num(0, 1))) nextStep();
    } else if (s.op == "wait_ms") {
        if (elapsedMs >= static_cast<DWORD>(num(0, 0))) nextStep();
    } else if (s.op == "shot") {
        shot(arg(0));
        nextStep();
    } else if (s.op == "click") {
        // move, press 150 ms later, release 150 ms after that: the menu runs at ~1000+ fps, and a click a few
        // frames (~3 ms) long was missed now and then (runs manm26ac / end_m01ab 8 Dec: no load screen)
        const LPARAM at = MAKELPARAM(static_cast<int>(num(0, 0)), static_cast<int>(num(1, 0)));
        static int phase = 0;
        if (n == 0) {
            phase = 0;
            PostMessageA(g_hwnd, kMsgMove, 0, at);
        }
        if (phase == 0 && elapsedMs >= 150) {
            phase = 1;
            PostMessageA(g_hwnd, kMsgDown, 0, at);
        }
        if (phase == 1 && elapsedMs >= 300) {
            phase = 2;
            PostMessageA(g_hwnd, kMsgUp, 0, at);
        }
        if (phase == 2 && elapsedMs >= 450) nextStep();
    } else if (s.op == "console") {
        consoleExec(s.line.substr(s.line.find(' ') + 1));
        nextStep();
    } else if (s.op == "script") {
        runScript(arg(0));
        nextStep();
    } else if (s.op == "click_until_changed") {
        // click x y and compare a 240x140 patch around the click point (taken after 300 ms of hover, so the hover
        // highlight is not a change) 1.5 s later; retry until it changed (the menu ignores clicks for a while after it
        // appears, run unk_m41aa 8 Dec), up to N tries (default 20)
        static std::vector<unsigned char> before;
        static int tries = 0;
        static int phase = 0;
        static DWORD t0 = 0;
        const LPARAM at = MAKELPARAM(static_cast<int>(num(0, 0)), static_cast<int>(num(1, 0)));
        const int cx = static_cast<int>(num(0, 0)), cy = static_cast<int>(num(1, 0));
        const auto patch = [cx, cy](std::vector<unsigned char>& out) {
            GLint vp[4] = {0, 0, 0, 0};
            glGetIntegerv(GL_VIEWPORT, vp);
            const int w = 240, h = 140;
            const int x = (std::max)(0, (std::min)(vp[2] - w, cx - w / 2));
            const int y = (std::max)(0, (std::min)(vp[3] - h, (vp[3] - 1 - cy) - h / 2)); // GL rows count from the bottom
            out.assign(static_cast<std::size_t>(w) * h * 4, 0);
            for (int i = 0; i < 16 && glGetError() != GL_NO_ERROR; ++i) {
            }
            glReadBuffer(GL_BACK);
            glReadPixels(x, y, w, h, GL_BGRA_EXT, GL_UNSIGNED_BYTE, out.data());
            glGetError();
        };
        const DWORD now = g_realTick();
        if (n == 0) {
            tries = 0;
            phase = 0;
        }
        if (phase == 0) {
            PostMessageA(g_hwnd, kMsgMove, 0, at);
            t0 = now;
            phase = 1;
            ++tries;
        } else if (phase == 1 && now - t0 >= 300) {
            patch(before);
            PostMessageA(g_hwnd, kMsgDown, 0, at);
            phase = 2;
        } else if (phase == 2 && now - t0 >= 450) {
            PostMessageA(g_hwnd, kMsgUp, 0, at);
            phase = 3;
        } else if (phase == 3 && now - t0 >= 1800) {
            std::vector<unsigned char> after;
            patch(after);
            double diff = 0;
            for (std::size_t i = 0; i < after.size() && i < before.size(); ++i) {
                diff += std::abs(static_cast<int>(after[i]) - static_cast<int>(before[i]));
            }
            diff /= static_cast<double>(after.size() ? after.size() : 1);
            if (diff > 20.0) {
                logf("click %s: screen changed (mean diff %.1f) after %d tries", arg(0).c_str(), diff, tries);
                nextStep();
            } else if (tries >= static_cast<int>(num(2, 20))) {
                logf("ERROR click_until_changed %s %s: no change after %d tries", arg(0).c_str(), arg(1).c_str(), tries);
                nextStep();
            } else {
                phase = 0; // try again
            }
        }
    } else if (s.op == "wait_menu") {
        // the main menu is up: N consecutive frames that render a scene camera (its 3D model) and no world camera
        g_ingameStreak = (g_cameraRenders > 0 && g_worldRenders == 0) ? g_ingameStreak + 1 : 0;
        if (g_ingameStreak >= static_cast<int>(num(0, 60))) {
            logf("main menu up (%d frames)", g_ingameStreak);
            g_ingameStreak = 0;
            nextStep();
        } else if (elapsedMs > static_cast<DWORD>(num(1, 120000))) {
            logf("ERROR wait_menu timed out");
            quitGame("timeout");
        }
    } else if (s.op == "wait_ingame") {
        // N consecutive main-loop frames with a scene camera render (a module is up, not the menu or a load screen)
        g_ingameStreak = g_worldRenders > 0 ? g_ingameStreak + 1 : 0;
        if (g_ingameStreak >= static_cast<int>(num(0, 30))) {
            logf("in game (%d frames), module '%s'", g_ingameStreak, currentModule().c_str());
            nextStep();
        } else if (elapsedMs > static_cast<DWORD>(num(1, 180000))) {
            logf("ERROR wait_ingame timed out");
            quitGame("timeout");
        }
    } else if (s.op == "wait_module") {
        g_ingameStreak = g_worldRenders > 0 ? g_ingameStreak + 1 : 0;
        const std::string m = g_ingameStreak > 0 ? currentModule() : std::string();
        const bool isModule = _stricmp(m.c_str(), arg(0).c_str()) == 0;
        if (!isModule) {
            g_moduleStartQpc = 0;
        } else if (g_moduleStartQpc == 0) {
            // The module's clock origin for the pre-roll: its first world frame (our engine's input script starts
            // at module time 0 and steps 1/fps from there, so `record start` after `wait N` is module time N ms).
            LARGE_INTEGER now{};
            g_realQpc(&now);
            g_moduleStartQpc = now.QuadPart;
            logf("module '%s': first world frame", m.c_str());
        }
        if (g_ingameStreak >= static_cast<int>(num(1, 30)) && isModule) {
            logf("module '%s' up", m.c_str());
            nextStep();
        } else if (elapsedMs > static_cast<DWORD>(num(2, 240000))) {
            logf("ERROR wait_module %s timed out (module '%s')", arg(0).c_str(), m.c_str());
            quitGame("timeout");
        }
    } else if (s.op == "hold_camera") {
        // pose the camera at a row (default 0) for N frames on the real clock: streaming and fades settle
        g_camOverride = true;
        g_camRow = static_cast<int>(num(1, 0));
        if (n >= static_cast<std::uint64_t>(num(0, 30))) nextStep();
    } else if (s.op == "hide_gui") {
        g_hideGui = arg(0) == "off" ? 0u : 1u;
        logf("in-game GUI %s", g_hideGui ? "hidden" : "shown");
        nextStep();
    } else if (s.op == "release_camera") {
        g_camOverride = false;
        nextStep();
    } else if (s.op == "capture") {
        // frame n of the capture: the game has stepped n times by 1/fps; row n of the camera csv
        if (n == 0) {
            // From the next frame on: the game steps 1/fps per frame from the clock's base, camera row 0. With a
            // pre-roll, capture frame 0 waits until the module's clock reaches it: the time since the module's first
            // world frame ran on the real clock, the rest is stepped on the virtual clock without capturing, so the
            // clip starts at the same module time as ours (animations timed from the module load line up).
            g_camOverride = true;
            g_captured = 0;
            g_camRow = 0;
            g_prerollLeft = 0;
            if (g_cfg.prerollMs >= 0) {
                if (g_moduleStartQpc == 0) {
                    logf("ERROR capture: the camera csv has a pre-roll but no wait_module step saw the module start");
                    g_captureFailed = true;
                } else {
                    LARGE_INTEGER now{};
                    g_realQpc(&now);
                    const double elapsedMs = static_cast<double>(now.QuadPart - g_moduleStartQpc) * 1000.0 /
                                             static_cast<double>(g_qpcFreq.QuadPart);
                    const double leftMs = g_cfg.prerollMs - elapsedMs;
                    if (leftMs < 0.0) {
                        logf("ERROR capture: %.0f ms since the module started, later than the clip's pre-roll %d ms "
                             "(shorten the waits before the capture step)", elapsedMs, g_cfg.prerollMs);
                        g_captureFailed = true;
                    } else {
                        g_prerollLeft = static_cast<int>(std::lround(leftMs * g_cfg.fps / 1000.0));
                        logf("capture: pre-roll %d ms, %.0f ms since the module started, %d virtual frames before "
                             "frame 0 (module time %.1f ms)", g_cfg.prerollMs, elapsedMs, g_prerollLeft,
                             elapsedMs + g_prerollLeft * 1000.0 / g_cfg.fps);
                    }
                }
                if (g_captureFailed) {
                    stopFfmpeg();
                    nextStep();
                    return;
                }
            }
            g_capturing = g_prerollLeft == 0;
            startVirtualClock();
            return;
        }
        if (g_prerollLeft > 0) {
            ++g_vFrames; // next frame's game time
            g_qpcCallsThisFrame = 0;
            g_capturing = --g_prerollLeft == 0; // the next frame is capture frame 0
            return;
        }
        if (g_cfg.capturePoint == "swap") {
            captureFrame("swap");
        }
        if (!g_capturedThisFrame && !g_captureFailed) {
            logf("ERROR capture frame %d: no world render this frame", g_captured);
            g_captureFailed = true;
        }
        if (g_captureFailed || g_captured >= static_cast<int>(g_cfg.camera.size())) {
            g_capturing = false;
            g_vclock = false;
            logf("capture %s: %d frames", g_captureFailed ? "FAILED" : "done", g_captured);
            stopFfmpeg();
            nextStep();
        } else {
            g_camRow = g_captured; // next frame's pose
            ++g_vFrames;           // next frame's game time
            g_qpcCallsThisFrame = 0;
        }
    } else if (s.op == "quit") {
        quitGame("quit step");
    } else {
        logf("ERROR unknown step '%s'", s.op.c_str());
        quitGame("bad step");
    }
}

// The game's swap call site. Called straight from the game, that is our return address; with another hook in the
// chain (K1 Modern Driver Compatibility takes the SwapBuffers slot after us and forwards to us, its log 8 Dec:
// "interpose swap_buffers=owned"), the game's return address sits higher up, so a bounded window of the stack is
// searched for the two known call sites.
std::uintptr_t gameSwapReturn(std::uintptr_t ret, const void* retSlot)
{
    if (ret >= 0x401000 && ret < 0x73d000) {
        return ret;
    }
    const auto base = reinterpret_cast<std::uintptr_t>(retSlot);
    static int logged = 0;
    for (std::uintptr_t i = 1; i < 2048; ++i) {
        std::uint32_t v = 0;
        if (!readValue(base + 4 * i, v)) {
            break;
        }
        if (v == kMainSwapReturn || v == kLoadSwapReturn) {
            if (logged < 2) {
                ++logged;
                logf("swap: called via 0x%08x; the game's call site 0x%08x is %u bytes up the stack", static_cast<unsigned>(ret),
                     v, static_cast<unsigned>(4 * i));
            }
            return v;
        }
    }
    if (logged < 4) {
        ++logged;
        logf("swap: called via 0x%08x, no known game call site within 8 KB of stack", static_cast<unsigned>(ret));
    }
    return ret;
}

BOOL WINAPI hkSwap(HDC dc)
{
    const std::uintptr_t ret = gameSwapReturn(reinterpret_cast<std::uintptr_t>(_ReturnAddress()), _AddressOfReturnAddress());
    if (g_enabled && g_mainThread == 0) {
        g_mainThread = GetCurrentThreadId(); // WinMain's thread presents every frame
        logf("main thread %lu", g_mainThread);
    }
    if (!g_enabled || GetCurrentThreadId() != g_mainThread) {
        return g_realSwap(dc);
    }
    if (!g_hwnd) {
        g_hwnd = WindowFromDC(dc);
        if (g_hwnd) {
            g_realWndProc = reinterpret_cast<WNDPROC>(SetWindowLongA(g_hwnd, GWL_WNDPROC, reinterpret_cast<LONG>(hkWndProc)));
            RECT rc{};
            GetClientRect(g_hwnd, &rc);
            logf("window 0x%08x client %ldx%ld, wndproc subclassed", reinterpret_cast<unsigned>(g_hwnd), rc.right, rc.bottom);
            if (!g_cfg.steps.empty()) {
                logf("step 0: %s", g_cfg.steps[0].line.c_str());
            }
            g_stepStartTick = g_realTick();
        }
    }
    if (ret == kMainSwapReturn) {
        // Capture points are inside the frame; runSteps decides what the next frame does.
        if (g_hwnd) {
            runSteps();
        }
        ++g_frame;
        g_worldRenders = 0;
        g_cameraRenders = 0;
        g_inWorldRender = false;
        g_posedThisFrame = false;
        g_capturedThisFrame = false;
    }
    return g_realSwap(dc);
}

// ---------------------------------------------------------------------------------------------------------------
// Draw diagnostics (diag_draws=1): read-only GL state checks before each glDrawElements
// ---------------------------------------------------------------------------------------------------------------
using DrawElements_t = void(WINAPI*)(GLenum, GLsizei, GLenum, const void*);
DrawElements_t g_realDrawElements = nullptr;
using ClientActiveTexture_t = void(WINAPI*)(GLenum);
using GetVertexAttribiv_t = void(WINAPI*)(GLuint, GLenum, GLint*);
using GetVertexAttribPointerv_t = void(WINAPI*)(GLuint, GLenum, void**);
ClientActiveTexture_t g_clientActiveTexture = nullptr;
GetVertexAttribiv_t g_getVertexAttribiv = nullptr;
GetVertexAttribPointerv_t g_getVertexAttribPointerv = nullptr;
bool g_diagResolved = false;
int g_diagLines = 0;
std::uint64_t g_draws = 0;

void WINAPI hkDrawElements(GLenum mode, GLsizei count, GLenum type, const void* indices)
{
    ++g_draws;
    if (g_cfg.diagDraws && g_diagLines < 60 && GetCurrentThreadId() == g_mainThread) {
        if (!g_diagResolved) {
            g_diagResolved = true;
            g_clientActiveTexture = reinterpret_cast<ClientActiveTexture_t>(wglGetProcAddress("glClientActiveTextureARB"));
            g_getVertexAttribiv = reinterpret_cast<GetVertexAttribiv_t>(wglGetProcAddress("glGetVertexAttribivARB"));
            g_getVertexAttribPointerv =
                reinterpret_cast<GetVertexAttribPointerv_t>(wglGetProcAddress("glGetVertexAttribPointervARB"));
        }
        char buf[900];
        int n = 0;
        bool bad = false;
        GLint arrayBuf = 0, elemBuf = 0;
        glGetIntegerv(0x8894, &arrayBuf); // GL_ARRAY_BUFFER_BINDING
        glGetIntegerv(0x8895, &elemBuf);  // GL_ELEMENT_ARRAY_BUFFER_BINDING
        n += std::snprintf(buf + n, sizeof buf - n, "draw %llu mode %u count %d indices %p ab %d eab %d |",
                           static_cast<unsigned long long>(g_draws), mode, count, indices, arrayBuf, elemBuf);
        if (elemBuf == 0 && reinterpret_cast<std::uintptr_t>(indices) < 0x10000) bad = true;
        struct A { GLenum cap, ptr, bind; const char* name; };
        const A arrays[] = {{0x8074, 0x808E, 0x8896, "vtx"}, {0x8075, 0x808F, 0x8897, "nrm"}, {0x8076, 0x8090, 0x8898, "col"},
                            {0x845E, 0x845D, 0x889C, "col2"}, {0x8457, 0x8456, 0x889D, "fog"}};
        for (const A& a : arrays) {
            if (glIsEnabled(a.cap)) {
                void* ptr = nullptr;
                GLint b = 0;
                glGetPointerv(a.ptr, &ptr);
                glGetIntegerv(a.bind, &b);
                n += std::snprintf(buf + n, sizeof buf - n, " %s %p/%d", a.name, ptr, b);
                if (b == 0 && reinterpret_cast<std::uintptr_t>(ptr) < 0x10000) bad = true;
            }
        }
        if (g_clientActiveTexture) {
            GLint active = 0x84C0, units = 1;
            glGetIntegerv(0x84E1, &active); // GL_CLIENT_ACTIVE_TEXTURE
            glGetIntegerv(0x84E2, &units);  // GL_MAX_TEXTURE_UNITS
            for (GLint u = 0; u < units && u < 8; ++u) {
                g_clientActiveTexture(0x84C0 + u);
                if (glIsEnabled(0x8078)) {
                    void* ptr = nullptr;
                    GLint b = 0;
                    glGetPointerv(0x8092, &ptr);
                    glGetIntegerv(0x889A, &b);
                    n += std::snprintf(buf + n, sizeof buf - n, " tc%d %p/%d", u, ptr, b);
                    if (b == 0 && reinterpret_cast<std::uintptr_t>(ptr) < 0x10000) bad = true;
                }
            }
            g_clientActiveTexture(active);
        }
        if (g_getVertexAttribiv && g_getVertexAttribPointerv) {
            for (GLuint i = 0; i < 16 && n < 800; ++i) {
                GLint on = 0, b = 0;
                g_getVertexAttribiv(i, 0x8622, &on); // GL_VERTEX_ATTRIB_ARRAY_ENABLED
                if (on) {
                    void* ptr = nullptr;
                    g_getVertexAttribPointerv(i, 0x8645, &ptr);
                    g_getVertexAttribiv(i, 0x889F, &b);
                    n += std::snprintf(buf + n, sizeof buf - n, " va%u %p/%d", i, ptr, b);
                    if (b == 0 && reinterpret_cast<std::uintptr_t>(ptr) < 0x10000) bad = true;
                }
            }
        }
        glGetError(); // the probes above leave no error for the game to see
        if (bad || g_draws <= 3) {
            ++g_diagLines;
            logf("%s%s", bad ? "SUSPECT " : "", buf);
        }
    }
    g_realDrawElements(mode, count, type, indices);
}

// ---------------------------------------------------------------------------------------------------------------
// GL_EXTENSIONS filter (hide_ext=...): retail picks its render paths from this string (0x436490, substring checks).
// ---------------------------------------------------------------------------------------------------------------
using GetString_t = const GLubyte*(WINAPI*)(GLenum);
GetString_t g_realGetString = nullptr;
std::string g_extensions;

const GLubyte* WINAPI hkGetString(GLenum name)
{
    const GLubyte* real = g_realGetString(name);
    if (name != GL_EXTENSIONS || !real) {
        if (real && (name == GL_VENDOR || name == GL_RENDERER || name == GL_VERSION)) {
            static int logged = 0;
            if (logged < 3) {
                ++logged;
                logf("gl %s: %s", name == GL_VENDOR ? "vendor" : name == GL_RENDERER ? "renderer" : "version",
                     reinterpret_cast<const char*>(real));
            }
        }
        return real;
    }
    if (g_extensions.empty()) {
        const std::vector<std::string> all = split(reinterpret_cast<const char*>(real));
        std::string kept, hidden, wanted;
        for (const std::string& e : all) {
            bool hide = false;
            for (const std::string& h : g_cfg.hideExt) {
                hide = hide || e == h;
            }
            (hide ? hidden : kept) += e + " ";
            for (const char* w : {"GL_EXT_compiled_vertex_array", "GL_ATI_fragment_shader", "GL_ATI_pn_triangles",
                                  "GL_NV_register_combiners", "GL_NV_vertex_program", "GL_ARB_vertex_program",
                                  "GL_ARB_vertex_buffer_object", "GL_EXT_texture_cube_map", "GL_NV_texture_shader",
                                  "GL_NV_vertex_array_range", "GL_EXT_stencil_two_side", "GL_ARB_depth_texture"}) {
                if (e == w) wanted += e + " ";
            }
        }
        g_extensions = kept;
        logf("gl extensions: %zu advertised; of those retail looks for: %s", all.size(), wanted.c_str());
        logf("gl extensions hidden from retail: %s", hidden.empty() ? "(none)" : hidden.c_str());
    }
    return reinterpret_cast<const GLubyte*>(g_extensions.c_str());
}

// ---------------------------------------------------------------------------------------------------------------
// Display mode validator (in memory only; the exe on disk is never changed)
// ---------------------------------------------------------------------------------------------------------------
// Same answers as 0x5f0c60 for every shipped mode, plus the configured one. The window/renderer setup that follows
// (0x5f1830 -> EnumDisplaySettingsA lookup, 0x403800) takes any size the desktop lists. The GUI constructors that
// pick resources by size fall back to their 800x600/640x480 assets for widths they do not know (tooltip 0x6277c0
// -> "tooltip6X4", HUD 0x68c100 -> "mipc28x6"), so a 1920-wide screen gets the default-size GUI.
int __stdcall validMode(int w, int h)
{
    if ((w == 800 && h == 600) || (w == 1024 && h == 768) || (w == 1280 && (h == 960 || h == 1024)) || (w == 1600 && h == 1200)) {
        return 1;
    }
    return (w == g_cfg.modeW && h == g_cfg.modeH) ? 1 : 0;
}

// The caller 0x5f0ce0 relies on the original clobbering only EAX: it loads ECX (its this) and EDX (the height
// pointer) before `call 0x5f0c60` and uses both after it (0x5f0fb8 `mov [edx], 258h`, 0x5f0fd4 `mov eax, [ecx+4C0h]`).
// A plain C replacement clobbered ECX and faulted at 0x5f0fd4 reading 0xc40 (retailcap log, 8 Dec), so the stub
// keeps ECX and EDX.
__declspec(naked) void validModeStub()
{
    __asm {
        push ecx
        push edx
        push dword ptr [esp + 16] // h
        push dword ptr [esp + 16] // w
        call validMode            // stdcall, pops both
        pop edx
        pop ecx
        ret 8
    }
}

// In-game GUI: the call at kInGameGuiCall goes through this stub; while g_hideGui is set the GUI is not rendered
// (HUD, popups, floating names and feedback, cursor), otherwise the original runs. thiscall, one float arg, retn 4.
std::uintptr_t g_guiRender = kGuiRender;
__declspec(naked) void guiRenderStub()
{
    __asm {
        cmp dword ptr [g_hideGui], 0
        jne skip
        jmp dword ptr [g_guiRender]
    skip:
        ret 4
    }
}

bool redirectInGameGui()
{
    unsigned char call[5] = {0xe8};
    const std::int32_t rel = static_cast<std::int32_t>(reinterpret_cast<std::uintptr_t>(guiRenderStub) - (kInGameGuiCall + 5));
    std::memcpy(call + 1, &rel, 4);
    DWORD old = 0;
    if (!VirtualProtect(reinterpret_cast<void*>(kInGameGuiCall), 5, PAGE_EXECUTE_READWRITE, &old)) {
        logf("ERROR ingame_gui: VirtualProtect failed");
        return false;
    }
    std::memcpy(reinterpret_cast<void*>(kInGameGuiCall), call, 5);
    VirtualProtect(reinterpret_cast<void*>(kInGameGuiCall), 5, old, &old);
    FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<void*>(kInGameGuiCall), 5);
    logf("in-game GUI render call 0x%08x redirected (hide_gui step toggles it)", static_cast<unsigned>(kInGameGuiCall));
    return true;
}

bool replaceValidator()
{
    // jmp rel32 over the first 5 bytes; the whole function is replaced, so no trampoline is needed. Written while
    // the main thread is still suspended (DllMain from the launcher's remote thread), before anything calls it.
    unsigned char jmp[5] = {0xe9};
    const std::int32_t rel = static_cast<std::int32_t>(reinterpret_cast<std::uintptr_t>(validModeStub) - (kValidMode + 5));
    std::memcpy(jmp + 1, &rel, 4);
    DWORD old = 0;
    if (!VirtualProtect(reinterpret_cast<void*>(kValidMode), 5, PAGE_EXECUTE_READWRITE, &old)) {
        logf("ERROR valid_mode: VirtualProtect failed");
        return false;
    }
    std::memcpy(reinterpret_cast<void*>(kValidMode), jmp, 5);
    VirtualProtect(reinterpret_cast<void*>(kValidMode), 5, old, &old);
    FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<void*>(kValidMode), 5);
    logf("valid_mode 0x%08x replaced: shipped modes + %dx%d", static_cast<unsigned>(kValidMode), g_cfg.modeW, g_cfg.modeH);
    return true;
}

// ---------------------------------------------------------------------------------------------------------------
// Crash report: log the first access violation in the game (registers and return addresses), never handle it.
// ---------------------------------------------------------------------------------------------------------------
LONG CALLBACK crashLogger(EXCEPTION_POINTERS* e)
{
    static volatile LONG once = 0;
    if (!e || !e->ExceptionRecord || e->ExceptionRecord->ExceptionCode != EXCEPTION_ACCESS_VIOLATION ||
        InterlockedExchange(&once, 1) != 0) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    const CONTEXT* c = e->ContextRecord;
    HMODULE mod = nullptr;
    char modName[MAX_PATH] = "?";
    if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           reinterpret_cast<LPCSTR>(static_cast<std::uintptr_t>(c->Eip)), &mod) && mod) {
        GetModuleFileNameA(mod, modName, MAX_PATH);
    }
    logf("CRASH in %s (base 0x%08x, offset 0x%08lx)", modName, static_cast<unsigned>(reinterpret_cast<std::uintptr_t>(mod)),
         c->Eip - static_cast<DWORD>(reinterpret_cast<std::uintptr_t>(mod)));
    logf("CRASH access violation at eip 0x%08lx (%s 0x%08lx) eax %08lx ebx %08lx ecx %08lx edx %08lx esi %08lx edi %08lx "
         "ebp %08lx esp %08lx", c->Eip, e->ExceptionRecord->ExceptionInformation[0] ? "write" : "read",
         static_cast<unsigned long>(e->ExceptionRecord->ExceptionInformation[1]), c->Eax, c->Ebx, c->Ecx, c->Edx, c->Esi,
         c->Edi, c->Ebp, c->Esp);
    char line[1024];
    int n = 0;
    for (DWORD i = 0; i < 8192 && n < 900; ++i) {
        std::uint32_t v = 0;
        if (!readValue(c->Esp + 4 * i, v)) {
            break;
        }
        if (v >= 0x401000 && v < 0x73d000) {
            n += std::snprintf(line + n, sizeof line - n, " +%04lx:%08x", 4 * i, v);
        }
    }
    line[sizeof line - 1] = 0;
    logf("CRASH stack code addresses:%s", line);
    return EXCEPTION_CONTINUE_SEARCH;
}

// ---------------------------------------------------------------------------------------------------------------
// Watchdog: when the main thread finishes no frame for 5 s, log where it is (suspend, read context and stack, resume).
// Read-only; once per stall. Also logs exceptions other than access violations (first 8), which crashLogger skips.
// ---------------------------------------------------------------------------------------------------------------
void logThreadStack(const char* tag, HANDLE th)
{
    if (SuspendThread(th) == static_cast<DWORD>(-1)) {
        logf("%s: SuspendThread failed %lu", tag, GetLastError());
        return;
    }
    CONTEXT c{};
    c.ContextFlags = CONTEXT_CONTROL | CONTEXT_INTEGER;
    if (GetThreadContext(th, &c)) {
        HMODULE mod = nullptr;
        char modName[MAX_PATH] = "?";
        if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                               reinterpret_cast<LPCSTR>(static_cast<std::uintptr_t>(c.Eip)), &mod) && mod) {
            GetModuleFileNameA(mod, modName, MAX_PATH);
        }
        char line[1024];
        int n = 0;
        for (DWORD i = 0; i < 8192 && n < 900; ++i) {
            std::uint32_t v = 0;
            if (!readValue(c.Esp + 4 * i, v)) {
                break;
            }
            if (v >= 0x401000 && v < 0x73d000) {
                n += std::snprintf(line + n, sizeof line - n, " +%04lx:%08x", 4 * i, v);
            }
        }
        line[sizeof line - 1] = 0;
        logf("%s: main thread eip 0x%08lx in %s (+0x%08lx) esp %08lx; stack code addresses:%s", tag, c.Eip, modName,
             c.Eip - static_cast<DWORD>(reinterpret_cast<std::uintptr_t>(mod)), c.Esp, line);
    }
    ResumeThread(th);
}

DWORD WINAPI watchdog(LPVOID)
{
    std::uint64_t last = ~0ull; // the first look at a running main thread starts the clock
    DWORD since = GetTickCount();
    bool reported = false;
    for (;;) {
        Sleep(500);
        const DWORD tid = g_mainThread;
        if (tid == 0) {
            continue;
        }
        const std::uint64_t f = g_frame;
        if (f != last) {
            if (reported) {
                logf("watchdog: frames run again (frame %llu after %lu ms)", static_cast<unsigned long long>(f),
                     GetTickCount() - since);
            }
            last = f;
            since = GetTickCount();
            reported = false;
            continue;
        }
        if (!reported && GetTickCount() - since > 5000) {
            reported = true;
            HANDLE th = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, FALSE, tid);
            if (th) {
                logf("watchdog: no frame for %lu ms (frame %llu, quit %s)", GetTickCount() - since,
                     static_cast<unsigned long long>(f), g_done ? "requested" : "not requested");
                logThreadStack("watchdog", th);
                CloseHandle(th);
            }
        }
    }
}

LONG CALLBACK exceptionLogger(EXCEPTION_POINTERS* e)
{
    static volatile LONG count = 0;
    if (!e || !e->ExceptionRecord) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    const DWORD code = e->ExceptionRecord->ExceptionCode;
    // skip AVs (crashLogger), C++ throws, debug strings, thread naming
    if (code == EXCEPTION_ACCESS_VIOLATION || code == 0xE06D7363 || code == 0x40010006 || code == 0x4001000A ||
        code == 0x406D1388) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    if (InterlockedIncrement(&count) <= 8) {
        logf("EXCEPTION 0x%08lx at 0x%08lx (thread %lu)", code,
             static_cast<unsigned long>(reinterpret_cast<std::uintptr_t>(e->ExceptionRecord->ExceptionAddress)),
             GetCurrentThreadId());
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

// ---------------------------------------------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------------------------------------------
void install()
{
    char cfgPath[MAX_PATH] = {};
    if (!GetEnvironmentVariableA("RETAILCAP_CFG", cfgPath, MAX_PATH)) {
        return; // not launched by retailcap_launch: stay inert
    }
    char logPath[MAX_PATH] = {};
    std::snprintf(logPath, sizeof logPath, "%s.log", cfgPath);
    g_log = std::fopen(logPath, "w");
    logf("retailcap loaded into pid %lu", GetCurrentProcessId());
    QueryPerformanceFrequency(&g_qpcFreq);
    AddVectoredExceptionHandler(0, crashLogger);
    AddVectoredExceptionHandler(0, exceptionLogger);
    if (HANDLE w = CreateThread(nullptr, 0, watchdog, nullptr, 0, nullptr)) {
        CloseHandle(w);
    }
    if (!selfTest()) {
        return;
    }
    if (!parseConfig(cfgPath)) {
        logf("ERROR config invalid; mod disabled");
        return;
    }
    bool ok = true;
    if (g_cfg.modeW > 0) {
        ok = replaceValidator() && ok;
    }
    ok = redirectInGameGui() && ok;
    ok = patchIat(kIatSwap, reinterpret_cast<void*>(hkSwap), reinterpret_cast<void**>(&g_realSwap)) && ok;
    ok = patchIat(kIatQpc, reinterpret_cast<void*>(hkQpc), reinterpret_cast<void**>(&g_realQpc)) && ok;
    ok = patchIat(kIatTick, reinterpret_cast<void*>(hkTick), reinterpret_cast<void**>(&g_realTick)) && ok;
    ok = patchIat(kIatPersp, reinterpret_cast<void*>(hkPerspectiveStub), reinterpret_cast<void**>(&g_realPersp)) && ok;
    ok = patchIat(kIatPop, reinterpret_cast<void*>(hkPop), reinterpret_cast<void**>(&g_realPop)) && ok;
    ok = patchIat(kIatSetCursor, reinterpret_cast<void*>(hkSetCursorPos), reinterpret_cast<void**>(&g_realSetCursorPos)) && ok;
    ok = patchIat(kIatGetString, reinterpret_cast<void*>(hkGetString), reinterpret_cast<void**>(&g_realGetString)) && ok;
    ok = patchIat(kIatGammaRamp, reinterpret_cast<void*>(hkGammaRamp), reinterpret_cast<void**>(&g_realGammaRamp)) && ok;
    ok = patchIat(kIatDrawElements, reinterpret_cast<void*>(hkDrawElements), reinterpret_cast<void**>(&g_realDrawElements)) && ok;
    ok = patchIat(kIatCursorInfo, reinterpret_cast<void*>(hkGetCursorInfo), reinterpret_cast<void**>(&g_realGetCursorInfo)) && ok;
    if (!ok) {
        logf("ERROR hooks incomplete; mod stays disabled (installed hooks pass through)");
        return;
    }
    g_enabled = true;
    logf("retailcap enabled");
}

} // namespace

// The launcher loads this DLL from a remote thread while the main thread is still suspended; process initialisation
// (which binds swkotor.exe's imports) has run by then, and patchIat verifies each slot is bound before writing it.
BOOL WINAPI DllMain(HINSTANCE, DWORD reason, LPVOID)
{
    if (reason == DLL_PROCESS_ATTACH) {
        install();
    }
    return TRUE;
}
