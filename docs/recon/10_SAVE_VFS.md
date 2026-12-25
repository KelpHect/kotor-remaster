# Save containers and engine save acceptance

The container layout and state ownership are in `02_TECHNICAL_NOTES.md` §7, byte layout in
`21_SAVE_BYTEPARITY.md`, VFS rules in `08_VFS_DYNAMIC.md`.

## Tools

`tools/resources/`: `kotor_archive.py` (ERF/MOD/SAV, RIM, BIFF, KEY), `kotor_gff_write.py`,
`kotor_save.py` (parser, validator, semantic writer; refuses to write inside a game install),
`kotor_vfs.py` (five-pass resolver), `build_dynamic_probes.py` and `vfs_measure.py`.

BIF resource ids are full resids for nonzero BIF indices (`gui.bif` ids are `1048576+`), not just
the low 20-bit table index.

## Lookups on the reference install

| key | winner |
|---|---|
| `1280x1024back` (3007) | pass 2 `patch.erf` |
| `m12ab` (2012) | pass 3 `m12ab.rim` |
| `k_pebo_skybox` (2010) | pass 3 `m12ab_s.rim` |
| `acbonus` (2017) | pass 3 `global.rim` over pass 5 |
| `3dgui_a00001` (3007) | pass 4 `swpc_tex_tpa.erf` |
| `actions` (2017) | pass 5 `chitin.key` |

## Retail loading under Mesa and modern drivers

* `FUN_0047a2c0` calls `glGetString(0x8874)` (`GL_PROGRAM_ERROR_STRING_NV`) and dereferences the
  result without a null check. Mesa returns NULL and the engine faults at `0x0047a2ce`; an ATI
  driver faults inside the same query.
* `gluScaleImage` (`GLU32.dll+0xf94a`, from `gluBuild2DMipmaps`) faults on a 256×256
  `GL_LUMINANCE_ALPHA` image; the engine call site is `0x423e7c` in `FUN_00423d80`.
* With `Frame Buffer=1` the load transition creates a 120×120 offscreen target and Mesa's
  `wglMakeCurrent(pbufferHDC, ctx)` fails, leaving the main thread contextless (`GL_VIEWPORT` 0×0,
  loop in `FUN_00423d80`). Set `Frame Buffer=0` (`16_WINDOWED_1280.md`).
* The screenshot resampler `FUN_0045dad0` faults at `0x0045db21` under Mesa while writing
  `Screen.tga`; the save data is unaffected (`tools/harness/thumb_shim.py` replaces it).

With these worked around, a retail save loads to the HUD at 1280×720, F4 quicksave writes
`000000 - QUICKSAVE` and F5 reloads it.

## Third-party saves

Two downloaded slots (`FlorianGG/savesKOTOR`, commit
`cf2803839f789bbf149fc0a1b848998714d8c5ee`; modules `unk_m41ab`/`unk_m41ad`, 9 nested modules) each
parse with 0 errors and warn about a missing party-leader flag and six absent/empty module tags; the
autosave also lacks `SAVEGAMENAME`. It is not proven that they are unmodified retail output.

## Open items

* Not exercised: manual saves from the in-game menu, saves in other modules, and loading in a fresh
  process a save produced this way.
* Unexplained: a vanilla `END_M01AA` save rendered a static space frame with no HUD (with sound
  disabled the load stalled at about 20%), and the modded downloads reach a full loading bar but
  never leave it. Neither is a parsing failure.
