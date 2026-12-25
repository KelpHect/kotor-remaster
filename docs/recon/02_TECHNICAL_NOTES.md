# Recon 02 — Technical notes

Facts and constraints. Sources are linked at the end; confidence is noted where it matters.

## 1. Prior art

| Project | Stack / license | Coverage | How we use it |
|---|---|---|---|
| reone (+ modawan fork) | C++17, SDL2/OpenGL 3.3, GPL-3.0 | Modules, renderer, VM, dialogue, combat, saves | Behavioral reference and test index only; never copy code or prose |
| KotOR.js (KobaltBlu) | TypeScript/Three.js, GPL-3.0 | Browser/desktop client | Parser behavior and test ideas; external reference only |
| xoreos / xoreos-tools | C++, GPL-3.0 | Aurora engine and format tools; partial KotOR gameplay | External CLI oracles (GFF/ERF/NCS/TLK); no linking |
| PyKotor / Holocron | Python, LGPL-3.0+ | Widest modern format library; no runtime engine | External oracle/CLI; LGPL obligations if ever distributed with the engine |
| OpenKOTOR Kaitai specs | Kaitai, MIT | GFF, ERF, MDL, DLG, NCS, BWM, etc. | Reusable format specifications with attribution |
| kotorblender | Python/Blender, GPL-3.0 | MDL/MDX import/export, LYT/PTH, lightmaps | Asset authoring and conversion oracle |
| KotOR-Unity / NorthernLights | C#/Unity, GPL/AGPL | Incomplete | No direct reuse |
| Apeiron | UE4 fan remake, closed | Shut down by Lucasfilm (2018) | Risk evidence, not a technical source |

## 2. Format facts

### Containers

KEY, BIFF, RIM and ERF layouts are in `01_ARTIFACTS.md` §3.

- **NCS** is **big-endian**, unlike every other format: `NCS V1.0` + `0x42` + u32 size.

### Data formats

- **GFF**: V3.2 only. Wire layout in `03_GFF_COORDINATES.md`. Top-level struct type `0xFFFFFFFF`.
  Field type 16 = Orientation (4 floats), 17 = Vector (3 floats), 18 = StrRef; community docs
  sometimes invert 16/17. Preserve unknown fields and struct IDs.
- **2DA**: K1 ships binary `2DA V2.b` (`05_2DA.md`); ASCII V2.0 is also valid. Empty cell is not
  `"****"`; row label is not necessarily the row index.
- **TLK**: V3.0, 20-byte header, 40-byte entries (flags, 16-byte sound resref, volume/pitch
  variance, text offset/length, float sound length).
- **SSF**: KotOR V1.1 is 28 StrRefs with no filename table; do not use the NWN layout.
- **LIP**: `LIP V1.0`, float duration, u32 frame count, then `(float time, u8 viseme 0–15)`.
- **TPC**: 128-byte header; data size (0 = raw), alpha-test float, width/height at 0x08/0x0A,
  encoding at 0x0C (1 gray, 2 RGB/DXT1, 4 RGBA/DXT5, 0xC BGRA), mip count at 0x0D; TXI text is
  appended after mip data (compute the offset, do not scan). RGB vs DXT is told apart by data
  size, which counts 16 bytes even for a level of one DXT1 block of 8. The first row is at V = 0. A height of six
  times the width is a cube map, its sides one after the other, each with its levels. When the size is larger than one
  level, it is that of a whole animation: `numx` by `numy` pictures one after the other, each with all levels.
  The original counts the bytes of all levels with sides that shrink to 0 instead of 1 (K1 `00712ff0`, K2
  `00945f20`). In a texture that has all levels and isn't square, the text then starts too early and its first
  line is lost: 15 textures of K1 and 26 of K2, among them grenades and stun batons, which lose their
  `envmaptexture`.
- **MDL/MDX**: no magic; the first u32 must be 0. K1 is detected from geometry-header function
  pointers. 12-byte file header, offsets exclude it. 30 FPS animations, 4-weight skinning, hooks,
  lights, emitters, supermodels. MDX layout in `15_MDX_LAYOUT.md`.
- **BWM** variants: 2016 = WOK (area), 2052 = DWK (door), 2053 = PWK (placeable); all carry
  `BWM V1.0`. Preserve triangles, surface IDs, adjacency, perimeter, and the AABB tree.
- **PTH** is GFF; the shipped key is `Path_Conections` (typo preserved).
- **TGA** (type 3) is the base-BIF texture format; **TPC** (3007) lives in the texture-pack ERFs
  and `patch.erf`.
- **WAV** SFX: some carry a ~470-byte prefix before `RIFF`; probe signatures, not extensions.
- **BMU** is MP3 with a `BMU` prefix. **BIK** is Bink 1; FFmpeg's decoder is a viable oracle.

### Legal/format sources
The BioWare Aurora PDFs are proprietary documentation mirrored for modding: read them, do not
redistribute. The MIT Kaitai specs are the reusable baseline.

## 3. NWScript VM and action table

- **K1 has 772 actions** (K2 877, NWN 848). The names are not stored in the executable; the action
  id is the declaration order in the shipped `nwscript.nss` (772 prototypes).
- `InitializeCommands` at **`0x0054c960`** (8,295 bytes) allocates `0xC10` = 772 × 4 at
  object+`0x0C`, zeroes it, writes 677 slots, and tail-jumps to `0x005cd2c0`, which writes 97 more.
  Total **774 writes / 772 unique slots**: id 156 `EffectTemporaryForcePoints` is written twice
  (the later `0x534340` wins); id 709 `GetNPCSelectability` is written twice with the same handler.
  Some store offsets print in decimal in Ghidra and slot 0 has none. Action 0 = Random,
  32 = ActionEquipItem, 77 = abs, 771 = YavinHackCloseDoor. There are 565 unique handler targets.
- **Dispatcher at `0x0052c0d0`**: checks id < 772, loads `[ecx+0xC][id]`, rejects
  null/out-of-range with `-2002` (`0xFFFFF82E`), then calls the handler with `(id, arg)`. The
  service vtable at `0x7450e4` holds `0x0054c960` at +4 and `0x0052c0d0` at +8.
- **NCS**: 13-byte header `NCS V1.0` + `0x42` + big-endian u32 size; all multi-byte values are
  big-endian. Opcodes `0x01–0x2D` (CPDOWNSP, RSADD, CPTOPSP, CONST, ACTION, arithmetic, jumps,
  JSR/RETN, DESTRUCT, SAVEBP/RESTOREBP, STORESTATE, …); `0x42` is a size pseudo-op. Type
  qualifiers: 3 int, 4 float, 5 string, 6 object, 0x10–0x13 effect/event/location/talent, plus
  binary and engine-struct pairs. Stack slots are 4 bytes; arguments are pushed in reverse; the
  callee pops them; non-void returns are pushed. Invalid object is `0x7F000000`. Every shipped
  `MOVSP` is negative. `DESTRUCT` operands are (size, offset, keep).
- Limits: a return stack of 128 entries (`005d17f0`), 8 scripts inside each other (`005d226c`) and
  131,071 instructions (`005d2bd0`, `005d45d0`). Scripts that start each other share all three, and
  the stack. Division by zero or a cell of the wrong type ends a script (`005d2bd0`), but not the one
  that started it. More rules are in `64_QUEST_TRACE.md` section 8.
- Decimal numbers are calculated with 53 bits (K1 sets the x87 at its start, `007017a8`, and nothing
  changes it) and rounded to 32 when they are stored. Random numbers come from `rand` of the C
  library (`006fc447`).
- There is no VM sleep. `DelayCommand` snapshots a script situation; `ActionWait`/`AssignCommand`
  use the action queue; `ExecuteScript` is nested and depth-limited. Hooks are ResRefs from IFO/ARE
  and object templates, not VM constructs.
- K2's machine (`006ff9f0`) runs the same byte code by the same rules. Two things differ: the action
  table, and the division of a vector by a number, where K1 doesn't round the inverse for `z`
  (`00437a90`) and K2 does (`0044b210`). There are no array/GETREF opcodes.
- The `swkotor1-reconstruction` repository matching this binary is likely derived material: use it
  only as an address cross-check, never as source or spec text.

## 4. Engine/rendering facts

- Original renderer: OpenGL 1.x-era fixed function, lightmapped static geometry, per-vertex
  lighting, stencil shadow volumes, alpha test/blend, fog, CPU/billboard particles. KotOR is
  CPU-scene-bound, not modern-GPU-bound.
- Coordinates are Z-up right-handed; conversion rules are in `19_MAP_COMPILE.md` §2.

## 5. Dynamic analysis notes

- Build: PE32 i386, base `0x400000`, entry `0x2fb38d`, no `.bind`, no `steam_api` import,
  RELOCS_STRIPPED, not Large Address Aware, sections `.text/.rdata/.data/.rsrc`.
- Frida supports ia32 attach/interception. RenderDoc does not handle this legacy GL path; use a
  32-bit apitrace and Mesa llvmpipe for reference captures.
- High-value hooks: the NWScript action dispatcher, resource manager (`CExoKeyTable`), input
  (`CExoInputInternal::GetEvents`), combat round (`CSWSCombatRound`), save/load, movie player,
  sound source. The assert strings in the binary provide anchors.
- RNG: MSVC LCG code near RVA `0x2FC451` (`imul 0x343FD`, `add 0x269EC3`, state `[eax+0x14]`);
  verify by pattern and prologue before hooking.

## 6. Game-system rules map

Ownership split:
- **Data-owned:** class tables, feats, skills, spells, item dice/properties, BAB/saves/defense,
  XP tables, encounter difficulty, camera styles. Parse and apply 2DA/GFF; do not hardcode.
- **Engine-side:** d20 attack vs Defense, critical confirmation, saves, damage application,
  deathblow/unconscious/party-wipe, XP split, difficulty scaling, merchant pricing, transitions,
  minigame framing.
- **Script-owned:** most Force effects (`k_inc_force`), dialogue traversal side effects, alignment
  and quest XP, encounter hooks, cutscene choreography.

Documented rules (high/medium confidence, from the manual and community sources):
- 30-point buy; scores cost 8/10/13/16 for 15–18; cap 18 at creation; +1 at levels 4/8/12/16/20.
  Skill caps: class L+3, cross-class (L+3)/2. Force DC = 5 + level + WIS + CHA. XP = 500·L·(L−1).
  Alignment 0–100, starts 50. Party gains 80% XP; three active party members.
- Combat: d20 + attack vs Defense (10 + armor + capped Dex + effects), natural 1/20 rule,
  threat confirmation, ×2 default crit, Fort/Ref/Will saves, armor Max Dex; difficulty scales
  final enemy damage by −50%/+50% on Easy/Difficult (round down).
- Round length is 3,000 ms (retail `004d5f70`). No initiative stat is documented. Hit-die and
  Force-point randomness are open RE questions.
- Merchants: UTM `MarkUp`/`MarkDown`/`StoreGold`/`WillNotBuy`/`StoreList`; rounding and theft
  handling need runtime measurement. K1 has workbench upgrades, not TSL-style crafting.
- Dialogue: DLG branch conditions/scripts, VO/Sound, camera angle, skippable, journal Quest/
  QuestEntry and XP; scripts drive alignment/quest/XP. LIP provides 16 visemes.
- Areas: ARE/GIT/IFO, UTT/UTD/UTE/UTW, transitions (`LinkedTo`, `TransitionDestin`, load screens),
  encounters (single/continuous, min/max, respawn/reset), camera lists; spawn timing is open.
- Minigames: Pazaak (fixed AI decks, 3 sets), swoop (3 tracks, gears, boost pads, laps), turret;
  Ebon Hawk serves as the hub. AI/RNG internals need measurement.
- Bug-parity candidates: Anywhere Menu Glitch, Displaced Load Zone, Spawn Warps, Hotshot,
  The Routine, Fake Level Up, item duping; vanilla Rancor double XP, Saul revive, Yuthura XP loop,
  Dak Vessar respawn. See `62_BUG_PARITY.md`.

## 7. Save/load and VFS precedence

### Save container

- Slot folder naming: `NNNNNN - NAME`; `000000 - QUICKSAVE`, `000001 - AUTOSAVE`, manual slots from
  `000002`. The folder is a staging directory during a save.
- `SAVEGAME.sav` is an ERF tagged `MOD V1.0`. It contains one nested `<module>.sav` ERF per visited
  module (resource type 2057), plus `REPUTE` (FAC), `AVAILNPCn` (UTC), `INVENTORY` (INV/UTI), and
  occasionally a stray PC.
- Each per-module save holds `Module.ifo` (IFO), `Module.are` (ARE), `Module.git` (GIT);
  NWM modules skip ARE.
- Sidecars: `savenfo.res` (NFO), `PARTYTABLE.res` (PT), `GLOBALVARS.res` (GVT, positional),
  `Screen.tga`. Autosaves add `pifo.ifo`, omit the screenshot, and put a loadscreen resref in
  `SCREENSHOT`. A failed unpack leaves an empty `CORRUPT.res` sentinel.
- All are GFF V3.2; ERF uses 24-byte keys and 8-byte resource records. Byte layout in
  `21_SAVE_BYTEPARITY.md`.

State ownership: module entry point/clock/tokens/player list in IFO; live creatures/doors/
placeables/triggers/encounters/stores/cameras in GIT; static area in ARE; party roster and
`PT_MEMBERS`/`PT_NPC_AVAIL`/`PT_GOLD`/journal in PARTYTABLE; globals in GLOBALVARS (900 bools,
500 bytes, 100 locations, 5 strings, positional); equipment/inventory inside the party/creature
snapshots; difficulty is the INI setting plus per-encounter `DifficultyIndex` resolved through
`encdifficulty.2da`.
Save lifecycle anchors: `CSWSModule::SaveModuleStart` / `SaveModuleFinish`,
`StallEventSaveGame`, `DoPCAutosave`, `CERFFile::ImportFiles`; load uses `LASTMODULE`,
`CopyGameToFutureGame`, `LoadModuleStart`. `UseTemplates=0`: saved GIT objects are flattened
snapshots and must never be re-templated from `.utc/.utd` files.
Known hazards: an external `<module>.rsv` shadows saved state with no provenance check; a cached
module IFO with a corrupt `EventQueue` can make the save unloadable; mod removal can leave dangling
templates/scripts; TSLPatcher-style appends preserve indices, whole-file replacements do not.
See `61_SPRINT14_CORRECTNESS.md`.

### VFS precedence

Five first-match-wins passes over key tables: directories, ERFs tagged 1, RIMs, ERFs tagged 2,
then `chitin.key` and its BIFs. The measured rules are in `08_VFS_DYNAMIC.md`; the module mount
order is in `23_BINARY_P1.md` §A.

## 8. Clean-room and license constraints

- Do not copy decompiled pseudocode, identifiers, comments, or structure into engine code.
- GPL-3.0 projects (reone, KotOR.js, xoreos, kotorblender) are behavioral references only.
  PyKotor is LGPL-3.0+; use it as an external tool unless LGPL compliance is acceptable.
- MIT Kaitai specs may be reused with attribution.
- No game assets, strings, meshes, textures, audio, or save data in the repository. Asset caches are
  local and gitignored.
- No DRM circumvention. Analysis is performed on a user-owned 1.0.3.0 build; if a wrapped build is
  analyzed, observe only a legitimately running process. Public release requires IP counsel and a
  neutral name/branding.

## 9. Sources

- Kaitai specs: https://github.com/OpenKOTOR/bioware-kaitai-formats
- PyKotor: https://github.com/OpenKOTOR/PyKotor
- reone: https://github.com/seedhartha/reone
- KotOR.js: https://github.com/KobaltBlu/KotOR.js
- xoreos / xoreos-tools: https://xoreos.org/ , https://github.com/xoreos/xoreos-tools
- kotorblender: https://github.com/seedhartha/kotorblender
- MDLOps: https://github.com/ndixUR/mdlops
- BioWare/Aurora specs mirror: https://github.com/xoreos/xoreos-docs/tree/master/specs
- Frida: https://frida.re/docs/stalker/ ; https://frida.re/
- MinHook: https://github.com/TsudaKageyu/minhook ; Detours: https://github.com/microsoft/Detours
- apitrace: https://github.com/apitrace/apitrace ; Mesa for Windows: https://github.com/pal1000/mesa-dist-win
- FFmpeg Bink: https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/bink.c
- Ghidra 12.1.4 docs: https://www.ghidradocs.com/12.1_PUBLIC/
- Torlack NCS spec (archived): http://web.archive.org/web/20040905133822/http://www.torlack.com/nwndata/ncs.html
- xoreos NWScript bytecode article: https://xoreos.org/blog/2016/01/12/disassembling-nwscript-bytecode/
- DeNCS: https://github.com/KotORPublicDomain/DeNCS
- nwnsc: https://github.com/nwneetools/nwnsc
- Vanilla KotOR script source corpus: https://github.com/KOTORCommunityPatches/Vanilla_KOTOR_Script_Source
- K1SE script-table extensions: https://www.nexusmods.com/kotor/mods/1852
- Reconstruction repo (derived material; address cross-check only): https://github.com/mattlgroff/swkotor1-reconstruction
- Rakata save deep dive: https://synchro.codeberg.page/rakata/internals/save_deep_dive.html
- Rakata resource system: https://synchro.codeberg.page/rakata/formats/resource_system.html
- Rakata save format: https://synchro.codeberg.page/rakata/formats/save/
- KSE: https://github.com/nadrino/kotor-savegame-editor
- TSLPatcher notes: https://deadlystream.com/topic/5188-tooltsl-patcher-tlked-and-accessories/
- Widescreen/INI context: https://www.wsgf.org/article/star-wars-knights-old-republic
