# Work queue

Use the [campaign plan](plan.md) for acceptance criteria. Record the starting checkpoint, inputs, outcome and unresolved failures for each route.

## Rust engine

The engine is being rewritten in Rust on Direct3D 12, for the graphics card only and without ray tracing. [ADR 0004](docs/adr/0004-rust-engine-direct3d12.md) has the decisions, the crate layout, and the proof each stage needs; [ADR 0005](docs/adr/0005-game-architecture.md) has the game side: how the world is stored, threads, and the interface; [ADR 0006](docs/adr/0006-content-tools-and-remastered-world.md) has content, tools that agents can use, animation, and the remastered world. There are two tracks, renderer (F, R) and game (G). In each, a stage starts when the one before it is proven.

To start: [crates/README.md](crates/README.md) has the commands and the rules for the code. [ADR 0007](docs/adr/0007-dependencies.md): no crates from crates.io, we write what we need or fork it after reading and optimising it. C or C++ only where Rust has no equal: DirectStorage, AMD's FSR SDK.

**Foundation**

- [x] Automatic checks on GitHub for every push: format, lints, build and every Rust test that needs no game files. Graphics tests use the software adapter there.
- [x] No crates from crates.io (ADR 0007). A test in `xtask` fails when one appears. The one fork, Microsoft's `windows`, is cut down to the calls we use and checked against Microsoft's headers (`forks/windows/NOTES.md` says how to add a call).
- [x] F1, device layer (`crates/ke-gpu`, `crates/ke-platform`): proven on the software adapter and on the RX 9070 XT (steady 180 Hz at 2560x1440, about 10 ms from input to display). A lost device or a panic ends in a message and a report with the driver's reason, the last work of the card and the log.
  - to look at once: variable refresh rate seems to be off in this monitor or driver; with it on, `--full-screen --cap 100 --frames 500` must log a refresh every 10 ms
  - a dump file of Direct3D appears only after a real GPU timeout; none has happened yet
- [ ] F2: job system, render graph with resource aliasing and enhanced barriers, command lists recorded on many threads, async compute: done and tested on the software adapter. Left: pictures without a window and timings as commands of `ke`; the graph's cost and the gain from async compute on the card.
  - `ke-reflect`: one description of every type, used by saves, replays, console, inspector, editor and file checks
  - `ke`, the command line and MCP server that let an agent drive the engine: describe, pictures without a window, picture comparison, timings, change and undo. Every later feature adds its commands
  - profiler with CPU and GPU time per pass, and debug views of every buffer the graph holds
  - shader hot reload in development builds: an edited shader shows in the running game
  - drawing size separate from display size in every pass, for dynamic resolution and FSR
- [ ] F3: GPU scene, meshlets and mesh shaders, GPU skinning, interface drawing, Classic frame: all in the running program, with fixed steps, record and replay, converted assets and content in layers. Left: comparing every area with the original (K1 was compared from one camera per area, K2 not at all), and speed tests from replays. Then the OpenGL renderer and the Linux builds go.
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

- [ ] Water system for both games, brought forward (`crates/ke-render/src/water`, [docs/remaster/water.md](docs/remaster/water.md)): in the Remaster of both games. Left: some areas of K2 to look at, and timings. Every sea, channel, pool, stream and waterfall is found from the games' files and drawn without a hand-made file; waves from a spectrum, colour by depth, reflections, foam and shore, caustics, wet ground, the view from below. The old engine had water in two areas only (`manm26ac`, `unk_m41aa`), and only with private scene files.
- [ ] R1, materials and light. `--remaster` shows it in both games: materials for 3,025 textures, light worked out from the lightmaps, lamps, probes, bloom, tone curve, exact fog, effects and grass. Compared in 17 areas: about as good as Classic, and in most of them hardly different. Now in work: areas with light and shadows of their own instead of the lightmaps, and relief for the textures. The bar is the old renderer's pictures of eight places. `crates/ke-render/README.md` has the frame and how the rest is split into lanes: shadows and occlusion first, then anti-aliasing with FSR, sky and weather, light on the screen, skin and cloth, detail of surfaces, HDR.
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
- [ ] R4, the remastered world. All scenes of both games are remastered fully, with things that weren't there before; the limits are the lore, the atmosphere of each planet, and that the game plays the same. It no longer waits for K1 to be finished (decided 27 December 2026).
  - [ ] The way for every planet and every scene, one after another: (1) collect how it is shown: SWTOR first, then KOTOR's own art, Legends, canon (for looking only, outside the repository); (2) a page in words, `docs/remaster/places/<planet>.md`, with what makes one want to live there, or shudder; (3) a plan of its areas like `docs/remaster/dantooine.md`; (4) build it, area by area, against the gate. After Dantooine comes the Unknown World (SWTOR's Rakata Prime: clear sea, beaches, palms, cliffs and ruins), then Tatooine, Taris, Kashyyyk, Manaan and Korriban, then KOTOR II's worlds.
  - Dantooine first, all eight areas of K1 down to the smallest thing. In work: scene files with the live editor, the sky, the plan of the place (`docs/remaster/dantooine.md`), our own models
  - a sky from physics: suns as real light sources with their glare, moons and planets as bodies with a surface of their own, clouds, stars, time of day from the game's clock
  - our own models and textures, made with Blender and Sculta from text sources in this repository
  - scene by scene, things of the original that deserve better than relief are reworked. The plan of each place marks which ones. Try it on one thing from start to end first, beside Classic:
    1. Sculta joins the loose pieces of the original into one closed mesh and gives it rounder forms and better edges. Outline, size, joints and the names that scripts and animations use stay; whatever moves takes over its bones and weights.
    2. [foil](https://github.com/codepawl/foil) lays out the new UVs, seams where nobody looks. It is a tool for making content, not a part of the engine: one version pinned, its code read before the first use, preferably its WebAssembly module.
    3. Blender carries the original's texture over to the new layout, so that every part has its old colour and drawing in the right place, and writes the layout, a mask of the parts and maps of edges and hollows beside it.
    4. An image model (ElevenLabs, or ChatGPT by hand) paints a better texture on that base. A folder per thing holds what goes in and takes what comes back under the same name. What it moved, blurred across a seam or invented is put right; writing, signs and faces are compared with the original.
    5. Normal, roughness, height and occlusion maps come from the finished texture and from the finer mesh, not from the image model.
  - decide before a release how such textures reach the player: they come from the original's art, so they stay out of this repository
  - open-world streaming: original areas joined into larger places without loading screens
  - geometry with continuous detail, as Nanite does it, for models with many triangles
  - physics: ragdolls, debris, ropes, loose props
  - visual scripting: node graphs stored as text, for scene logic, materials, animation and effects
  - crowds, wildlife and plants in an entity component system beside the game world

**Game**

- [x] G1: file formats and resource search order of both games. Every reader is also fed damaged and cut-off files, so that a broken mod can't crash the game. All 146,000 resources of both installs read; archives, 2DA and GFF files and the original's K1 saves are written back byte for byte. Not tried: an install in another language than English, and saves of K2.
- [x] G2: script virtual machine and action tables, separate from the game world. Every script of both games runs as on the C++ engine.
- [x] G3: rules, character sheets, items (`crates/ke-rules`), for both games, checked on all 3,700 creature templates. Open: K2's bonus to computer use.
- [ ] G4: areas, objects, pathfinding, actions, dialogue, combat, party, saves. All state in one `World`, objects by id. Every family is in place and tested with the files of both games. Every script action that a shipped script calls has a handler (`cargo test -p ke-game --test games installs -- --ignored` fails when one lacks it). Saves of K1 made by the original load and go on.
  - 9,791 of 9,916 recorded runs of scripts call the same as in the original at the first try. Chance or a lost save explains all but 13 of the others. Known and open: after a change of module, creatures begin to act about five seconds earlier than in the original; `crates/ke-play/tests/originals.rs` fails when more go another way
  - open: the camera of a defeat, blows and powers compared with the original side by side
  - developer console: go to any area, set a quest state, give an item, change the party
  - object inspector: click anything to see its state, action queue, effects and variables
- [ ] G5: the interface crate `ke-ui` with the front end, all screens and the heads-up display, minigames, movies, audio. K1's are in the program and tested there without a window: main menu, character creation, new levels, display, conversations, menu pages, shops, boxes, workbench, galaxy map, Pazaak, races and turrets. K2's have their own layouts, too: display, menu pages, shops, workbenches, character creation, Pazaak, galaxy map. Open: playing all of it in a window by hand, and listening to it. Controller support, key rebinding, keyboard-only navigation, interface scaling for 4K and ultrawide, HRTF, environment reverb and screen reader support belong here.
- [ ] G6: both campaigns from start to finish, with all quests and minigames.

The C++ engine gets no more fixes. It is known to be wrong in many places and stays only as a help for comparing until the Rust engine replaces it. What the original does is read from its executables with Hydralysis; docs/recon has what was learned.

## KOTOR I

The routes of `engine/tests/walk` run on the Rust engine without hands: 73 of 74 reach their end (27 December), most of them from a save, and with other dice 11 fail at least once. `ke check` writes the page that says how far each one gets and what every module lacks. All 117 modules run. The points below need one party that is carried through in one go, and a person who plays.

- [ ] The Endar Spire, then Taris to the escape, on both branches (Gadon and Kandon), with normal damage and without developer commands.
- [ ] Carry the same party through the Jedi training on Dantooine and the first departure. Verify a fresh save and reload at each handoff.
- [ ] Kashyyyk, Manaan, Tatooine and Korriban. Check Star Map counts, alternative orders and the Leviathan interruption. Verify the rescue party, inventory and travel state after escape.
- [ ] The Unknown World and the Star Forge from that run. Verify both endings, credits and return to menu.
- [ ] A new game with character creation for every class, and play with one surviving companion, after a full wipe, a reload and a module change.
- [ ] Compare Force powers, fights and conversations with the original by eye and ear.
- [x] Settled from the original: when a creature is an enemy (a standing of 10 or less; a friend from 90; K1 0x00537ce0), the mount order of module archives (0x004c4150), death scripts (`Mod_OnPlrDeath` for each member that goes down, `Mod_OnPlrDying` never), a new Jedi's 40 extra Force points (0x004fd490), how creatures find their way (docs/recon/73).

## KOTOR II

- [ ] Every module without a script failure. The script actions that only K2 has are listed in docs/recon/70, its changed systems in 71.
- [ ] The prologue on the Ebon Hawk with T3, then Peragus from a new character: party changes, dialogue, script actions and saves. Then Telos and the rest of the campaign.
- [ ] Influence, crafting, second weapon sets, forms, prestige classes and swoop racing as in the original.
- [ ] Load and write K2's original saves. The format was read from the executable alone: a save made by the original is needed to check it.
- [ ] The screens that only K2 has, with its own texts, colours and wide layouts: done but for details, not compared with the original in every state.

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
