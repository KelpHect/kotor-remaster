# All water of both games

Every sea, lake, channel, pool, stream, puddle, fountain and waterfall that the two games show, found in their files. Made
with

```bat
cargo run --release -p ke-render --example find_water -- <folder of the game>
```

The test `no_water_of_k1_is_missing` (and the one for K2) searches all areas again and fails when a mesh with water isn't in
the file of its area, `content/water/<area>.json`.

## How water is recognised

The search is `crates/ke-render/src/water/survey.rs`. In this order:

1. **A bump map that moves.** All 23 textures whose bump map is an animation (`proceduretype cycle`, 64 pictures at 30 a
   second) or computed (`proceduretype water`) are water or acid, in both games, without an exception. This finds nearly
   everything, in mods too.
2. **The name of the texture** (`water`, `watr`, `wtr`, `ocean`, `puddle`) for the few surfaces without a bump map.
3. **A sheet that stands and whose texture runs down it**, when it is shiny or named after water: a fall. `wateralpha` alone
   says nothing: windows have it too.
4. **A thin shiny film** over ground that is `Water` or `Puddles` in `surfacemat.2da`: a puddle.
5. **Bubbles** that rise from the ground of an area say that the area lies under water.

To check that nothing hides behind a harmless name, the 1949 textures that rooms of both games use were looked at one by one,
and every flat sheet without a lightmap was listed.

The area `mqatester`, where the developers tried things out, is left out: no player gets there.

The kind follows from the size (more than 100,000 m² is a sea; the largest other sheet has 11,000), from whether the texture
runs (a stream), and from whether the sky is above it.

## What the search can't know

- On the Unknown World the visible sea is not the water plane but a painted sea floor that lies 0.2 to 1.2 m above it, with
  painted shadows and surf cards on it. The search lists them (`painted` in the files) and lets the sea stand where the
  floor is seen.
- Names, liquids, wind and swell of the planets are set by hand.

## Not water

| Where | What | Why it stays as the original has it |
|---|---|---|
| 411dxn | `dxn_lv01`, a red lake under the walkways of the tomb | lava |
| 802dro, 804dro | `dro_molt`, `dro_toxn` | molten metal and poison, in areas that were cut from the game |
| 152har | `dxn_water03` | a tank: the liquid stands in glass |
| 101per, tar_m02ac, manm26ad, 152har | kolto and bacta tanks | glass |
| korr_m39aa | the object `plc_acd` | the acid after it has frozen: ice |
| danm16, 602dan | `lda_fall`, `dan_fall` | fallen leaves |

## Knights of the Old Republic

Levels and depths in metres, sizes in square metres. The depth is the usual one where the area has a ground, and else the one
the remaster assumes.

| Area | Module | Body | Kind | Level | Size | Depth | What the original draws |
|---|---|---|---|---|---|---|---|
| m08aa | tar_m08aa | fountain | pool | 0.11 | 13 | 0.4 | `lts_water01` mirrors `cm_awintaris`, moving bumps |
| m14aa | danm14aa | stream | stream | 0.26 | 2874 | 0.2 | `lda_water03` mirrors `cm_dsk`, moving bumps, the texture runs, 50 % solid |
| m14ab | danm14ab | fall | fall | 7.59 | 5289 | - | `lda_water03` mirrors `cm_dsk`, moving bumps, the texture runs |
| m14ab | danm14ab | stream | stream | -19.21 | 5289 | 2.9 | `lda_water03` mirrors `cm_dsk`, moving bumps, the texture runs |
| m14ac | danm14ac | fall | fall | 68.50 | 1859 | - | `lda_water03` mirrors `cm_dsk`, moving bumps, the texture runs; `lda_waterfall`, the texture runs; `lda_waterfall`, the texture runs, 70 % solid |
| m14ac | danm14ac | stream | stream | 36.11 | 1561 | 1.0 | `lda_water03` mirrors `cm_dsk`, moving bumps, the texture runs |
| m14ad | danm14ad | stream | stream | 51.97 | 1794 | 0.7 | `lda_water03` mirrors `cm_dsk`, moving bumps, the texture runs |
| m14ae | danm14ae | cave_lake | pool | 7.41 | 296 | 1.9 | `lda_water04` mirrors `cm_sabercrys`, moving bumps, 25 % solid |
| m16aa | danm16 | pool | pool | 7.35 | 21 | 0.4 | `lda_water01` mirrors `cm_danint`, moving bumps, 80 % solid |
| m26aa | manm26aa | basin | pool | 59.09 | 72 | 7.6 | `lma_water03` mirrors `cm_mrpool`, moving bumps, 50 % solid |
| m26aa | manm26aa | ocean | sea | 51.49 | 1541478 | 600.0 | `lma_ocean` mirrors `cm_mansea`, moving bumps |
| m26ab | manm26ab | basin | pool | 57.50 | 72 | 6.0 | `lma_water03` mirrors `cm_mrpool`, moving bumps, 50 % solid |
| m26ab | manm26ab | channel | sheltered | 57.33 | 192 | 1.1 | `lma_water02` mirrors `cm_mfount`, moving bumps |
| m26ab | manm26ab | fountain | fall | 58.96 | 30 | - | `lma_waterfall` mirrors `cm_mfount`, the texture runs, 70 % solid |
| m26ab | manm26ab | ocean | sea | 51.49 | 1541479 | 600.0 | `lma_ocean` mirrors `cm_mansea`, moving bumps |
| m26ac | manm26ac | channel | sheltered | 57.33 | 351 | 1.1 | `lma_water02` mirrors `cm_mfount`, moving bumps |
| m26ac | manm26ac | channel_2 | sheltered | 57.33 | 244 | 1.1 | `lma_water02` mirrors `cm_mfount`, moving bumps |
| m26ac | manm26ac | fountain | fall | 58.96 | 60 | - | `lma_waterfall` mirrors `cm_mfount`, the texture runs, 70 % solid |
| m26ac | manm26ac | fountain_2 | fall | 58.96 | 30 | - | `lma_waterfall` mirrors `cm_mfount`, the texture runs, 70 % solid |
| m26ac | manm26ac | fountain_3 | fall | 58.96 | 30 | - | `lma_waterfall` mirrors `cm_mfount`, the texture runs, 70 % solid |
| m26ac | manm26ac | ocean | sea | 51.49 | 1541478 | 600.0 | `lma_ocean` mirrors `cm_mansea`, moving bumps |
| m26ae | manm26ae | channel | sheltered | 57.33 | 223 | 1.1 | `lma_water02` mirrors `cm_mfount`, moving bumps |
| m26ae | manm26ae | channel_2 | sheltered | 57.33 | 180 | 1.1 | `lma_water02` mirrors `cm_mfount`, moving bumps |
| m26ae | manm26ae | dock | pool | 54.58 | 951 | 3.1 | `lma_water01` mirrors `cm_manaan0`, moving bumps |
| m26ae | manm26ae | fountain | fall | 58.96 | 30 | - | `lma_waterfall` mirrors `cm_mfount`, the texture runs, 70 % solid |
| m26ae | manm26ae | fountain_2 | fall | 58.96 | 30 | - | `lma_waterfall` mirrors `cm_mfount`, the texture runs, 70 % solid |
| m26ae | manm26ae | ocean | sea | 51.49 | 1541480 | 600.0 | `lma_ocean` mirrors `cm_mansea`, moving bumps |
| m26mg | manm26mg | ocean | sea | 0.00 | 44210120 | 600.0 | `lmg_water01` mirrors `cm_m26mg`, moving bumps |
| m27aa | manm27aa | ocean | sea | -11.53 | 1541479 | 600.0 | `lma_ocean2` mirrors `cm_mansea` |
| m27aa | manm27aa | puddles | puddle | 0.02 | 35 | 0.1 | `lsi_puddle` mirrors `cm_asith`, 20 % solid |
| m28aa | manm28aa | moon_pool | pool | 3.88 | 945 | 1.5 | `lma_water01` mirrors `cm_manaan0`, moving bumps, 70 % solid |
| m28aa | manm28aa | puddles | puddle | 5.27 | 106 | 0.1 | `lma_floor1ds` mirrors `cm_manaan`, 40 % solid |
| m28ab | manm28ab | the whole area | under water | 64.00 | - | - | a dome and fog |
| m28ac | manm28ac | puddles | puddle | 5.27 | 22 | 0.1 | `lma_floor1ds` mirrors `cm_manaan`, 40 % solid |
| m28ad | manm28ad | the whole area | under water | 64.00 | - | - | a dome and fog |
| m34aa | korr_m34aa | pool | pool | 3.66 | 264 | 0.1 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m34aa | korr_m34aa | pool_2 | pool | 5.02 | 264 | 1.5 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m34aa | korr_m34aa | pool_3 | pool | 5.63 | 21 | 0.6 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m34aa | korr_m34aa | pool_4 | pool | 5.11 | 21 | 0.2 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m34aa | korr_m34aa | pool_5 | pool | 5.01 | 21 | 0.1 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m34aa | korr_m34aa | pool_6 | pool | 5.11 | 21 | 0.3 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m34aa | korr_m34aa | pool_7 | pool | 5.11 | 21 | 0.3 | `lko_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| m39aa | korr_m39aa | acid_river | stream | 14.96 | 1711 | 0.3 | `lkoa_acid01` mirrors `cm_sithtomb`, moving bumps, the texture runs |
| m41aa | unk_m41aa | sea | sea | 19.77 | 3650948 | 40.0 | `lun_water01` mirrors `cm_unwbeach`, moving bumps |
| m41ab | unk_m41ab | sea | sea | 4.31 | 3650960 | 40.0 | `lun_water01` mirrors `cm_unwbeach`, moving bumps |
| m41ac | unk_m41ac | sea | sea | 4.20 | 3650960 | 40.0 | `lun_water01` mirrors `cm_unwbeach`, moving bumps |
| m41ad | unk_m41ad | sea | sea | 19.74 | 3650953 | 40.0 | `lun_water02` mirrors `cm_unwsea`, moving bumps |
| m41az | none | sea | sea | 19.74 | 3650953 | 40.0 | `luz_water02` mirrors `cm_unwsea`, moving bumps |
| m42aa | unk_m42aa | sea | sea | 14.52 | 420411 | 40.0 | `lun_water02` mirrors `cm_unwsea`, moving bumps |
| m42aa | unk_m42aa | well | pool | 15.15 | 400 | 19.9 | `lrk_water03` mirrors `cm_blackrakata`, moving bumps |
| m43aa | unk_m43aa | cistern | pool | 39.06 | 3600 | 3.0 | `lrk_water02` mirrors `cm_blackrakata`, moving bumps |
| m44aa | unk_m44aa | sea | sea | -20.33 | 3644653 | 40.0 | `lun_water02` mirrors `cm_unwsea`, moving bumps |
| m44ad | stunt_31b | sea | sea | -10.25 | 2250000 | 40.0 | `lun_water03` mirrors `cm_unwsunset`, moving bumps |
| stunt_unkhall | stunt_18 | sea | sea | -20.33 | 3644653 | 40.0 | `lun_water02` mirrors `cm_unwsea`, moving bumps |
| stunt_unkramp | stunt_57 | sea | sea | 19.74 | 3650953 | 40.0 | `luz_water02` mirrors `cm_unwsea`, moving bumps |
| stunt_unktemp | stunt_55a | sea | sea | -10.25 | 2250000 | 40.0 | `lun_water03` mirrors `cm_unwsunset`, moving bumps |

## Knights of the Old Republic II

| Area | Module | Body | Kind | Level | Size | Depth | What the original draws |
|---|---|---|---|---|---|---|---|
| 203tel | 203tel | channel | stream | -0.42 | 405 | 0.6 | `dan_mwtr` mirrors `cm_610m`, moving bumps, the texture runs |
| 203tel | 203tel | fountain | pool | -0.03 | 12 | 0.3 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 203tel | 203tel | fountain_2 | pool | 0.03 | 9 | 0.1 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 203tel | 203tel | fountain_2_bowl | pool | 0.54 | 9 | 0.1 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 203tel | 203tel | fountain_3 | pool | 0.03 | 9 | 0.1 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 203tel | 203tel | fountain_3_bowl | pool | 0.54 | 9 | 0.1 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 203tel | 203tel | fountain_bowl | pool | 0.53 | 12 | 0.1 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 203tel | 203tel | spout | fall | 0.54 | 1 | - | `dan_mwfl` mirrors `cm_610m`, the texture runs |
| 203tel | 203tel | spout_2 | fall | 0.53 | 1 | - | `dan_mwfl` mirrors `cm_610m`, the texture runs |
| 203tel | 203tel | spout_3 | fall | 0.54 | 1 | - | `dan_mwfl` mirrors `cm_610m`, the texture runs |
| 204tel | 204tel | channel | stream | -0.42 | 217 | 0.6 | `dan_mwtr` mirrors `cm_610m`, moving bumps, the texture runs |
| 204tel | 204tel | fountain | pool | -0.03 | 12 | 0.3 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 204tel | 204tel | fountain_2 | pool | 0.36 | 5 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 204tel | 204tel | fountain_3 | pool | 0.14 | 4 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 204tel | 204tel | fountain_4 | pool | 0.14 | 4 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 204tel | 204tel | fountain_bowl | pool | 0.53 | 12 | 0.1 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 204tel | 204tel | spout | fall | 0.53 | 1 | - | `dan_mwfl` mirrors `cm_610m`, the texture runs |
| 220tel | 220tel | channel | stream | -0.42 | 405 | 0.6 | `tel_rwtr` mirrors `cm_redalt`, moving bumps, the texture runs |
| 220tel | 220tel | fountain | pool | -0.03 | 12 | 0.3 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 220tel | 220tel | fountain_2 | pool | 0.03 | 9 | 0.1 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 220tel | 220tel | fountain_2_bowl | pool | 0.54 | 9 | 0.1 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 220tel | 220tel | fountain_3 | pool | 0.03 | 9 | 0.1 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 220tel | 220tel | fountain_3_bowl | pool | 0.54 | 9 | 0.1 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 220tel | 220tel | fountain_bowl | pool | 0.53 | 12 | 0.1 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 220tel | 220tel | spout | fall | 0.54 | 1 | - | `tel_rwfl` mirrors `cm_redalt`, the texture runs |
| 220tel | 220tel | spout_2 | fall | 0.53 | 1 | - | `tel_rwfl` mirrors `cm_redalt`, the texture runs |
| 220tel | 220tel | spout_3 | fall | 0.54 | 1 | - | `tel_rwfl` mirrors `cm_redalt`, the texture runs |
| 221tel | 221tel | channel | stream | -0.42 | 217 | 0.6 | `tel_rwtr` mirrors `cm_redalt`, moving bumps, the texture runs |
| 221tel | 221tel | fountain | pool | -0.03 | 12 | 0.3 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 221tel | 221tel | fountain_2 | pool | 0.36 | 5 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 221tel | 221tel | fountain_3 | pool | 0.14 | 4 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 221tel | 221tel | fountain_4 | pool | 0.14 | 4 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 221tel | 221tel | fountain_bowl | pool | 0.53 | 12 | 0.1 | `tel_rwtr` mirrors `cm_redalt`, moving bumps |
| 221tel | 221tel | spout | fall | 0.53 | 1 | - | `tel_rwfl` mirrors `cm_redalt`, the texture runs |
| 231tel | 231tel | sea | sea | 94.07 | 522027 | 19.8 | `tel_water01` mirrors `cm_unwbeach`, moving bumps |
| 231tel | 231tel | stream | stream | 94.04 | 1413 | 3.6 | `dxn_water03` mirrors `cm_401dxn`, moving bumps, the texture runs |
| 401dxn | 401dxn | fall | fall | 61.61 | 758 | - | `dxn_waterfall`, the texture runs; `dxn_watrfal2`, the texture runs |
| 401dxn | 401dxn | fall_2 | fall | 64.66 | 229 | - | `dxn_waterfall`, the texture runs; `dxn_watrfal2`, the texture runs |
| 401dxn | 401dxn | pool | pool | 42.99 | 1453 | 1.2 | `dxn_water07` mirrors `cm_401dxn`, moving bumps |
| 401dxn | 401dxn | pool_2 | pool | 119.13 | 253 | 0.6 | `dxn_water07` mirrors `cm_401dxn`, moving bumps |
| 401dxn | 401dxn | pool_3 | pool | 87.78 | 204 | 0.9 | `dxn_water07` mirrors `cm_401dxn`, moving bumps |
| 401dxn | 401dxn | pool_low | pool | 41.95 | 1453 | 0.8 | `dxn_water07` mirrors `cm_401dxn`, moving bumps |
| 410dxn | 410dxn | swamp | sheltered | 41.70 | 15408 | 3.0 | `dxn_water08`; `dxn_water09` mirrors `cm_401dxn`, moving bumps |
| 411dxn | 411dxn | pool | pool | 10.80 | 194 | 1.5 | `dxn_water04` mirrors `cm_nadtomb`, moving bumps |
| 502ond | 502ond | fountain | pool | 10.35 | 16 | 0.1 | `ond_wtr01` |
| 503ond | 503ond | fountain | pool | 0.90 | 2 | 0.1 | `plc_water01` mirrors `cm_danint`, moving bumps |
| 510ond | 510ond | canal | stream | 214.63 | 6526 | 9.8 | `ond_water02` mirrors `cm_510ond`, moving bumps, the texture runs |
| 510ond | 510ond | reservoir | sheltered | 308.41 | 2477 | 1.2 | `ond_water02` mirrors `cm_510ond`, moving bumps |
| 510ond | 510ond | river | pool | 209.63 | 10686 | 5.9 | `ond_water02` mirrors `cm_510ond`, moving bumps |
| 510ond | 510ond | statue_pool | sheltered | 111.26 | 571 | 0.4 | `ond_water02` mirrors `cm_510ond`, moving bumps |
| 510ond | 510ond | statue_pool_2 | sheltered | 112.33 | 571 | 0.4 | `ond_water02` mirrors `cm_510ond`, moving bumps |
| 511ond | 511ond | fountain | pool | 10.35 | 8 | 0.1 | `ond_wtr01` |
| 601dan | 601dan | fall | fall | 7.59 | 4769 | - | `dan_water03n` mirrors `cm_dskn`, moving bumps, the texture runs, 50 % solid |
| 601dan | 601dan | stream | stream | -7.99 | 4769 | 2.9 | `dan_water03n` mirrors `cm_dskn`, moving bumps, the texture runs, 50 % solid |
| 604dan | 604dan | cave_lake | pool | 8.21 | 501 | 2.4 | `dan_water05` mirrors `cm_crys`, moving bumps |
| 604dan | 604dan | cave_lake_2 | pool | 8.41 | 296 | 1.9 | `dan_water05` mirrors `cm_crys`, moving bumps |
| 605dan | 605dan | stream | stream | 0.26 | 2874 | 0.2 | `dan_water03n` mirrors `cm_dskn`, moving bumps, the texture runs, 50 % solid |
| 610dan | 610dan | basin | pool | -0.96 | 162 | 0.4 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | basin_west | pool | -0.76 | 162 | 0.4 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | bowl | pool | 1.32 | 162 | 0.3 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | bowl_rim | pool | -0.28 | 162 | 0.3 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | pool_north | pool | -1.79 | 162 | 0.4 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | pool_south | pool | -2.04 | 162 | 0.4 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | pool_west | pool | -1.65 | 162 | 0.4 | `dan_mwtr` mirrors `cm_610m`, moving bumps |
| 610dan | 610dan | spout | fall | 1.33 | 20 | - | `dan_mwfl` mirrors `cm_610m`, the texture runs |
| 650dan | 650dan | pond | pool | 5.38 | 64 | 0.5 | `dan_newt` mirrors `cm_jedcom`, moving bumps |
| 710kor | 710kor | pool | pool | 3.66 | 264 | 0.1 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| 710kor | 710kor | pool_2 | pool | 5.02 | 264 | 1.5 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| 710kor | 710kor | pool_3 | pool | 5.63 | 21 | 0.6 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| 710kor | 710kor | pool_4 | pool | 5.11 | 21 | 0.2 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| 710kor | 710kor | pool_5 | pool | 5.01 | 21 | 0.1 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| 710kor | 710kor | pool_6 | pool | 5.11 | 21 | 0.3 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
| 710kor | 710kor | pool_7 | pool | 5.11 | 21 | 0.3 | `kor_water01` mirrors `cm_caves`, moving bumps, 25 % solid |
