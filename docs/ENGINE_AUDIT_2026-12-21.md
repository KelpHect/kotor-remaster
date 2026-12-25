# Engine and remaster readiness audit

21 December 2026 · Engine revision `e6fe5da` · Windows x64, MSVC release preset

## Decision

**Keep K1 in development.** Use Dantooine as the first playable graphics milestone. Protect existing saves and resolve the failing combat check before asking people to bring a campaign into the engine. Keep K2 available to developers for world loading only.

The renderer already has a solar model, moon lighting, ray-marched clouds, moving shadows, analytic saber volumes and blade lights. Building another implementation would duplicate the project's strongest work. The missing pieces are continuity in normal play, getting the right settings onto a player's machine, and measuring the results on hardware.

This is a repository and runtime readiness review. I inventoried 275 tracked engine source files, 107 shader files, 74 engine test files and 14 Rust launcher source files. I traced selected paths through them, inspected tools, documentation and local scene settings, and exercised a subset of the tests. I did not review every line, certify retail equivalence, play through the campaign, or verify Linux, K2 or final pixels. References below are relative to the engine repository root. Local scene references describe a separate private checkout at `4ab3216`. No scene data is required to read this report.

## First fixes

1. Make save overwrites recoverable (§1) and preserve settings paths (§6). Both can lose user state.
2. Resolve the combat and animation failures (§2, §7). Keep separate passing checks in place.
3. Package the Dantooine presets and connect the clock (§3–4). Verify a real transition before tuning screenshots.
4. Validate cloud and saber rendering on an idle GPU. Resolve the classification mismatch (§8) before supporting custom blade materials.
5. Enforce K2 capability boundaries (§5) before expanding the launcher.

## Release risks

### 1. An interrupted overwrite can break a save slot · High · Code finding

`engine/src/kotor/SaveGame.cpp:74–86,1864–1927` opens destination files with truncation. It writes SAVEGAME, PARTYTABLE, GLOBALVARS, metadata and the screenshot successively. Some serialization happens after the first write. The stream state is checked before the destructor closes the file. A later serialization error, disk-full condition or crash can leave different generations in one slot. `game/GameSession.cpp:8891–8901` catches an exception but has no rollback. `app/Application.cpp:2000–2008,3257` uses that path for autosaves and manual saves. No actual user data loss was observed.

**Fix and verify.** Build a complete sibling slot on the same volume. Check flush and close, reopen it with the reader, and validate module, character, inventory, globals and preserved modules. Retain the previous slot until promotion succeeds. Make interrupted promotion recoverable at startup, including on Windows when files are open. Inject failure after each write and rename against disposable copies. Every restart must recover a complete old or new generation. Preserve unrelated files. Test the autosave slot twice in succession.

The README's byte-identity claim also needs a defined scope. The writer patches templates, rebuilds nested archives and can synthesize a thumbnail. Test unchanged archive bytes separately from semantic round trips of edited state. Keep companion identity and save ID mapping on the acceptance list in `docs/K1_PLAYABILITY.md`.

### 2. Force Push exceeds the combat gate's distance limit · High · Observed

The standalone combat check passed. The broader `kotor_family_combat` failed in `end_m01aa`. The start check passed, then the log recorded a SithSoldier route replan after a door change. The horizontal distance from the original caster position grew from **1.97185 m to 8.17784 m**, an increase of **6.20599 m**. The allowed increase was 5.5 m. This alone fails the assertion regardless of the final active flag.

Reproduce with a recognized K1 install and disposable settings and saves using `kotor_engine --module end_m01aa --family-test combat --null --headless`. See `engine/CMakeLists.txt:593–596` for the isolated profile arguments.

* `engine/src/game/ScriptCombat.cpp:4548–4563` measures twenty 50 ms effect ticks. It does not run twenty full AI updates.
* `ScriptEffects.cpp:451–477,1160–1171` assigns a five-metre destination and calls the ordinary movement step at 25 m/s. The targeted branch reads the origin, but the documented direct-line bypass argument is absent from this path.
* `ScriptHost.cpp:289` forwards to `Pathfinding.cpp:2133,2228–2232`, which can replan a route. The replan is a lead. The log does not establish which individual step displaced the target.

Record position, destination, selected waypoint, collision correction and remaining projected travel per tick. Test clear floor, a wall, a door change, a pre-existing route and both targeted flag values. Separate forced movement from navigation if routing causes the drift. Keep the existing limit while investigating. Re-run the family and campaign gates after the fix.

### 3. Dantooine has several clocks · High for the remaster · Code finding

| Consumer | Source and behavior |
|---|---|
| Scripts | `game/ScriptObjects.cpp:1476–1584,1632,1891` derives a 24-hour day from module time scale, a base offset and simulation time. It handles script changes and preserves the fraction across scale changes. |
| Ambience | `game/ScriptAmbience.cpp:342–349` uses that game day state. `game/WorldPersistence.cpp:258,509` stores and restores the engine clock base. |
| Solar lighting | `kotor/Relight.cpp:280–285,312–333` initializes from the file's hour. The live caller in `app/Application.cpp:1739–1746` gets overrides from the input script. The script supports time and timelapse. No automatic bridge to the gameplay clock was found. |
| Weather | `render/VulkanAtmosphere.cpp:1507–1509,1603–1669` uses scene elapsed time for wind and the relight hour for orbiting moons. Moving clouds can coexist with a fixed sun. |

The scene hook at `game/GameSession.cpp:872–873` and `app/Application.cpp:1100–1135` reapplies the file on load. The local `danm13` and `danm14aa` files specify 17.5 and 18.6 hours respectively, a 66-minute difference. This predicts a lighting discontinuity when both are applied without a controlling script. It does not prove a specific visible jump in a captured frame.

**Recommended policy.** Keep authored fixed-hour scenes and scripted capture controls. Add an explicit gameplay-clock option for exteriors. Use the existing fractional game clock after simulation and restoration, before updating light lists and drawing. Preserve the 24-hour VM contract. Treat the 25-hour reference in `docs/remaster/dantooine-sky-lore.md` as art direction pending a design decision. Changing the VM day would affect scripts. Define how pause, conversations, travel and script time jumps affect wind and light. Reset temporal histories on discontinuities, not on each ordinary tick.

**Acceptance.** Without an input script, cross dusk, midnight and dawn. Compare the script time, audible ambience, solar elevation, lamp state, shadow direction and moon key in a trace. Pause, save, reload, enter an interior, return outdoors and change time by script. Verify the same normalized time when no simulated time elapsed. Repeat with Classic and verify no scene-light application or gameplay change.

### 4. Authoring and runtime paths disagree · High for delivery · Code and file finding

There are nine local module directories with a directly nested `scene.json`, including two for Dantooine. The authoring layout is `scenes/<module>/scene.json`. `engine/src/kotor/SceneLight.cpp:1931–1947` searches for `<dir>/<module>.json` and falls back to one file. The application rejects a mismatched module. Passing the authoring root directly will miss these nested files. A direct file works for a single matching module. The public example targets `danm13`, and does not include the full outdoor cycle and cloud configuration.

The Rust and C++ launchers read and write the font choices in `launcher/src/config.rs:200–216` and `engine/src/launcher/LauncherConfig.cpp:181–197`. I found no equivalent controls there for the remaster frame or a scene directory. The engine exposes them through arguments and settings. Classic, GL, null and a failed remaster startup should remain usable.

**Fix and verify.** Export a versioned pack to the existing flat layout, or support both paths with documented precedence. Validate each file with the runtime parser and report missing, refused and applied modules separately. Check an actual packaged build from a clean directory with no private checkout. Provide a launcher choice for Classic and Vulkan Remaster, a resolved pack path and visible fallback reason. Keep the two launcher implementations on one tested settings contract. Ship only distributable authored settings.

### 5. K2 capabilities need enforcement · High before enabling K2 · Code finding

`engine/src/kotor/Profile.h:23–26` declares original saves K1-only. I found uses of that query in profile reporting and tests, but no check at `game/GameSession.cpp:8120,8704` or `kotor/SaveGame.cpp:1864`. Install recognition in `kotor/Install.cpp:213–223` is separate from permission to write a particular save format. The Rust launcher deliberately keeps K2 unlaunchable (`launcher/src/install.rs:860`). This reduces exposure. I did not demonstrate an actual K2 write.

Require recognized game and save capabilities at the session boundary and again before writing. Reject unsupported imports, manual saves, autosaves and campaign starts before touching disk. Give each game its own save root and mod profile. Keep the K2 diagnostic route available. Test refusals with a synthetic profile and a sentinel directory.

`engine/CMakeLists.txt:958–974` registers K2 checks only with the executable present. The local K2 Steam folder contains only cloud-save infrastructure. Neither test was registered. `Profile.cpp:34–74` also supports recognized key-only installations, while `engine/docs/BUILD.md` says the executable is mandatory. Align detection, test registration and docs. Require an explicit count of K2 checks in K2 CI. After world loading, verify K2 resource precedence, model layout, action signatures, party rules, conversations and save fixtures independently before exposing New Game.

## 6. Changing an unrelated setting destroys remaster paths · High · Reproduced

The engine reads the same INI in two ways. `engine/src/render/RemasterSettings.cpp:161–183` expects paths for five keys. `game/UserSettings.cpp:56–108` treats every value except a movie name as a float, then rewrites the file. `app/Application.cpp:928–936,1212–1215,3263–3266` connects these paths and clears the dirty flag even when saving fails. The C++ launcher also calls this writer. `launcher/src/settings.rs:99–127` duplicates the numeric conversion in Rust.

I compiled the actual C++ UserSettings implementation with MSVC in a temporary directory, loaded the values below, called `set("sound.music", 42)`, then saved. The call succeeded. All four paths became the literal string `0`. The current session can keep its loaded data, masking the failure until restart.

| Input key | Before | After |
|---|---|---|
| remaster.scene_light_dir | C:/Scenes | 0 |
| remaster.materials | C:/Pack/materials.json | 0 |
| remaster.pbr_dir | C:/PBR | 0 |
| remaster.hires_textures | C:/Textures | 0 |
| movie | intro | intro |

A single-file `remaster.scene_light` uses the same vulnerable path. Preserve unowned values as raw strings in both languages and type only known numeric keys. On failed writes keep settings dirty and report the error. Add a shared fixture including spaces, non-ASCII paths, a leading digit, unknown keys and repeated movies. Test engine → launcher → engine with a volume change and assert the next boot resolves the same resources. Use CLI paths for controlled captures until this passes.

## 7. NPC walking and dialogue timing · High · Observed

The basic animation test passed. The animation family test reported **24 failed NPC walk assertions** for Trask across 12 loadouts, each sheathed and drawn. For the single saber it chose `run` and `runss` where `walk` and `walkss` were expected. Corresponding player saber checks passed. This affects the credibility of a saber movement showcase even when the shader is correct.

The fixture directly changes X and calls `updateAnimations` eight times at a supplied rate (`game/AnimationFamily.cpp:832–837,872–906`). The NPC branch in `game/Pathfinding.cpp:2007–2031` divides by a recent acceleration factor before comparing with the walk/run midpoint. The player has a separate threshold. Trace the movement table rows, measured speed, factor age and resulting nominal speed. Compare a clean synthetic walk with a real queued walk after acceleration. The fixture may retain stale navigation state. Establish that distinction before changing clip thresholds or art.

A separate assertion observed **0 seconds** in textless entry 2 of `tar02_preraid`. The fixture expects 5–6 seconds and references a 5.2-second resume (`AnimationFamily.cpp:1244–1263,1311`). Trace whether the entry is reached, when the pause is set and when the delayed action resumes it. A zero sample cannot distinguish skipping the entry from immediate resumption. Verify with deterministic ticks and real-time audio.

## 8. Saber rendering and illumination can disagree · Medium · Code findings

* **Already implemented.** `render/VulkanScene.cpp:2419–2428,2715–2717` replaces additive planes in the main remaster view. `render/VulkanSciFi.cpp:479–558` fits lit lines to posed geometry. `engine/shaders/energy.frag` integrates glow and trail with scene depth and reactive output. `render/VulkanRelight.cpp:569` and `VulkanRemaster.cpp:3637` consume light samples. This is an analytic volume plus illumination. Scattering from a blade through the entire atmosphere was not established.
* **Override mismatch.** `kotor/SciFi.cpp:136–148` honors explicit texture kinds including `none`. `VulkanSciFi.cpp:105–140,409–412` premarks every `w_lsabre*` texture and only adds flags. A non-saber classification cannot clear that initial flag for an additive batch. Test a stock-prefixed texture explicitly marked none. Define whether this suppresses replacement, document the rule and use one resolved classification for drawing and lighting.
* **Different geometry inputs.** `render/SaberLights.cpp:253–307` collects all additive batches on eligible powered attachments and takes the first texture. The volume uses flagged batches and current GPU positions when available. A custom hilt with another additive detail could change the light's tint or extent. Compare base, tip, colour and power during ignition, turns and shutdown. Test a double blade, dual wielding and an emissive hilt.
* **Stale tint risk.** `SaberLights.cpp:96–130` caches by texture name on the thread. Two different pixel buffers with the same name can reuse the first colour. Scope this to a resource generation or invalidate when the source changes. Test green then red under one resource name in the same process.
* **Evidence limit.** `kotor_walk_saber` completed all seven steps on the null backend. The test equips, draws and sheathes a saber. It cannot catch a missing volume, a trail through a wall, a light left on after shutdown or a halo visible through the player. Add fixed-camera GPU checks for each, including a camera inside the volume and a cut during a swing.

## Clouds, lighting and performance

The outdoor `danm14aa` preset includes cumulus, cirrus, moon lighting, wind and cloud shadows. `render/VulkanAtmosphere.cpp:1603–1669` packs coverage, layer height, wind, snapped shadow coordinates and moon data. `engine/shaders/atmos_cloudshadow.comp` samples density along the light direction. `atmos_clouds.comp:253–289` reprojects and clamps history. `VulkanAtmosphere.cpp:1507,1621,1838–1840` controls history validity. A time jump with a stationary camera deserves a specific test because the history condition shown there is driven by camera cuts and previous validity.

| Proposed scene test | What to measure or inspect |
|---|---|
| Fixed outdoor view at dawn, noon, dusk, midnight | Sky and terrain exposure, baked highlights at night, shadow direction, horizon seams, stars, both moon discs and lamps |
| Walk from sun to shade, then transition modules | Ground shadows follow clouds, no sky indoors, wind and time remain coherent, no stale sky after load |
| Stationary noon-to-night jump, fast pan, camera cut, resize | Count frames until stable, inspect ghost clouds, dark edges, flicker, exposure recovery and history reset |
| Draw and swing a saber near a wall at noon and midnight | Opaque occlusion, blade width, light spill and trail lifetime at different frame rates, no double lighting |
| Disable optional features or force a fallback | Log the active backend and passes. Verify Classic captures remain unchanged and UI remains readable |

**Benchmark proposal.** Use the same camera path, seed, resolution, settings and simulation tick. Compare Classic Vulkan, base remaster, relight, clouds, haze, saber, then RT and PT separately. Warm the shader cache, record three runs, report CPU and GPU median and p95/p99 frame times, pass timings, peak dedicated memory, load time and stutters. Separate native rendering from upscaling and generated frames. For a chosen 60 Hz target the entire native frame gets 16.67 ms. No current performance number or recommended hardware tier is inferred from this audit. Preserve the GPU watchdog and use isolated output directories. Keep GPU checks separate from parallel headless CI.

## Project and verification

* **Game and content.** The VM conformance run reported 142 passing checks. Scripts, rules, party, avatar, chargen, audio, media, GUI, VFS, scene loading and a door transition passed selected tests. These are useful component checks. `docs/K1_PLAYABILITY.md` describes a campaign smoke route with later anchors. Require a reproducible quest-driven route from creation to credits with cold reloads, companion changes, journal and plot checks, plus alternate ending checkpoints. Retain the documented audio and video parity limits.
* **Architecture.** `GameSession.cpp` handles module entry and save persistence, `Application.cpp` coordinates settings, rendering and gameplay, and `ScriptCombat.cpp` contains both behavior and long integration fixtures. Extract small tested boundaries for clock sampling, save transactions and scene configuration as those defects are fixed. Keep rendering read-only with respect to gameplay time. Avoid a wholesale rewrite.
* **Testing infrastructure.** The generated release tree registered 170 tests on this machine. Counts depend on optional installs, local saves, fixtures and tools. Publish a manifest of registered, skipped, failed and missing required cases per build. Use fresh output roots for concurrent runs. Check a fresh checkout, a key-only install, a modded install and the packaged launcher. Preserve generated shader checks and add image comparisons for the actual outdoor and saber paths.
* **Distribution.** The project README states a project license has not been selected. Track the license decision, dependency notices, clean-room evidence and allowed pack contents before distribution. Keep retail resources, personal saves, absolute machine paths and private capture material out of distributable artifacts.

### Execution ledger

| Run | Result | Scope |
|---|---|---|
| `engine/scripts/build.bat msvc-release` | Success | Existing Ninja tree reported no work. No clean rebuild. |
| `cargo test --locked --offline` in launcher | 30 passed | Rust launcher |
| `python tools/tests/run_all.py` with KOTOR_GAME_DIR and KOTOR_INSTALL | 173 passed, 1 skipped | Real-install save folder unavailable. The engine's separate retail save fixture did run. |
| Selected release CTest run | 32 passed, 2 failed | 34 tests, two workers, isolated output paths. Combat and animation family failures described above. All four selected shader checks passed. |
| Initial full CTest attempt | Incomplete | Remaster frame Vulkan reported failure at 78.65 seconds with no diagnostic in the test log. Stopped the parallel run after discovering another session. RT and PT results unresolved. |
| Wider headless selection | Incomplete | Stopped during opening, Taris start and Taris 1 walks. No verdict on those walks, the Dantooine walks or campaign. Superseded for component checks by the 34-test selection. |
| Guarded outdoor Vulkan capture | No image | 960×540, 8 frames requested. The wrapper stopped the run at 15,203 MB total against 15,000 MB, attributed 0 MB to this run and returned 125. This does not measure renderer memory use or explain the initial test failure. |
| Temporary C++ settings round trip | Reproduced path loss | No actual user settings or game saves used in this experiment. |

The selected CTest run used the existing generated test definitions with output paths redirected to a temporary directory, keeping the original binaries and source fixtures. To repeat on a configured checkout with the same fixtures, use an independent build directory, set KOTOR_INSTALL before configuration, and run CTest there with `-j 2 --output-on-failure -R` and this expression. Verify that all 34 names are registered.

```text
^(shaders_(check|validate|reflect|lint)|kotor_(formats|mods|launcher|vm_conformance|walk_saber|profile_k1|combat|script|rules|party|audio|gui|media|save_load|avatar|chargen|animation|vfs|family_(combat|objects|ambience|materials|animation|party|ui|actions)|scene_stats|scene_assert|door_transition|original_save_roundtrip))$
```

The first milestone is complete when a clean installation can select the pack, survive a settings edit and a save/reload, cross a Dantooine exterior at dusk, draw and sheath a saber, and return through a module transition with consistent light, sound and gameplay state. Require the corrected combat and animation checks plus measured graphics results before calling that milestone playable.
