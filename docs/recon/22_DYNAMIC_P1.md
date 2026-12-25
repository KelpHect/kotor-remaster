# 22 — Dynamic measurements

Observed on the windowed 1280×720 patched copy (`16_WINDOWED_1280.md`) with
`tools/harness/sprint1_hooks.js` and `sprint1_dynamic_run.py`. Addresses are VAs, image base
`0x400000`. Boot loader order is in `08_VFS_DYNAMIC.md`.

## 1. Loaded-save mount (module `tar_m02af`)

Loader events in order: `HD0:players`, `LIPS:tar_m02af_loc`, `LIPS:localization`,
`MODULES:tar_m02af_s`, `CURRENTGAME:tar_m02af`.

`tar_m02af`/2011 (`.mod` probe) misses all five passes; `module`/2014 hits `CURRENTGAME:`;
`m02af`/3003 (PTH) hits `MODULES:tar_m02af_s`; `m02af`/3000 and /3001 hit `HD0:CHITIN`;
`tar_m02af`/2057 hits `GAMEINPROGRESS:` then `CURRENTGAME:`. The engine's `MODULES:` index
enumerates every module RIM pair at load.

## 2. Fresh module (New Game)

Retail opens `modules\END_M01AA.rim`, `modules\END_M01AA_s.rim`, then
`currentgame\END_M01AA.rim` (static order: `23_BINARY_P1.md` §A).

## 3. Streamwaves and audio

`streamwaves/` is scanned once at boot and indexed into `HD0:STREAMWAVES` (`FindNextFile`: 1,144
entries of which 978 match `.wav`). Menu and in-game music open from `streammusic`. Type-4 sound
effects resolve from `RIMS:GLOBAL` (`gui_click`, footsteps `fs_metal_soft1/2/3`) and `HD0:CHITIN`
(`dr_lts02_open`); `computer_lp_04` is missing from retail. The first Endar Spire voice line opens
`.\STREAMWAVES\m01aa\tras02\nm01aatras02000_.wav`.

## 4. Dialogue camera

Controller ctor `0x62fed0` writes `+0xc4 = 0` (`0x630244`); the creation read at `0x6320c9` sees 0;
camera ctor `0x6bb670` (vtable `0x756ae8`) gets `+0x38 = 0` (`0x6bb6f8`). This fired during module
load, not inside a conversation.

## 5. Chargen PLAY

- The quick-character panel is `FUN_006f0390` (0x1360 bytes, allocated in `FUN_006eb420`; step
  counter `+0x135c`; `[panel+0x68]` is the chargen manager). PLAY is `0x6efd60` →
  `FUN_006eb320([panel+0x68])` → `FUN_006dbdf0(manager)`; the name dialog END_BTN and the step-6
  handler use the same `FUN_006eb320`.
- The other starter, `FUN_006eff80`, needs `ecx = [name_screen+0x68]`.
- Injected mouse and keyboard input does not activate the final PLAY control; the harness calls
  `FUN_006eb320` on the game thread.

## 6. Driver behaviour

- An ATI driver faults at `atioglxx.dll+0xAE71E7` in the first indexed draw of a new module
  (`glDrawElements` via `FUN_00425ab0`/`FUN_0046f900`). Mesa llvmpipe with `Disable Movies=1`
  survives the transition.
- F4 during the intro cutscene never reaches the save writer. After player control, Quick Save
  (action `0xDA`) reaches `0x420f20` with path `.\saves\000000 - QUICKSAVE\Screen`; the thumbnail is
  256×256, 24 bpp, 196,626 bytes.
