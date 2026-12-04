#include "app/Application.h"
#include "app/Args.h"
#include "core/Log.h"

#include "imgui.h"

#include <SDL3/SDL.h>
#include <SDL3/SDL_main.h>

#include <iostream>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <cstdio>
#include <cwchar>

namespace {

// Crash dumps: an access violation (or any other unhandled exception) in our code or a driver / runtime DLL
// writes kotor_engine_<pid>.dmp, with the faulting thread's stack and every thread's, before the process ends.
// The directory is KOTOR_CRASH_DUMP_DIR when set, else the executable's. dbghelp.dll is loaded only then.
// MiniDumpWithIndirectlyReferencedMemory | MiniDumpWithThreadInfo | MiniDumpWithUnloadedModules
// | MiniDumpWithHandleData: enough for a stack through amdvlk64.dll and the FSR runtimes.
struct DumpException {
    DWORD threadId;
    EXCEPTION_POINTERS* exceptionPointers;
    BOOL clientPointers;
};
using PfnMiniDumpWriteDump = BOOL(WINAPI*)(HANDLE, DWORD, HANDLE, int, const DumpException*, const void*, const void*);

wchar_t gDumpPath[MAX_PATH * 2] = {};

LONG WINAPI writeCrashDump(EXCEPTION_POINTERS* info)
{
    static volatile LONG entered = 0;
    if (InterlockedExchange(&entered, 1) != 0) {
        return EXCEPTION_CONTINUE_SEARCH; // a second thread crashing meanwhile: the first one writes
    }
    HMODULE dbghelp = LoadLibraryW(L"dbghelp.dll");
    auto write = dbghelp != nullptr
        ? reinterpret_cast<PfnMiniDumpWriteDump>(reinterpret_cast<void*>(GetProcAddress(dbghelp, "MiniDumpWriteDump")))
        : nullptr;
    const HANDLE file = write != nullptr
        ? CreateFileW(gDumpPath, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr)
        : INVALID_HANDLE_VALUE;
    BOOL written = FALSE;
    if (file != INVALID_HANDLE_VALUE) {
        DumpException exception{GetCurrentThreadId(), info, FALSE};
        constexpr int kType = 0x00000040 /* IndirectlyReferencedMemory */ | 0x00001000 /* ThreadInfo */
            | 0x00000020 /* UnloadedModules */ | 0x00000004 /* HandleData */;
        written = write(GetCurrentProcess(), GetCurrentProcessId(), file, kType, &exception, nullptr, nullptr);
        CloseHandle(file);
    }
    const ULONG_PTR address = info != nullptr && info->ExceptionRecord != nullptr
        ? reinterpret_cast<ULONG_PTR>(info->ExceptionRecord->ExceptionAddress) : 0u;
    const DWORD code = info != nullptr && info->ExceptionRecord != nullptr ? info->ExceptionRecord->ExceptionCode : 0u;
    HMODULE module = nullptr;
    wchar_t moduleName[MAX_PATH] = L"?";
    if (address != 0u
        && GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                              reinterpret_cast<LPCWSTR>(address), &module)) {
        GetModuleFileNameW(module, moduleName, MAX_PATH);
    }
    std::fwprintf(stderr, L"[ERROR] crash: exception 0x%08lx at %ls+0x%llx; minidump %ls%ls\n",
                  static_cast<unsigned long>(code), moduleName,
                  static_cast<unsigned long long>(address - reinterpret_cast<ULONG_PTR>(module)), gDumpPath,
                  written ? L"" : L" (not written)");
    std::fflush(stderr);
    std::fflush(stdout);
    return EXCEPTION_CONTINUE_SEARCH; // then Windows Error Reporting as before
}

void installCrashDump()
{
    wchar_t directory[MAX_PATH] = {};
    const DWORD fromEnv = GetEnvironmentVariableW(L"KOTOR_CRASH_DUMP_DIR", directory, MAX_PATH);
    if (fromEnv == 0 || fromEnv >= MAX_PATH) {
        const DWORD length = GetModuleFileNameW(nullptr, directory, MAX_PATH);
        if (length == 0 || length >= MAX_PATH) {
            return;
        }
        wchar_t* slash = std::wcsrchr(directory, L'\\');
        if (slash == nullptr) {
            return;
        }
        *slash = 0;
    }
    std::swprintf(gDumpPath, sizeof(gDumpPath) / sizeof(gDumpPath[0]), L"%ls\\kotor_engine_%lu.dmp", directory,
                  static_cast<unsigned long>(GetCurrentProcessId()));
    SetUnhandledExceptionFilter(writeCrashDump);
}

} // namespace
#endif

int main(int argc, char** argv)
{
#ifdef _WIN32
    installCrashDump();
#endif
    const ke::ParseResult parsed = ke::parseArguments(argc, argv);

    switch (parsed.action) {
    case ke::ParseAction::Help:
        ke::printUsage();
        return 0;
    case ke::ParseAction::Version:
        std::cout << "kotor_engine 0.1.0 (scaffold)\n"
                  << "SDL " << SDL_MAJOR_VERSION << "." << SDL_MINOR_VERSION << "."
                  << SDL_MICRO_VERSION << "\n"
                  << "Dear ImGui " << IMGUI_VERSION << "\n";
        return 0;
    case ke::ParseAction::Error:
        ke::logError(parsed.error);
        ke::printUsage();
        return 2;
    case ke::ParseAction::Run:
        break;
    }

    return ke::runApplication(parsed.options);
}
