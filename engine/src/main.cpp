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
// After windows.h; only the declarations are used (MiniDumpWriteDump is loaded at run time, no dbghelp.lib).
#include <dbghelp.h>

#include <cstdio>
#include <cwchar>

namespace {

// Crash dumps: an access violation (or any other unhandled exception) in our code or a driver / runtime DLL
// writes kotor_engine_<pid>.dmp, with the faulting thread's stack and every thread's, before the process ends.
// The directory is KOTOR_CRASH_DUMP_DIR when set, else the executable's.
// - MINIDUMP_EXCEPTION_INFORMATION comes from dbghelp.h: it is 4-byte packed (a naturally aligned copy puts
//   the pointer at offset 8 instead of 4, and MiniDumpWriteDump fails with an empty file).
// - The dump is written by a thread of its own (dbghelp's advice: the crashing thread's stack may be corrupt or
//   nearly exhausted, and it must not walk itself); the crashing thread waits for it.
// - dbghelp.dll is loaded at start, not inside the crash (the loader lock may be held by the faulting thread).
// MiniDumpWithIndirectlyReferencedMemory | WithThreadInfo | WithUnloadedModules | WithHandleData: enough for a
// stack through amdvlk64.dll and the FSR runtimes.
using PfnMiniDumpWriteDump = BOOL(WINAPI*)(HANDLE, DWORD, HANDLE, MINIDUMP_TYPE, PMINIDUMP_EXCEPTION_INFORMATION,
                                           PMINIDUMP_USER_STREAM_INFORMATION, PMINIDUMP_CALLBACK_INFORMATION);

wchar_t gDumpPath[MAX_PATH * 2] = {};
PfnMiniDumpWriteDump gWriteDump = nullptr;

struct DumpJob {
    EXCEPTION_POINTERS* info = nullptr;
    DWORD threadId = 0;
    BOOL written = FALSE;
    DWORD error = 0;
};

DWORD WINAPI dumpThread(LPVOID raw)
{
    auto* job = static_cast<DumpJob*>(raw);
    const HANDLE file = CreateFileW(gDumpPath, GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) {
        job->error = GetLastError();
        return 0;
    }
    MINIDUMP_EXCEPTION_INFORMATION exception{};
    exception.ThreadId = job->threadId;
    exception.ExceptionPointers = job->info;
    exception.ClientPointers = FALSE;
    const auto type = static_cast<MINIDUMP_TYPE>(MiniDumpWithIndirectlyReferencedMemory | MiniDumpWithThreadInfo
                                                 | MiniDumpWithUnloadedModules | MiniDumpWithHandleData);
    job->written = gWriteDump(GetCurrentProcess(), GetCurrentProcessId(), file, type,
                              job->info != nullptr ? &exception : nullptr, nullptr, nullptr);
    if (!job->written) {
        job->error = GetLastError();
    }
    CloseHandle(file);
    return 0;
}

LONG WINAPI writeCrashDump(EXCEPTION_POINTERS* info)
{
    static volatile LONG entered = 0;
    if (InterlockedExchange(&entered, 1) != 0) {
        return EXCEPTION_CONTINUE_SEARCH; // a second thread crashing meanwhile: the first one writes
    }
    DumpJob job;
    job.info = info;
    job.threadId = GetCurrentThreadId();
    if (gWriteDump != nullptr) {
        const HANDLE thread = CreateThread(nullptr, 0, dumpThread, &job, 0, nullptr);
        if (thread != nullptr) {
            WaitForSingleObject(thread, 60000);
            CloseHandle(thread);
        } else {
            job.error = GetLastError();
        }
    }
    const BOOL written = job.written;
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
    if (!written) {
        std::fwprintf(stderr, L"[ERROR] crash: minidump error %lu%ls\n", static_cast<unsigned long>(job.error),
                      gWriteDump == nullptr ? L" (dbghelp.dll MiniDumpWriteDump unavailable)" : L"");
    }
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
    if (HMODULE dbghelp = LoadLibraryW(L"dbghelp.dll"); dbghelp != nullptr) {
        gWriteDump = reinterpret_cast<PfnMiniDumpWriteDump>(
            reinterpret_cast<void*>(GetProcAddress(dbghelp, "MiniDumpWriteDump")));
    }
    SetUnhandledExceptionFilter(writeCrashDump);
}

} // namespace
#endif

int main(int argc, char** argv)
{
#ifdef _WIN32
    installCrashDump();
    if (GetEnvironmentVariableW(L"KOTOR_DEBUG_CRASH_TEST", nullptr, 0) != 0) {
        // Test hook for the dump writer: an access violation right here.
        *static_cast<volatile int*>(nullptr) = 0;
    }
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
