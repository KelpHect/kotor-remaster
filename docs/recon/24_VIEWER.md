# Recon 24 — Tools-side viewer

`tools/viewer/` is a stdlib-only viewer that reads the install read-only and renders areas
(top-down and perspective) and `.gui` screens to PNG plus a JSON summary with self-checks.

```bash
export KOTOR_GAME_DIR=<install>
python tools/viewer/area_viewer.py --out artifacts/viewer --modules end_m01aa tar_m09ab
python tools/viewer/gui_viewer.py --out artifacts/viewer --guis mainmenu maininterface
python -m unittest tools.tests.test_viewer
```

## Data facts (verified)

- `end_m01aa.rim` holds `m01aa` ARE and GIT and the `module` IFO; `end_m01aa_s.rim` holds the PTH.
- LYT/VIS/WOK/MDL/MDX live in the base BIFs (`layouts.bif`, `models.bif`).
- Base (non-lightmap) textures exist only as TPC in the texture packs (e.g. `lhr_wall01`);
  lightmaps are TGA in `lightmaps*.bif` (e.g. `m01aa_01a_lm1`). GUI textures are TPC in
  `swpc_tex_gui.erf` / `patch.erf`.
- TPC: the top mip starts at byte 128; encoding 2 is DXT1 and 4 is DXT5 when the data size is the
  compressed size; mips = log2(max(w,h))+1.
- MDL mesh header (node+80): face offset +8, face count +12, tex0[32] +88, tex1[32] +120, stride
  +252, vertex count | texture count<<16 +304, MDX block +324. Face records are 32 B with 3×u16
  indices at +26. MDX uv0 at +24, uv1 at +32.
- GUI GFF: root `CONTROLS` list; each control has `EXTENT` {LEFT,TOP,WIDTH,HEIGHT} in 640×480
  space, `BORDER`/`HILIGHT` {CORNER,EDGE,FILL} resrefs, `TEXT.FONT`, and type-specific structs.
  `mainmenu` has 13 controls, `maininterface` 102.
- m09ab (module `tar_m09ab`) has 3 rooms and 142 WOK triangles.

## Limits

No engine shading parity: affine texturing, no lighting, lightmaps, alpha test or culling; synthetic
top-down UVs; perspective camera fixed at the IFO entry; mip 0 only; no cubemaps, skinning or
animation; GUI text glyphs and `HILIGHT` are not drawn. Textures come from the gui and `tpa` packs
only.
