# The shader toolchain (scripts/shaders.py): every shipped SPIR-V module is rebuilt from its GLSL and gated on
# every build, like compiled code. Each step fails the build:
#   check     glslc (Vulkan 1.4 / SPIR-V 1.6, -Werror) rebuilds every module; the committed .spv files,
#             the embedded headers (Vulkan*Shaders.h), the SHA-256 manifest (ShaderManifest.h, read by the
#             runtime shader guard) and ShaderInterface.h must be byte-identical to the fresh build
#   validate  spirv-val with the validation layer's flags and spirv-opt --validate-after-all, every module
#             (Dear ImGui's embedded SPIR-V included)
#   reflect   each module's sets, bindings, descriptor types, counts, block sizes, strides, storage formats
#             and push-constant size against shaders/interface.json (the C++ static_asserts its mirrors
#             against ShaderInterface.h, generated from the same reflection)
#   lint      opaque handles by value, unbounded loops, bindless indexing without nonuniformEXT, buffer
#             arrays indexed without the AT() clamp helper
#   format    clang-format (shaders/.clang-format) in check mode
#   rga       Radeon GPU Analyzer offline compile for gfx1201 / gfx1100 / gfx1030: compile errors, register
#             spills, scratch or more than 128 VGPRs in a hot pass (needs RGA: KOTOR_RGA or the default path)
# The same steps are tests: `ctest -L shaders`.
#
# KOTOR_SHADER_GATE: ON needs the Vulkan SDK (glslc, spirv-val, spirv-opt, spirv-cross) and clang-format; AUTO
# (default) turns it on when they are found and says so when not (the Linux CI image has no SDK: the build
# then uses the committed, already-gated outputs).

set(KOTOR_SHADER_GATE "AUTO" CACHE STRING "Gate the build on the shader toolchain (ON, OFF, AUTO)")
set_property(CACHE KOTOR_SHADER_GATE PROPERTY STRINGS ON OFF AUTO)

find_package(Python3 COMPONENTS Interpreter QUIET)
set(_kotor_sdk_bin "$ENV{VULKAN_SDK}/Bin" "$ENV{VULKAN_SDK}/bin")
find_program(KOTOR_GLSLC glslc HINTS ${_kotor_sdk_bin})
find_program(KOTOR_SPIRV_VAL spirv-val HINTS ${_kotor_sdk_bin})
find_program(KOTOR_SPIRV_OPT spirv-opt HINTS ${_kotor_sdk_bin})
find_program(KOTOR_SPIRV_CROSS spirv-cross HINTS ${_kotor_sdk_bin})
find_program(KOTOR_CLANG_FORMAT clang-format HINTS "C:/Program Files/LLVM/bin")
set(KOTOR_RGA "$ENV{KOTOR_RGA}" CACHE FILEPATH "Radeon GPU Analyzer (rga) for the shader register gate")
if(NOT KOTOR_RGA AND EXISTS "C:/dev-overflow/tools/rga/x/rga.exe")
    set(KOTOR_RGA "C:/dev-overflow/tools/rga/x/rga.exe" CACHE FILEPATH "" FORCE)
endif()
# RGA 2.14+ has no RDNA2 in vk-offline: gfx1030 is compiled with 2.13.
set(KOTOR_RGA_RDNA2 "$ENV{KOTOR_RGA_RDNA2}" CACHE FILEPATH "Radeon GPU Analyzer 2.13 (the last with gfx1030)")
if(NOT KOTOR_RGA_RDNA2 AND EXISTS "C:/dev-overflow/tools/rga-2.13/x/rga.exe")
    set(KOTOR_RGA_RDNA2 "C:/dev-overflow/tools/rga-2.13/x/rga.exe" CACHE FILEPATH "" FORCE)
endif()

set(_kotor_shader_tools_found TRUE)
foreach(_tool Python3_EXECUTABLE KOTOR_GLSLC KOTOR_SPIRV_VAL KOTOR_SPIRV_OPT KOTOR_SPIRV_CROSS KOTOR_CLANG_FORMAT)
    if(NOT ${_tool})
        set(_kotor_shader_tools_found FALSE)
        list(APPEND _kotor_shader_missing ${_tool})
    endif()
endforeach()

if(KOTOR_SHADER_GATE STREQUAL "OFF")
    message(STATUS "Shader gate: off (KOTOR_SHADER_GATE=OFF)")
    return()
endif()
if(NOT _kotor_shader_tools_found)
    if(KOTOR_SHADER_GATE STREQUAL "ON")
        message(FATAL_ERROR "Shader gate: missing ${_kotor_shader_missing} (Vulkan SDK, LLVM clang-format)")
    endif()
    message(WARNING "Shader gate: off, missing ${_kotor_shader_missing}; the committed SPIR-V is used ungated")
    return()
endif()

set(_kotor_shaders_py "${CMAKE_CURRENT_SOURCE_DIR}/scripts/shaders.py")
set(_kotor_shader_out "${CMAKE_BINARY_DIR}/shader-gate")
# shaders.py takes the tools CMake found (KOTOR_TOOL_<NAME>), else VULKAN_SDK / PATH.
set(_kotor_shader_env
    "KOTOR_TOOL_GLSLC=${KOTOR_GLSLC}" "KOTOR_TOOL_SPIRV_VAL=${KOTOR_SPIRV_VAL}"
    "KOTOR_TOOL_SPIRV_OPT=${KOTOR_SPIRV_OPT}" "KOTOR_TOOL_SPIRV_CROSS=${KOTOR_SPIRV_CROSS}"
    "KOTOR_TOOL_CLANG_FORMAT=${KOTOR_CLANG_FORMAT}" "KOTOR_RGA=${KOTOR_RGA}" "KOTOR_RGA_RDNA2=${KOTOR_RGA_RDNA2}")
set(_kotor_shader_cmd ${CMAKE_COMMAND} -E env ${_kotor_shader_env} ${Python3_EXECUTABLE} -I ${_kotor_shaders_py})

file(GLOB_RECURSE _kotor_shader_sources CONFIGURE_DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/shaders/*.vert" "${CMAKE_CURRENT_SOURCE_DIR}/shaders/*.frag"
    "${CMAKE_CURRENT_SOURCE_DIR}/shaders/*.comp" "${CMAKE_CURRENT_SOURCE_DIR}/shaders/*.glsl")
set(_kotor_shader_inputs ${_kotor_shader_sources} ${_kotor_shaders_py}
    "${CMAKE_CURRENT_SOURCE_DIR}/shaders/interface.json" "${CMAKE_CURRENT_SOURCE_DIR}/shaders/shader_manifest.json"
    "${CMAKE_CURRENT_SOURCE_DIR}/shaders/.clang-format")
file(GLOB _kotor_shader_outputs CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/shaders/*.spv"
    "${CMAKE_CURRENT_SOURCE_DIR}/src/render/Vulkan*Shaders.h" "${CMAKE_CURRENT_SOURCE_DIR}/src/render/Shader*.h")
list(APPEND _kotor_shader_inputs ${_kotor_shader_outputs})

set(_kotor_shader_steps check validate reflect lint format)
if(KOTOR_RGA AND EXISTS "${KOTOR_RGA}" AND KOTOR_RGA_RDNA2 AND EXISTS "${KOTOR_RGA_RDNA2}")
    list(APPEND _kotor_shader_steps rga)
    message(STATUS "Shader gate: on (glslc ${KOTOR_GLSLC}, rga ${KOTOR_RGA})")
else()
    message(STATUS "Shader gate: on (glslc ${KOTOR_GLSLC}); rga not found, the register gate runs only in ctest")
endif()

set(_kotor_shader_stamp "${_kotor_shader_out}/gate.stamp")
set(_kotor_shader_commands)
foreach(_step IN LISTS _kotor_shader_steps)
    if(_step STREQUAL "lint" OR _step STREQUAL "format")
        list(APPEND _kotor_shader_commands COMMAND ${_kotor_shader_cmd} ${_step})
    else()
        list(APPEND _kotor_shader_commands COMMAND ${_kotor_shader_cmd} ${_step} --out ${_kotor_shader_out})
    endif()
endforeach()
add_custom_command(OUTPUT ${_kotor_shader_stamp}
    ${_kotor_shader_commands}
    COMMAND ${CMAKE_COMMAND} -E touch ${_kotor_shader_stamp}
    DEPENDS ${_kotor_shader_inputs}
    COMMENT "Shader gate: ${_kotor_shader_steps}"
    VERBATIM)
add_custom_target(kotor_shader_gate DEPENDS ${_kotor_shader_stamp})
add_dependencies(kotor_engine kotor_shader_gate)

if(KOTOR_ENGINE_BUILD_TESTS)
    # Each step on its own, so a failure names the tool. `check` writes the modules the others read.
    set(_kotor_test_out "${CMAKE_BINARY_DIR}/shader-test")
    add_test(NAME shaders_check COMMAND ${_kotor_shader_cmd} check --out ${_kotor_test_out})
    set_tests_properties(shaders_check PROPERTIES FIXTURES_SETUP kotor_shader_modules)
    foreach(_step validate reflect rga)
        add_test(NAME shaders_${_step} COMMAND ${_kotor_shader_cmd} ${_step} --out ${_kotor_test_out})
        set_tests_properties(shaders_${_step} PROPERTIES FIXTURES_REQUIRED kotor_shader_modules)
    endforeach()
    add_test(NAME shaders_lint COMMAND ${_kotor_shader_cmd} lint)
    add_test(NAME shaders_lint_selftest COMMAND ${_kotor_shader_cmd} lint --selftest)
    add_test(NAME shaders_format COMMAND ${_kotor_shader_cmd} format)
    set_tests_properties(shaders_check shaders_validate shaders_reflect shaders_rga shaders_lint
                         shaders_lint_selftest shaders_format PROPERTIES LABELS shaders TIMEOUT 900)
endif()
