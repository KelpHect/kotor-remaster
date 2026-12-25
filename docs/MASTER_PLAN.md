# KotOR 1:1 Reimplementation — Architecture Plan

For current release criteria and priorities, see the [campaign plan](../plan.md) and [open work](../todo.md).

Target artifact: user-owned KotOR 1.0.3.0 build, SHA-256 `0290889e…74e6`.
Companion docs: `recon/01_ARTIFACTS.md`, `recon/02_TECHNICAL_NOTES.md`,
`recon/03_GFF_COORDINATES.md`, `adr/0001-runtime-and-renderer.md`,
`adr/0002-coordinates-and-render-features.md`, `adr/0003-distribution-and-install-model.md`,
`tools/README.md`.

## 1. Thesis

KotOR is a data-driven engine plus content. The executable is a 3.4 MB x86 codebase
(OpenGL, Miles, Bink, win32); the world, dialogue, items, creatures, rules tables, and most
gameplay logic live in BIF/RIM resources, 2DAs, GFF templates, and ~12.6k compiled scripts
(1,774 of which ship with source). A 1:1 rebuild therefore does **not** mean re-authoring the game.
It means:

1. Fully map the executable's behavior and interfaces with evidence.
2. Write a new runtime that consumes the user's original data and reproduces that behavior.
3. Prove parity continuously against the original with differential tests.

Decompiling "the entirety" of the executable is a finite, automatable task. Achieving 1:1
behavior across all 117 areas is a long verification program. This plan separates those two
truths so neither is underestimated.

## 2. Scope and definition of 1:1

In scope:
- All shipped data: base BIFs, 234 module RIMs, 12 global RIMs, `patch.erf`, four texture-pack ERFs
  (11,452 TPC), loose audio/video/LIP files, the 49,265-entry TLK, and saves.
- All 117 module identities, 1,167 DLGs, 1,958 creature templates, 1,784 placeables, all items,
  all 2DAs, all scripts, GUI screens, cutscenes, minigames.
- Engine behavior: rendering, audio, input/camera, resource VFS, object model, script VM and
  772 engine actions, combat, party, inventory, dialogue, journal/quests, transitions, save/load, mods.
- Platforms: Windows first; Linux/Steam Deck via SDL3 + Vulkan.
- Save and mod compatibility: original saves load; Override and 2DA/TLK patch workflows work.
- Distribution: a standalone engine + launcher reads a user-owned KotOR install in place; the
  original `swkotor.exe` is not required, the install is not modified, assets are never shipped or
  downloaded, and caches live outside the install. See ADR 0003.

Out of scope for the engine: distributing game assets, DRM circumvention or ownership checks,
re-authoring content, online services (K1 has none), and using GPL prior-art code inside a
differently licensed engine.

Fidelity levels, tracked separately:
- **F0 Data parity** — every resource parses, validates, and round-trips.
- **F1 Mechanical parity** — scripts, actions, state machines, rules, and RNG produce the same outcomes.
- **F2 Presentation parity** — Classic renderer/audio/camera/timing match within documented tolerances.
- **F3 UX parity** — menus, GUI, input, tooltips, accessibility options.
- **F4 Bug parity** — Classic mode reproduces known original bugs by default; optional "fixed" mode.
- **F5 Mod parity** — Override, patcher-style 2DA/TLK merges, widescreen and texture packs.

## 3. Ground truth (verified)

| Fact | Value |
|---|---|
| Executable | PE32 i386, image base `0x400000`, entry `0x6fb38d`, 3.39 MB `.text`, no `.bind`, no Rich header |
| Imports | OpenGL32, GLU32, DInput8, MSS32 (Miles), BinkW32, win32 core |
| Base resources | 25,836 in 26 BIFs (KEY/BIF reconciliation exact) |
| Module resources | 234 RIMs = 117 area pairs, 20,575 entries, 71,421,011 bytes |
| Global/patch/textures | 12 global RIMs (1,936), `patch.erf` (97), four texture ERFs (11,453), ~59,897 resources pre-dedup |
| Strings | `dialog.tlk` V3.0, 49,265 entries |
| Scripts | 1,784 NCS + 1,774 NSS in base; 10,863 NCS in modules; **772 actions, 772 handlers mapped** (774 writes) |
| Binary | 10,849 internal functions + 350 external imports, all internal functions decompiled (`recon/14`) |
| VM | NCS big-endian, 13-byte header, opcodes 0x01–0x2D; table verified; dispatcher `0x0052c0d0` (bound 772, null `-2002`) |
| Coordinates | RH Z-up, 1 unit = 1 m; IFO ground point + unit 2D dir; WOK world-space; MDL WXYZ; Bearing radians, `R_z(+B)` |
| Key content | 117 ARE/GIT/IFO, 2,832 MDL + 2,832 MDX, 5,601 TGA + 5,615 TXI, 1,554 WOK/DWK/PWK, 1,167 DLG, 209 2DA, 84 GUI, 1,928 WAV, 16 SSF |
| Loose media | 61 Bink movies (579 MB), 119 music streams (191 MB), 970 sound streams (115 MB), 13,799 waves (553 MB), 642 MB texture packs |

Resource type IDs were verified by reading payload magic; see `recon/01_ARTIFACTS.md`. Every binary
claim cites the SHA-256 of the build it was read from.

## 4. Strategy

### 4.1 Evidence first
Every RE claim carries: target SHA-256, Ghidra project/version, address, function/body hash,
decompiler-text hash, claim, confidence, and test/evidence link. Unproven statements are written
as open questions, never as facts. These follow the existing RE workflow rules.

### 4.2 Clean-room separation
- **Spec lane** reads decompiler output/runtime and writes behavioral specifications, tables, and
  fixtures in project-owned words. Decompiled text stays in a quarantined evidence store.
- **Implementation lane** writes engine code from specs and tests only. No copied pseudocode,
  identifiers, comments, or structure; no GPL code.
- Reusable ground truth: MIT-licensed Kaitai format specs (OpenKOTOR) with attribution.
  GPL/LGPL tools (xoreos-tools, PyKotor, reone, kotorblender) run as external oracles only.
- Contributor provenance and a taint log are mandatory. Legal review before any public release.

### 4.3 Data-driven runtime
Load the user's data at runtime. Never bundle, download, or commit
assets. Preserve original 32-bit integer/float semantics, unknown GFF fields, and resource
precedence (measured order in `recon/08` and `recon/10`).

### 4.4 Original as oracle
The original executable is the behavioral reference. Capture file I/O, VM action calls, RNG,
combat rounds, save state, OpenGL calls, and screenshots under controlled scenarios. The new
engine must match state and outcomes; rendering matches within tolerance via the Classic backend.

## 7. Architecture summary

- **Runtime:** original C++23, SDL3 platform/input/audio, custom object/simulation model, fixed tick.
- **RHI:** Vulkan 1.4 primary, core 1.4 features with feature detection and 1.3 floor; OpenGL 4.5
  reference/fallback; D3D12/Metal later behind the same interface. See ADR 0001.
- **Render paths:** Classic (2003 fixed-function emulation, oracle) and Remaster (optional modern
  effects), sharing scene data; no GPU API in gameplay code.
- **Data:** VFS with original precedence; schema-driven GFF; typed 2DA/TLK; original saves.
- **Scripts:** independent NCS VM with an action registry generated from the verified action table;
  fixed-step timers; explicit RNG streams.
- **Determinism:** int32/float32 semantics, ordered event queue, stable IDs, deterministic path
  tie-breaks, no engine physics/navmesh, no fast-math.
- **Tooling:** Ghidra exports → SQLite evidence DB → specs → engine tests; ImGui inspectors;
  headless replay and diffing. The runtime uses no Python.

### 7.1 Asset pipeline

- The runtime reads the install directly, with `Override/`, MOD/SAV and mod files layered over it.
  Never mutate the install; never commit assets.
- TPC: 128-byte header, alpha-test float, gray/RGB(A)/DXT1/3/5, mips, cubemap faces, TXI appended.
  Some WAV SFX carry a ~470-byte prefix before `RIFF`; always probe signatures.
- MDL/MDX: no magic; 12-byte header; offsets exclude the header; 30 FPS animations, 4-weight
  skinning, hooks, lights, emitters, supermodel inheritance.
- Coordinates: the source and the runtime are right-handed Z-up. The map compiler
  (`tools/mapcompile`) maps to Y-up as `(x, y, z) → (x, z, -y)` with conjugated quaternions (ADR 0002);
  never swap axes alone (winding flips).
- Preserve original winding, normals, UV orientation, vertex colors (BGRA), alpha test/blend, and
  lightmap/vertex-lighting gamma behavior for the Classic path.
- BWM: triangles carry surface IDs, adjacency, perimeter, AABB; do not retriangulate. Navigation
  uses `surfaces.2da`, PTH and walkmesh line-of-sight. PTH uses the shipped key `Path_Conections`.
- Texture packs A/B/C have identical resrefs (3,294 each); `Texture Quality` 2/1/0 selects
  tpa/tpb/tpc.

### 7.2 Dynamic analysis

- The 1.0.3.0 build has no `.bind` section and no `steam_api` import, a fixed base `0x400000`,
  RELOCS_STRIPPED and is not Large Address Aware. Address tables are keyed to the exact SHA-256
  plus prologue self-tests; never reuse offsets across builds.
- The MSVC LCG RNG is at RVA ~`0x2FC451` in this build (verify by pattern).
- RenderDoc is unsuitable for its legacy GL; use a 32-bit apitrace build and Mesa llvmpipe for
  reference captures.
- Hook the single NWScript action dispatcher rather than 772 functions. Run one instrumented game
  process at a time.
- Bit-exact full-game replay is not realistic; compare semantic state, saves and perceptual captures
  from fixed saves, fixed config, recorded RNG and a virtual clock.
- Never patch or remove DRM. If a wrapped build is ever analyzed, observe only a legitimately
  running process and do not distribute circumvention tooling.

### 7.3 Coordinates, map compilation, render features

- Coordinate contract: ADR 0002, `recon/03` and `recon/04`. Vulkan clip-space Y/depth/winding
  adjustments live in the RHI/projection layer.
- Map compiler (`tools/mapcompile`): validates each area's original data and hard-fails on inverted
  winding, bounds/connectivity problems, bad lightmap UVs, or misplaced anchors.
- Classic mode: original fixed-function pipeline, lightmaps, stencil shadows, alpha/fog, GUI.
  Remaster mode: re-baked static shadows/AO, dynamic shadow maps, optional RT shadows/reflections,
  high-res textures, HDR/post, FSR/DLSS/XeSS-class upscaling. It shares data/simulation and never
  affects saves or outcomes.
- Vulkan 1.4 is the API; RT needs `VK_KHR_ray_query`/`ray_tracing_pipeline` and capable hardware;
  FSR is a pinned AMD SDK integration with depth/motion vectors. Raster fallback is mandatory.

### 7.4 Save/load and VFS

- `SAVEGAME.sav` is an ERF (MOD V1.0) containing one nested `<module>.sav` ERF (type 2057) per
  visited module, plus REPUTE, AVAILNPCn, INVENTORY. Each module save holds Module.ifo, Module.are,
  Module.git. Sidecars are savenfo.res, PARTYTABLE.res, GLOBALVARS.res, Screen.tga; autosaves omit
  the screenshot and add pifo.ifo. All are GFF V3.2.
- State map: IFO entry/clock/player list; GIT live objects and cameras; ARE static data; PARTYTABLE
  roster/gold/journal; GLOBALVARS positional arrays; equipment/inventory in snapshots. The load trap
  is `UseTemplates=0`: saved GIT objects are flattened and must not be re-templated.
- VFS precedence is five passes, first match wins: directories (Override, stream audio, movies);
  ERFs tagged 1 (patch.erf); RIMs (module _a/_adx/_s, global, menu); ERFs tagged 2 (module .mod,
  saved module state, lips, players, TexturePacks); then chitin.key/BIFs. Last-added table is
  searched first; first duplicate `(resref,type)` wins; resrefs are 16-byte ASCII, lowercased.
- A save only shadows resources it actually stores. The measured order is in `recon/08` and
  `recon/10`.
- Save/load anchors: `CSWSModule::SaveModuleStart/Finish`, `StallEventSaveGame`, `DoPCAutosave`,
  `CERFFile::ImportFiles`; load via `LASTMODULE`, `CopyGameToFutureGame`, `LoadModuleStart`.
  Hazards: external `<module>.rsv` shadowing, corrupt `EventQueue`, mod removal dangling resrefs.
- TSLPatcher-compatible mods append 2DA rows/TLK strings and preserve indices; whole-file
  replacements break old saves. Test Override vs RIM vs patch vs TexturePack ordering, duplicate
  keys, case variants, two stacked patcher mods, and a synthetic save round-trip.

## 9. Verification program

| Layer | Method | Pass criteria |
|---|---|---|
| Formats | Parse every resource; round-trip; cross-check with independent oracles | 100% parsed; byte/semantic round-trip; zero unhandled types |
| VFS | Discriminating duplicate resources across Override/RIM/ERF/BIF/texture packs; hook the resolver | Observed precedence matches the five-pass model; texture quality mapping known |
| Install | Clean/partial/modded/localized installs; validation and cache invalidation; read-only check | Clear diagnostics; cache keyed by install; original folder unchanged |
| Transforms/map compile | Landmark fixtures, quaternion/pivot/bind-pose tests, walkmesh/path tests, projection tests, map validator | Exact placements/headings; clean map reports; Vulkan projection proven |
| Render features | Classic vs Remaster captures; RT/FSR on/off; hardware fallback | Classic parity; Remaster no gameplay divergence; raster fallback works |
| VM | Opcode/action traces vs original on synthetic + shipped scripts | Exact semantic trace on corpus; zero unimplemented actions |
| Simulation | Scenario replay, state hashes, save diffs, RNG sequences | Same outcomes/state within documented tolerance |
| Rendering | Fixed camera/tick captures; SSIM/pixel diff; Vulkan vs GL parity | Thresholds per scene class; no gameplay divergence |
| Audio/video | Stream hashes, sync markers, event logs | Correct clip, timing, volume/3D placement |
| Saves | Original→new→original round-trip; field-level diffs | Loads, preserves progress, no corruption |
| Mods | Curated corpus (Override, 2DA/TLK patches, textures) | No regressions vs original behavior |
| Performance | Frame/load budgets on reference hardware | Stable frame time; faster loads than original |

Golden corpus: all scripts, all 117 areas, all DLGs, representative combat encounters, every menu,
every item/creature template, all minigames, all save types, localization.

## 14. Decisions

1. Engine core: custom C++23 + SDL3 + Vulkan 1.4, OpenGL 4.5 reference backend (ADR 0001).
2. Classic stays selectable; Remaster features are opt-in.
3. Release posture and license are open: `LEGAL_REVIEW.md`, `LICENSE_PROPOSAL.md`.
4. Remaster features priority: high-res textures/HFR first; re-baked/dynamic shadows next; optional
   RT and FSR-class upscaling after. Classic remains selectable.
5. RT/FSR hardware floor: which GPU/driver tiers are supported, and whether RT is opt-in only
   (recommended: opt-in with raster fallback).
6. Ownership verification: **none now**. A future distribution variant could add an optional
   Steamworks entitlement check in a separate launcher/policy layer; it requires a Steam dev
   account, has offline/other-store implications, and is explicitly out of scope until a product
   decision. See ADR 0003.

## 15. References and prior art

- Kaitai format specs (MIT): https://github.com/OpenKOTOR/bioware-kaitai-formats
- PyKotor (LGPL, tooling/oracle): https://github.com/OpenKOTOR/PyKotor
- reone (GPL, prior art / test index): https://github.com/seedhartha/reone
- KotOR.js (GPL, prior art): https://github.com/KobaltBlu/KotOR.js
- xoreos/xoreos-tools (GPL, oracles): https://xoreos.org/
- kotorblender (GPL, asset authoring): https://github.com/seedhartha/kotorblender
- Ghidra: https://github.com/NationalSecurityAgency/ghidra
- Frida: https://frida.re/ ; MinHook: https://github.com/TsudaKageyu/minhook
- SDL3: https://www.libsdl.org/ ; Vulkan: https://www.vulkan.org/
- FFmpeg Bink decoder: https://github.com/FFmpeg/FFmpeg
