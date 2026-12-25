# Building and running the engine

## Not the truth

This engine gets no more fixes, and the Rust engine is tested against the original instead. Where the two differ the
original's executable decides. Known to be wrong here:

- **Walking:** doors, placeables and "Obscuring" faces stop bodies where they shouldn't or the other way round, ways
  round creatures are too narrow, companions walk to slots beside the leader instead of along his trail
  (`docs/recon/73_PATHFINDING.md`, last section). Nine walk tests and `kotor_family_pathfinding` fail for that.
- **Using things and talking:** doors, placeables and people are used from a fixed distance, a scripted conversation
  walks up first, and nothing is held back while a conversation is asked for (`73_PATHFINDING.md`,
  `49_COMBAT_FORCE.md`).
- **Numbers of creatures:** natural weapons and bare hands (0x004d3da0, 0x005a4d60), items a creature can't wear
  (0x0051aa60), two and double weapons (0x005a7ea0, 0x004ed190), lightsabers with dexterity (0x005a54f0), dueling
  (0x005a9f50), what items add to abilities, saves and hit points (0x004f3fe0), criticals with gloves (0x005a5130),
  classes at level 0 (0x005bccd0), maximum Force points (0x004fd490, which `kotor_chargen_gui` fails for), the damage
  shown on the screens (0x005a9e10), prices (0x00554000).
- **Force shields:** a new one is added to the old one instead of taking its place (0x004df540).
- **Scripts:** `AddPartyMember` with the object alone works here and ends the script in the original
  (`docs/recon/09_SCRIPTS.md`); `GetGameDifficulty` answers the option instead of 2 (`49_COMBAT_FORCE.md`).
- **Effects:** particles are born along a way by time instead of by metre and one frame early (0x00496e40, 0x00497640),
  singles without a rate are shown (0x004979c0), those that live forever change their look with age and turn their pictures
  too fast (0x0048f040, 0x0048e460), streaks have no tail (0x00490820), strips are mirrored across (0x00495b20), dead
  space and drops on the ground differ (0x0048de60, 0x0048f040); flares shine with the light's multiplier (0x00457ec0);
  particles go on by real time, whatever `--fixed-dt` says.
- **Pictures:** environment maps from TPC files have their sides swapped and turned, which the original does only with
  unpacked pictures (0x00423f90, 0x00424230), so metal and glass reflect the wrong side; the distance to an ambient lamp
  is measured once for a whole mesh, not at every vertex; lens flares are looked for from the light, not from the camera
  (0x004580c8), so no roof hides the suns of Tatooine; the blur and the scan lines of security cameras come after the
  flares and their colours before, not the other way round (0x00437520, 0x004361f0); textures with `decal` show both
  sides, which only lightsabers and particles do (0x00471860), so beams of light are twice as bright; the sea of
  `stunt_31b` stands still, and the Hutt of `tar_m03ae` isn't where the module's file puts him.
- **Not settled:** `kotor_walk_taris_5` and `_hangar` lose their fights; `kotor_retail_differential` makes 44 choices in
  the conversations of the Endar Spire where the record says 54; `kotor_quest_trace` and `kotor_conversation_flow` may
  need more than 20 minutes.

What this engine does wrong in KOTOR 2 is not listed: it doesn't know the rules of its own that game has.

## Prerequisites

- Windows 10/11 x64 (Linux: see the Linux section below).
- Visual Studio 2026 Build Tools (or VS 2022+ with the MSVC C++ workload). The
  `msvc-*` presets use the VS-bundled CMake 4.3 and Ninja 1.13 through
  `scripts/vs-env.bat` (which calls `vcvars64.bat`); no system PATH changes.
- Network access on first configure: CMake fetches the pinned archives and
  verifies their SHA-256 hashes. Subsequent builds use `build/<preset>/_deps`.

If your VS installation is elsewhere, set `KOTOR_VS_PATH` before running the scripts.

## Quick start (cmd.exe)

```bat
cd engine
call scripts\vs-env.bat
scripts\configure.bat msvc-release
scripts\build.bat msvc-release
ctest --preset msvc-release
```

Equivalent manual commands (from a shell where `scripts\vs-env.bat` was called):

```bat
cmake --preset msvc-release
cmake --build --preset msvc-release
```

`msvc-debug` builds with assertions and `/W4 /WX`; `msvc-release` is
RelWithDebInfo.

### Visual Studio generator (no vcvars)

```bat
"C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe" --preset vs2026
cmake --build --preset vs2026-release
```

The `vs2026` preset targets `Visual Studio 18 2026` with `-A x64`.

## Linux

Linux is a supported platform: the same sources build the desktop game (SDL3 window, Vulkan 1.4 and OpenGL 4.5
backends, SDL audio and input) and the headless null backend used for tests. A run on real Linux GPU hardware is
still open.

### Prerequisites

- GCC 14 or newer, or Clang 18 or newer; CMake 3.28+, Ninja, pkg-config, ccache (optional).
- SDL3 is built from the pinned source archive, so its development libraries must be present. On Ubuntu 24.04:

  ```sh
  sudo apt install build-essential gcc-14 g++-14 cmake ninja-build pkg-config git \
      libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxi-dev libxfixes-dev libxss-dev libxtst-dev \
      libxkbcommon-dev libwayland-dev wayland-protocols libdecor-0-dev \
      libasound2-dev libpulse-dev libpipewire-0.3-dev libudev-dev libdbus-1-dev libdrm-dev libgbm-dev \
      libegl-dev libgl-dev libgles-dev libvulkan-dev \
      libavcodec-dev libavformat-dev libavutil-dev libswscale-dev libswresample-dev
  ```

  A Vulkan driver (Mesa `mesa-vulkan-drivers`, or the vendor driver) is needed to run `--vulkan`; volk loads
  `libvulkan.so.1` at run time. FFmpeg (system packages, found with pkg-config) decodes the Bink videos; without it
  videos are skipped. Set `KOTOR_FFMPEG_ROOT` to use another FFmpeg build.
- The reference Docker image for CI is `scripts/linux/Dockerfile` (Ubuntu 24.04, GCC 14, Clang 18).

### Build and test

```sh
cd engine
cmake --preset linux-gcc-release        # or linux-clang-release, linux-gcc-debug
cmake --build --preset linux-gcc-release
KOTOR_INSTALL=/path/to/swkotor ctest --preset linux-gcc-release -j 4
```

The non-strict Linux presets do not turn warnings into errors (`KOTOR_ENGINE_WARNINGS_AS_ERRORS=OFF`); the MSVC presets still do.

### Game files

Point the engine at a retail KotOR 1 install (1.0.3.0, the same files as on Windows; the data is platform neutral):
`kotor_engine --install /path/to/swkotor`, or set `KOTOR_INSTALL`. Copy the whole folder from a Windows install (or
let Steam on Linux download it). Names are matched without regard to case, so `Override`/`override`,
`StreamMusic`/`streammusic` and `TexturePacks`/`texturepacks` all work; the install is only read, never written.
The supported build is identified by the SHA-256 of `swkotor.exe`, or of `chitin.key` when no executable is present.

### Where the engine writes

User settings and saves go under SDL's per-user folder, which follows the XDG rules:
`$XDG_DATA_HOME/kotor-remaster/engine/` (default `~/.local/share/kotor-remaster/engine/`) holding `settings.ini` and
`saves/`. `--saves-dir` and `--settings-file` override both.

### Running

```sh
build/linux-gcc-release/kotor_engine --install /path/to/swkotor --vulkan     # or --gl
build/linux-gcc-release/kotor_engine --install /path/to/swkotor --new-game --null --headless --no-audio
```

Under Wayland SDL picks the Wayland driver; `SDL_VIDEODRIVER=x11` forces X11. `SDL_AUDIODRIVER` selects the audio
backend (`pipewire`, `pulseaudio`, `alsa`).

### Tests without a GPU

The GL and Vulkan tests run on a machine with no GPU through Xvfb with Mesa's software drivers (llvmpipe for OpenGL,
lavapipe for Vulkan; packages `xvfb mesa-vulkan-drivers libgl1-mesa-dri`):

```sh
LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s "-screen 0 1280x800x24" ctest --preset linux-gcc-release -R "_gl|_vulkan"
```

They are slow in software (the front end tests take minutes) and are not a replacement for a run on real hardware.

### Cross-platform determinism

Walks play identically on Windows and Linux: the same state trace, row for row (`scripts/compare_traces.py`).
That relies on `src/core/LinuxMath.cpp`, which makes glibc's float `sin/cos/atan2/...` return what the Windows CRT
returns. Do not use `-ffast-math` or `-march=native` (fused multiply-add changes float results).

## Runtime

```
build\msvc-release\kotor_engine.exe --vulkan
build\msvc-release\kotor_engine.exe --gl --frames 120 --seconds 10
build\msvc-release\kotor_engine.exe --headless --frames 5
build\msvc-release\kotor_engine.exe --self-test
```

Backends: `--vulkan` (primary), `--gl` / `--opengl` (4.5 core fallback),
`--null` (logical loop). With no backend flag, Vulkan is tried first and OpenGL is
used only if Vulkan fails (`--no-fallback` disables that). `--headless` forces the
SDL dummy video driver; it is only useful for the null backend or for checking the
graceful Vulkan failure path.

Useful options: `--frames N`, `--seconds S`, `--width`, `--height`, `--hidden`,
`--validate` (enables `VK_LAYER_KHRONOS_validation` when installed), `--vsync` /
`--no-vsync`, `--title`.

Exit codes: `0` success, `2` usage error, `3` SDL init failure, `4` window failure,
`5` backend initialization failure, `6` fatal frame error, `7` ImGui self-test failure.

## Tests

```bat
ctest --preset msvc-release --output-on-failure
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1 -SkipGpu   # CI without a GPU
```

`smoke.ps1` runs the ImGui self-test, the null headless loop, the graceful Vulkan
surface failure under the dummy driver, and 120-frame Vulkan/OpenGL runs. It uses
per-case timeouts and kills any process that overruns; every run self-terminates.

The CTest suite also includes script and rules tests, which need the
user's read-only install:

```bat
build\msvc-release\kotor_engine.exe --module end_m01aa --script-test --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --dialogue-test --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --rules-test --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --systems-test --null --headless
build\msvc-release\kotor_engine.exe --module tar_m02ac --merchant-test --null --headless
build\msvc-release\kotor_engine.exe --module tar_m03aa --encounter-test --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --party-test --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --ui-test --null --headless
build\msvc-release\kotor_engine.exe --module danm13 --loot-test --null --headless
build\msvc-release\kotor_engine.exe --module tar_m03ab --encounter-reset-test --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --delayed-test "tests\fixtures\delay_test.ncs" --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --combat-force-test --combat-force-script "tests\fixtures\force_script_test.ncs" --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --animation-test --animation-script "tests\fixtures\anim_script_test.ncs" --null --headless
build\msvc-release\kotor_engine.exe --profile-info "D:\path\to\swkotor" --null --headless
build\msvc-release\kotor_engine.exe --original-save-load "D:\path\to\saves\000000 - QUICKSAVE" --null --headless
build\msvc-release\kotor_engine.exe --module end_m01aa --original-save-create "build\msvc-release\000010 - ENGINE" --null --headless
```

Original save slots written by the engine can be checked independently:

```powershell
python ..\tools\resources\kotor_save.py validate "build\msvc-release\000010 - ENGINE"
```

`kotor_vm_corpus` runs the native VM over the extracted 8,666-script corpus and
diffs it against the regenerated Python oracles; it is registered only when the
research artifacts are present. `scripts/check_vm_corpus.py` writes the parity
report and `scripts/check_install_readonly.py` proves the install was not
modified.

## Strict builds

`cmake/Strict.cmake` holds the strict checks; the everyday presets leave them off. They apply to first-party code
only (third-party headers are SYSTEM includes).

| Preset | What it checks |
|---|---|
| `msvc-strict` | `/W4 /permissive- /Zc:__cplusplus /Zc:preprocessor /sdl /WX`, no precompiled headers |
| `msvc-analyze` | `/analyze` with `cmake/kotor-analyze.ruleset` (native rules + bug-finding C++ Core Check rules), warnings only |
| `msvc-asan` | `/fsanitize=address`; `ctest --preset msvc-asan` |
| `linux-gcc-strict`, `linux-clang-strict` | `-Wall -Wextra -Wpedantic -Wshadow -Wconversion -Wsign-conversion -Wnull-dereference -Wdouble-promotion -Wformat=2 -Wimplicit-fallthrough -Wold-style-cast` (+ GCC `-Wuseless-cast -Wduplicated-cond -Wlogical-op`), `-Werror`, no precompiled headers |
| `linux-gcc-asan`, `linux-clang-asan` | ASan + UBSan (clang needs `libclang-rt-18-dev`) |
| `linux-clang-tidy` | clang-tidy beside every compile (`.clang-tidy`; needs `clang-tidy-18`) |

In a sanitizer build the GL/Vulkan window tests are disabled and every test gets `ASAN_OPTIONS`/`UBSAN_OPTIONS`
(halt on the first error; LeakSanitizer on Linux with `cmake/lsan.supp` for the system graphics/audio stacks).
Without the preset, clang-tidy runs over the compile database of any configured build:

```bat
python "C:\Program Files\LLVM\bin\run-clang-tidy" -p build\msvc-strict -j 24 -quiet -config-file .clang-tidy "engine.(src|tests)."
```

`.clang-tidy` fails only on its `WarningsAsErrors` bug-finding set; the other enabled checks are warnings. Fix a
finding, or suppress a checked false positive locally with `// NOLINT(check): reason`. Float/double promotion is
always spelled out (`static_cast<double>`) rather than changed, so the strict warnings never alter a result.

## Formatting and lint

`engine/.clang-format` (C++) and `ruff.toml` at the repository root (Python) describe the style the code already has:
LLVM base, 4-space indent, 120 columns, Allman braces for function bodies only, left-aligned pointers, includes left in
their hand-grouped order. They are enforced on **changed lines only**.

```bat
python engine\scripts\format.py --check          rem changed lines vs the merge-base with master
python engine\scripts\format.py --check --base master
python engine\scripts\format.py --fix            rem reformat those lines in place
ctest --preset msvc-release -L format            rem the same check as a test (skipped when the tools are missing)
```

- C++ goes through `git clang-format --diff <base>` (the script finds LLVM's `git-clang-format` and `clang-format`
  under `C:\Program Files\LLVM\bin`, on PATH, or in `LLVM_DIR`).
- Python goes through `ruff format --range` per changed hunk, and `ruff check` findings are listed only when they sit
  on a changed line. Install ruff per user: `uv tool install ruff` (or `pip install --user ruff`).
- The base is the merge-base with `master`; override with `--base REF` or `KOTOR_FORMAT_BASE`.
- Generated files are skipped: the SPIR-V headers `src/render/Vulkan*Shaders.h`, `third_party/`, and the paths listed
  under `extend-exclude` in `ruff.toml`. GLSL under `shaders/` has its own `.clang-format` and is not touched here.
- Java (the Ghidra scripts) is not set up. If wanted later: `google-java-format --replace --aosp` over the six files.

The whole tree has not been formatted. `engine/scripts/reformat_all.py` does that once and records its commit in
`.git-blame-ignore-revs`; its docstring lists the conditions for running it.

## Dependency pinning / offline notes

`cmake/Dependencies.cmake` contains the exact commit archives and SHA-256 hashes.
To reconfigure from scratch, delete `build/<preset>`; the next configure downloads
and re-verifies the archives. If you need a fully offline build, pre-populate
`build/<preset>/_deps` or point `FETCHCONTENT_SOURCE_DIR_<NAME>` at trusted local
copies; the hashes only protect the download path.
