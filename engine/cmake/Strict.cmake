# Strict build checks for first-party code (kotor_engine_options carries them to every engine target; third-party
# targets never link it). All are off in the everyday presets; the strict, analyze, sanitizer and tidy presets turn
# them on. See docs/BUILD.md, "Strict builds".
#
#   KOTOR_STRICT          the strictest warning set of the compiler in use (MSVC /W4 /sdl /Zc:preprocessor;
#                         GCC/Clang -Wconversion -Wsign-conversion -Wold-style-cast ... ), errors with
#                         KOTOR_ENGINE_WARNINGS_AS_ERRORS
#   KOTOR_MSVC_ANALYZE    MSVC /analyze with the native rules plus a curated C++ Core Check set
#                         (cmake/kotor-analyze.ruleset); findings are warnings, never errors
#   KOTOR_SANITIZE        sanitizers, a ;-list: address;undefined (GCC/Clang), address (MSVC)
#   KOTOR_CLANG_TIDY      run clang-tidy (.clang-tidy at the repo's engine root) beside every first-party compile

option(KOTOR_STRICT "Strictest compiler warnings for first-party code" OFF)
option(KOTOR_MSVC_ANALYZE "MSVC /analyze with the curated rule set (warnings only)" OFF)
set(KOTOR_SANITIZE "" CACHE STRING "Sanitizers for first-party code: address;undefined (GCC/Clang) or address (MSVC)")
option(KOTOR_CLANG_TIDY "Run clang-tidy beside every first-party compile" OFF)

if(KOTOR_STRICT)
    if(MSVC)
        # /sdl: SDL checks (C4996 & co as errors, /GS+ guards, pointer members of new'd classes zeroed first).
        target_compile_options(kotor_engine_options INTERFACE
            /W4 /permissive- /Zc:__cplusplus /Zc:preprocessor /sdl)
    else()
        target_compile_options(kotor_engine_options INTERFACE
            -Wall -Wextra -Wpedantic -Wshadow -Wconversion -Wsign-conversion -Wnull-dereference
            -Wdouble-promotion -Wformat=2 -Wimplicit-fallthrough
            $<$<COMPILE_LANGUAGE:CXX>:-Wold-style-cast>)
        if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
            target_compile_options(kotor_engine_options INTERFACE
                -Wduplicated-cond -Wlogical-op $<$<COMPILE_LANGUAGE:CXX>:-Wuseless-cast>)
        else()
            # Clang stops a unit at 20 errors; with -Werror that hides the rest of the unit's warnings.
            target_compile_options(kotor_engine_options INTERFACE -ferror-limit=0)
        endif()
    endif()
endif()

if(KOTOR_MSVC_ANALYZE AND MSVC)
    # The VS rule-set folder resolves the Include lines of the curated rule set.
    # cl.exe is <VS>/VC/Tools/MSVC/<version>/bin/Host<arch>/<arch>/cl.exe.
    get_filename_component(_kotor_cl_dir "${CMAKE_CXX_COMPILER}" DIRECTORY)
    set(_kotor_rule_dir "${_kotor_cl_dir}/../../../../../../../Team Tools/Static Analysis Tools/Rule Sets")
    get_filename_component(_kotor_rule_dir "${_kotor_rule_dir}" ABSOLUTE)
    if(NOT EXISTS "${_kotor_rule_dir}/NativeRecommendedRules.ruleset")
        message(FATAL_ERROR "KOTOR_MSVC_ANALYZE: no VS rule sets at ${_kotor_rule_dir}")
    endif()
    target_compile_options(kotor_engine_options INTERFACE
        /external:anglebrackets /external:W0 /analyze /analyze:WX- /analyze:external- /analyze:plugin EspXEngine.dll
        "/analyze:rulesetdirectory${_kotor_rule_dir}"
        "/analyze:ruleset${CMAKE_CURRENT_SOURCE_DIR}/cmake/kotor-analyze.ruleset")
endif()

if(KOTOR_SANITIZE)
    if(MSVC)
        if(NOT KOTOR_SANITIZE STREQUAL "address")
            message(FATAL_ERROR "KOTOR_SANITIZE: MSVC supports only 'address'")
        endif()
        # ASan cannot share a binary with incremental linking or /RTC; RelWithDebInfo has neither in cl, the link
        # flag is overridden here.
        target_compile_options(kotor_engine_options INTERFACE /fsanitize=address)
        target_link_options(kotor_engine_options INTERFACE /INCREMENTAL:NO)
    else()
        list(JOIN KOTOR_SANITIZE "," _kotor_san)
        target_compile_options(kotor_engine_options INTERFACE -fsanitize=${_kotor_san} -fno-omit-frame-pointer)
        target_link_options(kotor_engine_options INTERFACE -fsanitize=${_kotor_san})
        if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU" AND "undefined" IN_LIST KOTOR_SANITIZE)
            # GCC's UBSan also checks float-cast overflow only when asked.
            target_compile_options(kotor_engine_options INTERFACE -fsanitize=float-cast-overflow)
            target_link_options(kotor_engine_options INTERFACE -fsanitize=float-cast-overflow)
        endif()
    endif()
    # Runtime options for every registered test (kotor_sanitize_tests() at the end of CMakeLists.txt). MSVC's ASan
    # has no leak checker and refuses detect_leaks.
    if(MSVC)
        set(_kotor_san_env "ASAN_OPTIONS=detect_stack_use_after_return=1:strict_init_order=1:check_initialization_order=1:halt_on_error=1:windows_hook_rtl_allocators=true")
    else()
        set(_kotor_san_env "ASAN_OPTIONS=detect_leaks=1:detect_stack_use_after_return=1:strict_init_order=1:check_initialization_order=1:abort_on_error=0:halt_on_error=1;UBSAN_OPTIONS=print_stacktrace=1:halt_on_error=1;LSAN_OPTIONS=suppressions=${CMAKE_CURRENT_SOURCE_DIR}/cmake/lsan.supp")
    endif()
    set(KOTOR_SANITIZER_ENV "${_kotor_san_env}" CACHE STRING "Environment appended to every test in a sanitizer build")
endif()

if(KOTOR_CLANG_TIDY)
    find_program(KOTOR_CLANG_TIDY_EXE NAMES clang-tidy-18 clang-tidy
                 HINTS ENV KOTOR_CLANG_TIDY_DIR PATHS "C:/Program Files/LLVM/bin")
    if(NOT KOTOR_CLANG_TIDY_EXE)
        message(FATAL_ERROR "KOTOR_CLANG_TIDY: clang-tidy not found")
    endif()
    message(STATUS "clang-tidy: ${KOTOR_CLANG_TIDY_EXE}")
endif()

# Applied to the first-party targets after they exist (clang-tidy is a target property, not a usage requirement).
function(kotor_first_party_checks)
    if(KOTOR_CLANG_TIDY)
        foreach(target IN LISTS ARGN)
            set_target_properties(${target} PROPERTIES
                CXX_CLANG_TIDY "${KOTOR_CLANG_TIDY_EXE};--quiet;--config-file=${CMAKE_CURRENT_SOURCE_DIR}/.clang-tidy")
        endforeach()
    endif()
endfunction()

# A sanitizer run is GPU-free: the window backends (software GL/Vulkan on CI) are left out, and every remaining test
# gets the sanitizer runtime options.
function(kotor_sanitize_tests)
    if(NOT KOTOR_SANITIZE)
        return()
    endif()
    get_property(tests DIRECTORY PROPERTY TESTS)
    foreach(test IN LISTS tests)
        if(test MATCHES "_(gl|vulkan)(_|$)|backend_parity|gl_depth_bits")
            set_tests_properties(${test} PROPERTIES DISABLED ON)
        else()
            set_property(TEST ${test} APPEND PROPERTY ENVIRONMENT ${KOTOR_SANITIZER_ENV})
        endif()
    endforeach()
endfunction()
