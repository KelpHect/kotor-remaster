# m01aa geometry preview

`tools/geometry/preview.py` draws the first area (Endar Spire) top-down as SVG from LYT, WOK, MDL,
PTH, IFO and GIT. `probe.py` computes the values it checks against. The output contains game-derived
geometry and must not be committed.

```bash
# KOTOR_AREA_DIR points at a flat directory extracted from the user's install
KOTOR_AREA_DIR=<area-dir> KOTOR_PREVIEW_OUT=<out-dir> python tools/geometry/preview.py
```

## m01aa counts

| item | value |
|---|---:|
| LYT rooms | 15 |
| rooms with WOK floor | 14 |
| LYT door hooks | 15 |
| WOK vertices / triangles | 850 / 1,365 |
| upward-facing floor triangles | 858 |
| GIT creatures / doors / waypoints / placeables | 26 / 15 / 58 / 60 |
| PTH points / directed links / undirected edges | 77 / 164 / 82 |
| PTH components | 1 |
| shared WOK vertex positions | 44 |

The entry `(15.425, 20.122, -1.275)` lies on `M01aa_01a` face 55 with `dz = 0.0000`.

## Shipped discrepancies

* `end_door06` (room `M01aa_09`, node `Door_07`) is **51.004 mm** from its hook; every other door is
  within 6 µm. GIT coordinates remain authoritative for the instance.
* `wp_room8_02` is 0.642 m above the floor; `plc_pwrcond` and `end_explosion` are 0.120 m above.
  These are origin offsets, not floor errors.
* The MDL XY bounding box misses the WOK in six rooms (max 842.3 mm).
* `M01aa_07b` has no WOK floor; `M01aa_08d` has no MDL trimesh.
