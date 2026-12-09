// retailcap_launch.exe - starts a PRIVATE COPY of retail swkotor.exe with retailcap.dll injected, without changing
// any file of the game. 32-bit, like the game, so LoadLibraryA has the same address in both processes.
//
//   retailcap_launch.exe <game dir> <retailcap.dll> <config file> [timeout seconds]
//
// The game is created suspended; a remote thread runs LoadLibraryA(dll) (the first thread to run initialises the
// process, so swkotor.exe's imports are bound before the DLL's DllMain patches them); then the main thread resumes.
// The DLL reads RETAILCAP_CFG from the environment this launcher passes. The launcher waits for the game to exit and
// terminates it (only this process, which it created) after the timeout. Exit code: the game's, or 3 on a timeout.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

int main(int argc, char** argv)
{
    if (argc < 4) {
        std::fprintf(stderr, "usage: %s <game dir> <retailcap.dll> <config> [timeout seconds]\n", argv[0]);
        return 2;
    }
    const std::string dir = argv[1];
    char dll[MAX_PATH] = {};
    GetFullPathNameA(argv[2], MAX_PATH, dll, nullptr);
    char cfg[MAX_PATH] = {};
    GetFullPathNameA(argv[3], MAX_PATH, cfg, nullptr);
    const DWORD timeoutMs = argc > 4 ? static_cast<DWORD>(std::atoi(argv[4])) * 1000u : 900000u;

    // Refuse the Steam library: the copy is private, the original is read-only.
    std::string lower = dir;
    for (char& c : lower) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    if (lower.find("steamlibrary") != std::string::npos || lower.find("steamapps") != std::string::npos) {
        std::fprintf(stderr, "refusing to run the game inside a Steam library: %s\n", dir.c_str());
        return 2;
    }
    const std::string exe = dir + "\\swkotor.exe";
    if (GetFileAttributesA(exe.c_str()) == INVALID_FILE_ATTRIBUTES || GetFileAttributesA(dll) == INVALID_FILE_ATTRIBUTES) {
        std::fprintf(stderr, "missing %s or %s\n", exe.c_str(), dll);
        return 2;
    }
    SetEnvironmentVariableA("RETAILCAP_CFG", cfg);

    STARTUPINFOA si{sizeof si};
    si.dwFlags = STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_SHOWNOACTIVATE; // do not take the user's focus
    PROCESS_INFORMATION pi{};
    std::string cmd = "\"" + exe + "\"";
    if (!CreateProcessA(exe.c_str(), cmd.data(), nullptr, nullptr, FALSE, CREATE_SUSPENDED, nullptr, dir.c_str(), &si, &pi)) {
        std::fprintf(stderr, "CreateProcess failed: %lu\n", GetLastError());
        return 2;
    }
    std::printf("game pid %lu (suspended)\n", pi.dwProcessId);
    std::fflush(stdout);

    const auto fail = [&](const char* what) {
        std::fprintf(stderr, "%s failed: %lu; terminating our game process %lu\n", what, GetLastError(), pi.dwProcessId);
        TerminateProcess(pi.hProcess, 1);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        return 2;
    };
    const SIZE_T len = std::strlen(dll) + 1;
    void* remote = VirtualAllocEx(pi.hProcess, nullptr, len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!remote || !WriteProcessMemory(pi.hProcess, remote, dll, len, nullptr)) {
        return fail("writing the DLL path");
    }
    auto* loadLibrary = reinterpret_cast<LPTHREAD_START_ROUTINE>(GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryA"));
    HANDLE t = CreateRemoteThread(pi.hProcess, nullptr, 0, loadLibrary, remote, 0, nullptr);
    if (!t) {
        return fail("CreateRemoteThread");
    }
    if (WaitForSingleObject(t, 60000) != WAIT_OBJECT_0) {
        CloseHandle(t);
        return fail("waiting for LoadLibraryA");
    }
    DWORD module = 0;
    GetExitCodeThread(t, &module);
    CloseHandle(t);
    VirtualFreeEx(pi.hProcess, remote, 0, MEM_RELEASE);
    if (module == 0) {
        SetLastError(0);
        return fail("LoadLibraryA in the game");
    }
    std::printf("retailcap.dll at 0x%08lx; resuming\n", module);
    std::fflush(stdout);
    ResumeThread(pi.hThread);

    const DWORD w = WaitForSingleObject(pi.hProcess, timeoutMs);
    DWORD code = 0;
    if (w != WAIT_OBJECT_0) {
        std::fprintf(stderr, "timeout after %lu s: terminating our game process %lu\n", timeoutMs / 1000, pi.dwProcessId);
        TerminateProcess(pi.hProcess, 3);
        WaitForSingleObject(pi.hProcess, 30000);
        code = 3;
    } else {
        GetExitCodeProcess(pi.hProcess, &code);
    }
    std::printf("game exit %lu\n", code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return static_cast<int>(code == 0 ? 0 : (w != WAIT_OBJECT_0 ? 3 : 1));
}
