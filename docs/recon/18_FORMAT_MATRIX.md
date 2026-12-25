# Recon 18 — Format parser matrix and byte-identical round-trip suite

All parsers are stdlib-only, strict, and take bytes; tests use synthetic fixtures only.

```
python tools/formats/validate_all.py --game-dir "<KOTOR_INSTALL>"   # exit 2 on build drift
python -m unittest discover -s tools/formats -p "test_*.py"
```

On the reference install all 75,676 payload validations pass and every round-trip is
byte-identical.

## Per-type matrix

| Type id | Ext | Count (shipped) | Parser module | Validator | Round-trip | Notes |
|---:|---|---:|---|---|---|---|
| 3000 | LYT | 124 | `lyt.py` | counts/sections, 10-token doorhooks, quat WXYZ | parse-only | quirks: duplicate `****` rooms, stray line after `donelayout`, doorhook → unknown room (stunt LYTs); recorded as warnings |
| 3001 | VIS | 112 | `vis.py` | indentation grammar; counts advisory (3/1250 sections disagree) | parse-only | entries may reference sectionless rooms (warning) |
| 2016 | WOK | 1,202 | `wok.py` → `bwm.py` | BWM type 1 + normals; winding stats | parse-only | `position` = header triple @0x3C == MDL node-545 pos (recon 12) |
| 2052/2053 | DWK/PWK | 156+196 | `bwm.py` | BWM type 0 sections | parse-only | 352 BWM total pass |
| 3003 | PTH | 132 | `pth.py` | GFF + `Path_Points`/`Path_Conections` (typo preserved) range checks | parse-only | also hosts `gff_reencode` |
| 2002 | MDL | 3,072 | `mdl.py` | header id 0x413670, name table, node-tree walk (acyclic), anim pair @0x64 | parse-only | node-count mismatch on some models → warning |
| 3008 | MDX | 2,832 | (docs/recon/15; not re-parsed here) | — | — | layout already decoded in recon 15 |
| 3007 | TPC | 11,536 | `tpc.py` | 128-byte header, enc ∈ {1,2,3,4,0xC}, mip chain math, TXI tail | parse-only | data_size semantics vary (mip0 / whole / raw-when-0); cubemaps carry opaque tails — classified, not errors |
| 2022 | TXI | 5,616 | `txi.py` (+writer) | key-value lines, blank lines ok, any non-space key, duplicate keys → warning | parse+write | |
| 3 | TGA | 5,601 | `tga.py` | header + full pixel decode (raw and RLE), TRUEVISION footer, opaque tails allowed | parse-only | |
| — | DDS | 0 shipped | `dds.py` | 124-byte header, fourCC set, exact payload for block formats | synthetic tests only | no DDS in the reference install |
| 2060 | SSF | 316 | `ssf.py` | `SSF V1.1`, lead u32 == 12, u32 StrRefs to EOF | parse-only | sizes 172/208 B observed |
| 3004 | LIP | 18,206 | `lip.py` | `LIP V1.0`, exact 16+5N size, monotonic times, viseme ≤ 15, last == duration | parse-only | inside lips/*.mod |
| 2047 | GUI | 91 | `gui.py` | GFF `GUI V3.2` + recursive control tree (CONTROLTYPE required, CONTROLS optional on leaves) | parse-only | also via `pth.gff_reencode` in GFF round-trip |
| 4 / loose | WAV | 17,191 | `wav.py` | RIFF probe within 512 B (streamsounds prefix = 470 B MP3/LAME frame), chunk tiling, fmt fields; RIFF size may under-declare (streamwaves voice files) | parse-only | PCM + IMA ADPCM (0x11, 4-bit) |
| loose | MP3/BMU | (in stream WAVs) | `mp3.py` | MPEG frame walk (strict for BMU/raw, lenient end for stream prefixes), BMU wrapper (inferred layout) | parse-only | no loose .bmu in this install |
| loose | BIK | 61 | `bik.py` | `BIK`+version, size field == filesize−8, frames pair, dims, frame table (frames+1 u32, ascending, EOF sentinel) | parse-only | all version 'i', 640x272/640x480 |
| 2017 | 2DA | 519 | `two_da.py` (existing) + `two_da_ascii.py` (writers) | V2.b TAB layout (493) and NUL-separated RIM variant (26), V2.0 ASCII | **byte-identical 519/519**; ASCII V2.0 re-parse semantic-equal 519/519 | |
| — | TLK | 1 (49,265 entries) | `tlk.py` (existing) + `tlk_write.py` (writer) | 20-byte header, 40-byte entries, non-overlapping text ranges | **byte-identical**; `tlk_repack` canonical writer for mod appends | |
| — | GFF | 11,143 | `gff.py` (existing) + `pth.gff_reencode` | check + check_values | **byte-identical 11,143/11,143** | layout-preserving re-encode (raw arenas kept) |
| — | ERF/MOD | 128 | `kotor_archive.py` (existing) + `validate_all.erf_reencode_check` | 160-byte header, 24-byte keys, gapless payloads | **byte-identical 5/5** (patch.erf + 4 TexturePacks) | lips/*.mod parse-only |
| — | RIM | 246 | `kotor_archive.py` + `validate_all.rim_reencode_check` | 20-byte header, 32-byte entries | **byte-identical 246/246** (all 234 module + 12 global RIMs; payload offsets preserved — shipped RIMs carry 8–19 B writer gaps) | |
| — | BIF | 26 | `kotor_archive.py` + `validate_all.bif_reencode_check` | 20-byte header, 16-byte records, gapless payloads | **byte-identical 26/26** | |
| — | KEY | 1 | `kotor_archive.py` + `validate_all.key_reencode_check` | 64-byte header (build year/day at 0x18/0x1C preserved), 12-byte file records, 22-byte keys | **byte-identical** (25,836 keys, 26 BIFs) | |

## Round-trip notes

- GFF re-encode is layout-preserving (raw arenas kept).
- RIMs keep payload offsets: shipped RIMs carry 8–19 B writer gaps, so a gapless repack differs.
- KEY keeps the header build year/day at 0x18/0x1C.
- BWM has a 136-byte header with 16 section fields; the WOK position triple is at 0x3C.
- Inferred: the BMU wrapper (`BMU ` + u32 size + MP3; no shipped `.bmu`) and TPC `data_size`
  semantics for cubemaps and odd GUI textures (opaque tails accepted).
- DDS has no shipped instance.
