# Dynamic VFS verification

The five-pass order, first-hit precedence, intra-pass archive order, Override shadowing and the
texture-quality → pack mapping, measured with Frida hooks on the original process.

## Five-pass order (verified)

Every resource lookup runs the same pass sequence. The pass arguments are a list head plus a
filter; the two ERF-tagged passes share one list and differ by filter. The result is the
**earliest hit**.

| step | list (relative) | filter | tier |
|---:|---|---:|---|
| 1 | `...cc` | 0 | directories (`Override`, streams, movies) |
| 2 | `...d0` | 1 | ERFs tagged 1 (`patch.erf`, `Override/textures.erf`) |
| 3 | `...d4` | 0 | RIMs (module `_a/_adx/_s`, `global.rim`, menus) |
| 4 | `...d0` | 2 | ERFs tagged 2 (module `.mod`, saves, `lips`, `players`, TexturePacks) |
| 5 | `...c8` | 0 | `chitin.key` + BIFs |

Resrefs are 16-byte ASCII, case-insensitive.

## Override shadowing (verified)

`border2` (TPC, type 3007) is in `swpc_tex_gui.erf`. At quality 2, passes 1–3 miss and pass 4 hits
the GUI pack. With an identical `Override/border2.tpc`, the game opens `.\Override\border2.tpc` and
pass 1 hits instead. A loose Override resource of type 3007 is indexed under the TPC extension.

## Boot loaders

The loader object's archive name is a CExoString at **`this+0x20`**.

| order | loader | archive |
|---:|---|---|
| 1 | key | `HD0:CHITIN` |
| 2 | ERF | `OVERRIDE:textures` (optional tag-1 `Override/textures.erf`; absent in retail, empty table) |
| 3 | ERF | `HD0:patch` |
| 4 | RIM | `RIMS:GLOBAL` |
| 5 | ERF | `TEXTUREPACKS:swpc_tex_tpa` (selected tier) |
| 6 | ERF | `TEXTUREPACKS:swpc_tex_gui` |
| 7 | RIM | `RIMS:MAINMENU` (when the menu activates) |
| 8 | RIM | `RIMS:CHARGEN` (after New Game) |

The engine probes `.mod`, `.nwm`, and `.sav` siblings for each texture pack before the `.erf`.

## Order inside a pass (last added is searched first)

* **Pass 1:** all four loose directories held `border2`/3007; `AddKey` order was Override,
  `HD0:MOVIES`, `HD0:STREAMWAVES`, `HD0:STREAMMUSIC`, and the lookup returned `HD0:STREAMMUSIC`.
* **Pass 2:** `Override/textures.erf` loads first and `patch.erf` second, so **`patch.erf` is
  searched first**.
* **Pass 3:** `MAINMENU.rim` beats `GLOBAL.rim`; `_s` beats `global.rim`.
* **Pass 4:** save nested ERF > `.mod` > `LIPS:localization` > `HD0:players` > texture packs;
  `swpc_tex_gui` beats the quality tier.

## Texture quality → pack (verified)

| `Texture Quality` (ini) | pack opened | `gui` pack |
|---:|---|---|
| 2 | `swpc_tex_tpa.erf` | always loaded |
| 1 | `swpc_tex_tpb.erf` | always loaded |
| 0 | `swpc_tex_tpc.erf` | always loaded |

Only the selected tier plus `swpc_tex_gui.erf` is opened.

## Duplicates, `.mod`, saves, loose directories

* **Duplicate key inside one archive: first entry wins** (ERF, RIM, `.mod`); the second `AddKey`
  returns 0 and the duplicate is never read. A duplicate appended to `chitin.key` also loses to the
  first record.
* **`.mod` vs RIM:** when a `.mod` is present it is mounted *instead of* `_s.rim`. A mounted RIM
  (`rims/global.rim`) beats `.mod` because pass 3 precedes pass 4. `.mod` beats
  `lips/localization.mod`.
* **Save vs module:** the save's nested module ERF loses to the module `_s` RIM for a stored key,
  but beats `.mod`. A save only shadows resources it stores.
* **Save-nested duplicates** are dropped when the save is converted: a nested `m12ab.sav` with a
  duplicate at index 3 (4 entries) became `currentgame/m12ab.rim` with 3. The converter is not
  instruction-traced.
* **Loose directories are flat, one level.** `FindFirstFile*` scans `.\override\*.*`,
  `.\MOVIES\*.*`, `.\STREAMWAVES\*.*`, `.\STREAMMUSIC\*.*` once each and never enters a child
  directory. `MOVIES` honours its ini alias; `streammusic`/`streamwaves` use HD0 root paths and
  ignore their aliases.
* **Enumeration order is the OS order** (NTFS name order); the engine does not sort.
* Reported by community sources: a loose `.wav` in `streamwaves/` can beat Override on the first
  launch, and Override moves to the head after a game start or load.

## Filesystem and registry

* Game data opens are read-only (`GENERIC_READ`, `OPEN_EXISTING`). The engine rewrites
  `.\swkotor.ini` in its working directory; a run has appended `RefreshRate=60`, `Height=1200` and
  `Width=1600` to it. Run from a profile copy, not the install.
* The only KotOR registry key is `HKLM\SOFTWARE\WOW6432Node\BioWare\SW\KotOR` (`path`,
  `flavour=Retail`, `LastInstalledVersion=1`, `language=0`).
