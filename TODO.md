# Work queue

Use the [campaign plan](plan.md) for acceptance criteria. Record the starting checkpoint, inputs, outcome and unresolved failures for each route.

## Rust engine

The engine is being rewritten in Rust on Direct3D 12, for the graphics card only and without ray tracing. [ADR 0004](docs/adr/0004-rust-engine-direct3d12.md) has the decisions, the crate layout, and the proof each stage needs; [ADR 0005](docs/adr/0005-game-architecture.md) has the game side: how the world is stored, threads, and the interface; [ADR 0006](docs/adr/0006-content-tools-and-remastered-world.md) has content, tools that agents can use, animation, and the remastered world. There are two tracks, renderer (F, R) and game (G). In each, a stage starts when the one before it is proven.

To start: [crates/README.md](crates/README.md) has the commands and the rules for the code. [ADR 0007](docs/adr/0007-dependencies.md): no crates from crates.io, we write what we need or fork it after reading and optimising it. C or C++ only where Rust has no equal: DirectStorage, AMD's FSR SDK, FFmpeg's Bink decoder.

**Foundation**

- [x] Automatic checks on GitHub for every push: format, lints, build and every Rust test that needs no game files. Graphics tests use the software adapter there.
- [x] No crates from crates.io (ADR 0007). A test in `xtask` fails when one appears. The one fork, Microsoft's `windows`, is cut down to the calls we use and checked against Microsoft's headers (`forks/windows/NOTES.md` says how to add a call).
- [ ] F1, device layer (`crates/ke-gpu`). Written and tested: device, queues, memory, bindless heaps, uploads, HLSL build, pipeline cache on disk, swap chain. Left: open a window on the graphics card, clear and present; Agility SDK files beside the program; GPU upload heap checked on the card.
  - when the card fails or a driver resets: a clear message and a log with the driver's reason and the last work it did (DRED), never a black screen. The error is already detected. Add DirectX dump files where the driver has them
- [ ] F2: job system, render graph with resource aliasing and enhanced barriers, command lists recorded on many threads, async compute.
  - `ke-reflect`: one description of every type, used by saves, replays, console, inspector, editor and file checks
  - `ke`, the command line and MCP server that let an agent drive the engine: describe, pictures without a window, picture comparison, timings, change and undo. Every later feature adds its commands
  - profiler with CPU and GPU time per pass, and debug views of every buffer the graph holds
  - shader hot reload in development builds: an edited shader shows in the running game
  - frame delivery: frame cap, even pacing, AMD Anti-Lag 2 where the driver has it. The swap chain already supports variable refresh rate
  - video memory budget: read what Windows grants, count every allocation against it, give memory back before it runs out
  - drawing size separate from display size in every pass, for dynamic resolution and FSR
- [ ] F3: GPU scene, meshlets and mesh shaders, GPU skinning, interface drawing, Classic frame. Needs the file formats of G1. Then the OpenGL renderer and the Linux builds go.
  - game logic in fixed steps of 1/60 s, the step the C++ tests use; the renderer blends the last two snapshots, so play is the same at any frame rate
  - window, game, render and audio threads as in ADR 0005, with `ke-frame` for the data they exchange
  - record and replay: a session's inputs and random seeds in a file, played back to the same result step by step. A crash record always holds the replay since the last save
  - speed tests from replays: the same recording on every version, slowdowns reported
  - `ke-anim`: the original's animation, separate from the game's rules
  - one converted-asset format for textures, meshes and animations, built from the player's install and mods. Changing a mod converts only what it touches. It has room for world cells and levels of detail from the start
  - `ke-assets`: content in layers (install, mods, remaster, settings), lasting names, background loading, reload while running
- [ ] F4: GPU-driven rendering with two-phase hierarchical occlusion culling, variable rate shading, DirectStorage asset cache, sampler feedback streaming, pipeline precompilation at first start.
  - quality presets, and dynamic resolution driven by the measured GPU time
  - preload the next area when the player nears its door, so the change of area doesn't wait on the disk

**Remaster look**

- [ ] Water system for both games, brought forward (`crates/ke-render/src/water`): every sea, channel, pool, stream and waterfall is found from the games' files and drawn without a hand-made file; waves from a spectrum, colour by depth, reflections, foam and shore, caustics, wet ground, the view from below. The old engine had water in two areas only (`manm26ac`, `unk_m41aa`), and only with private scene files.
- [ ] R1, materials and light:
  - metallic-roughness materials: albedo, normal, roughness, metallic, occlusion, height; procedural noise detail
  - image-based light with irradiance and prefiltered specular cubemaps
  - soft cascaded sun shadows, screen-space contact shadows, point and spot shadows
  - scene files and the live editor: lights, fog, water, materials and effects placed and tuned while the game runs, by a person or by commands
  - GTAO, volumetric fog, emissive bloom, Fresnel rim light, TAA
- [ ] R2, the full frame. Then the Vulkan renderer goes.
  - screen-space global illumination and reflections
  - subsurface scattering, decals, motion blur for camera and objects, depth of field
  - dynamic weather: sandstorms, rain, changing fog density; sky and clouds
  - FSR 4 upscaling, with FSR 3.1 where the card can't run it.
- [ ] R3, effects and animation:
  - GPU particles: blaster bolts, Force powers, sparks, dust, smoke, saber trails and clashes
  - cloth and wind for robes and banners
  - animation graphs, blend spaces, additive layers, foot and hand IK
  - facial rigs with better visemes, morph targets for expressions
- [ ] R4, the remastered world. Starts when K1 can be played from start to finish on the Rust engine.
  - open-world streaming: original areas joined into larger places without loading screens
  - geometry with continuous detail, as Nanite does it, for models with many triangles
  - physics: ragdolls, debris, ropes, loose props
  - visual scripting: node graphs stored as text, for scene logic, materials, animation and effects
  - crowds, wildlife and plants in an entity component system beside the game world

**Game**

- [x] G1: file formats and resource search order of both games. Every reader is also fed damaged and cut-off files, so that a broken mod can't crash the game. All 146,000 resources of both installs read; archives, 2DA and GFF files and the original's K1 saves are written back byte for byte. Not tried: an install in another language than English, and saves of K2.
- [x] G2: script virtual machine and action tables, separate from the game world. Every script of both games runs as on the C++ engine.
- [ ] G3: rules, character sheets, items.
- [ ] G4: areas, objects, pathfinding, actions, dialogue, combat, party, saves. All state in one `World`, objects by id.
  - developer console: go to any area, set a quest state, give an item, change the party
  - object inspector: click anything to see its state, action queue, effects and variables
- [ ] G5: the interface crate `ke-ui` with the front end, all screens and the heads-up display, minigames, movies, audio. Controller support, key rebinding, keyboard-only navigation, interface scaling for 4K and ultrawide, HRTF, environment reverb and screen reader support belong here.
- [ ] G6: both campaigns from start to finish, with all quests and minigames.

The gameplay items below are fixed in the C++ engine as they are found, because it is what the port is tested against. Use Hydralysis on the user's own executables for questions the recon notes don't answer.

## Failing tests of the C++ engine

Most fail at the same step on the build from before the December clean-up; the two slow ones were not re-run there. The port must not copy these faults, so settle each against the original first. The tests that open an OpenGL or Vulkan window were not part of this run.

- [ ] Walking stops 1 to 4 m short of the goal with nothing in the way. Probably one fault behind all of these: `kotor_family_pathfinding` (the long walk through `end_m01aa` covers 94 of 217 m), `kotor_walk_tatooine_anchorhead` (`tat_m17aa`), `kotor_walk_kashyyyk_a` and `_d` (`kas_m22ab`, `kas_m25aa`), `kotor_walk_korriban_a`, `_b` and `_c` (`korr_m33aa`, `korr_m35aa`, `korr_m39aa` at the Star Map door), `kotor_walk_unk_a` (`ebo_m41aa` at `newtransition001`).
- [ ] `kotor_walk_kashyyyk_b` and `_c` expect a fight right after loading in `kas_m22ab` and `kas_m24aa`, but find no enemy.
- [ ] `kotor_walk_taris_5` and `kotor_walk_taris_hangar`: the party is wiped out in Kandon's fight and in the hangar fight.
- [ ] `kotor_chargen_gui`: a new Jedi's maximum Force points differ from the test's rule (class die plus Wisdom and Charisma modifiers) for all three classes. Read which one the original does.
- [ ] `kotor_p6_content`: `manm28aa`, `tar_m09aa` and `unk_m44aa` load one or two more meshes and textures than the recorded counts. Find out which are extra, then fix the load or the record.
- [ ] `kotor_quest_trace` and `kotor_conversation_flow` don't finish within 15 to 20 minutes on a busy PC. The quest trace has no failing check in what it reached (22 of 117 modules). Split both into parts that run side by side.
- [ ] `kotor_retail_differential`: every recording of the original matches except the four of the Endar Spire opening. No script action is missing there; the engine makes 44 dialogue choices where the record from November says 54. Find out which is right. Not compared with the older build.
- [ ] `kotor_soak_ui` measures process memory and goes over its limit now and then under load. The engine's own heap grows the same small amount in every run, 18 KB per cycle.

## KOTOR I

- [ ] Reproduce the opening through the Vulkar workshop without relying on temporary checkpoint files. Verify a fresh save and reload at each handoff.
- [ ] Resolve the low-health party's Kandon fight on the branch that keeps faith with Gadon. On the other branch, continue from the Lower City after accepting Kandon's offer. Verify access, race outcome, Bastila recruitment and party state.
- [ ] Check when the original game fires player death callbacks. The engine dispatches both on knockdown. Seventeen Taris module headers name hooks missing from the checked installation. Test recovery with one surviving companion, a full wipe, reload and a module change.
- [ ] Carry the same party through the Sith base, estate, hangar, turret battle and Jedi training. Check map access and the first departure from Dantooine.
- [ ] Complete Kashyyyk, Manaan, Tatooine and Korriban. Check Star Map counts, alternative orders and the Leviathan interruption. Verify the rescue party, inventory and travel state after escape.
- [ ] Reach the Unknown World and the Star Forge from that run. Verify both endings, credits and return to menu. Record rendered checks alongside script results.
- [ ] Check `actionBarkString` (`engine/src/game/ScriptActions.cpp`): it reads argument 0 as the string reference, but `k_plev_corpse1` passes an object there and the reference second.
- [ ] Compare Force powers with the original by eye and ear. Only the rules have been checked.
- [ ] Settle when a creature counts as an enemy. `isEnemy` in `ScriptCombat.cpp` uses a standing of 10 or less, the script action `GetIsEnemy` uses below 50. Read both in the original.
- [ ] `SetLightsaberPowered` stores a state nothing draws.
- [x] Mount order of module archives: settled from the executable (K1 0x004c4150), the notes and the Python tool are corrected. The C++ engine still differs: it searches the area RIM too late and beside a `.mod`, skips `global.rim`, and chooses between TGA and TPC differently. The Rust engine follows the original.

## KOTOR II

- [x] Verify Steam build 817494 and the executable hash against the K2 profile. Load 001EBO, 002EBO and 007EBO in an isolated test.
- [ ] Check the 001EBO intro from module entry, including journal state, the two scripts on entry 3, T3 control and the sensor droid container heartbeat. Require zero script failures before advancing.
- [ ] Load every K2 module without a script failure, and list the script actions only K2 has.
- [ ] Give K2 its own save root and refuse a K2 campaign start until its rules are in.
- [ ] Implement and test original K2 save loading and writing separately. The current profile supports original saves only for K1.
- [ ] Rules: classes and prestige classes, feats, powers, skills, character creation and level-up.
- [ ] Companion influence, crafting and the upgrade workbench.
- [ ] Run the prologue and Peragus from a new character. Test party changes, dialogue, script actions and save round trips, then extend through Telos and the rest of the campaign.

## After gameplay verification

- [ ] Drive the remaster's time of day from the game clock. Only input scripts move it, so Dantooine's two exteriors disagree by 66 minutes.
- [ ] The launcher uses GPUI and its many outside packages, against ADR 0007. Decide what replaces it.
- [ ] Ship the scene settings with the engine and offer Classic or Remaster in the launcher.
- [ ] Verify Dantooine time progression, moving clouds, water, grass, shadows, saber lighting and camera continuity during play.
- [ ] Verify replacement cinematics and travel transitions, including cancellation, skipping and recovery from failed loads.
- [ ] Profile the verified routes from a clean checkout before selecting optimizations. Set frame time, memory and load time targets for a reference and a minimum PC.
- [ ] Release packaging: reproducible build, runtime libraries, shaders, notices and installer. The licence and release blockers are in [the legal review](docs/LEGAL_REVIEW.md).

## Backlog

Much later, not part of the stages above.

- [ ] Play both campaigns with the big community mods: the K1 Community Patch and the K2 Restored Content Mod (TSLRCM).
- [ ] DLSS and XeSS upscaling. This PC can't test them properly.
- [ ] Camera and timeline tool, for remaking the pre-rendered cutscenes in the engine.
- [ ] Multiplayer: decide once both games are playable.
