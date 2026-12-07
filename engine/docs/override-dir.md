# --override-dir: extra Override folders (Remaster only)

`--override-dir <dir>` (repeatable; later folders win; `KOTOR_OVERRIDE_DIRS`, ';' separated, entries come first)
adds read-only folders that act as the game's Override folder, outside the install. They beat the game's Override,
the module RIM, patch.erf, the texture packs and the BIFs. Nothing is written to the game folder.

- Purpose: user-approved community texture packs, used only for blog captures. Never committed or redistributed.
- Types: TPC (mipmaps, cube maps), TGA, TXI, MDL/MDX, ARE, VIS, and any other resource the engine reads by resref.
  A loose TGA beats a TPC that lives in an archive; with both loose, TPC wins. A pack TXI replaces the TXI embedded in a
  shipped TPC; a pack TPC keeps its own.
- A folder may be the pack root: an `Override` subfolder inside it is used.
- Remaster only: without `--remaster` the folders are ignored (Classic stays identical to retail; the log says so).
- `--override-max-size <px>` (default 2048): larger pack textures are box-filtered down; a 1200 MB per-scene
  budget for pack textures shrinks further when exceeded.
- Credit log: at exit the run writes `override-resources.txt` (type, resref, file; one line per resource, once) to the
  `--input-script-out` directory (else the `--screenshot` directory, else the working directory). The engine log
  also lists what each folder shadows in the loaded module and what was read.
- Sky: the pack's sky-room models and textures load like any other override (Kexikus: m14aa_01h, m18aa_01a/05a,
  m41aa_02d, LDA_/LTA_/LUN_ sky textures). With such a dome in place it is drawn by the existing sky-room path; a
  hybrid dome under the procedural sun, moons and haze is a separate task.
