# Recon 17 — Resource coverage

Every shipped resource of the reference install is typed, hashed and validated by
`tools/inventory/resource_coverage.py`: **93,053 resources in 402 containers, 3,587,078,005 payload
bytes; all ok**, and no type is unhandled.

## 1. Method

Every resource is enumerated from its container, payload-read, SHA-256-hashed, and
assigned a parser bucket + status (`ok` / `failed` / `open`):

| source | enumeration | resources | bytes |
|---|---|---:|---:|
| `chitin.key` → `data/*.bif` (26 BIFs) | KEY entries resolved to BIF records by table index | 25,836 | 1,315,698,184 |
| `modules/*.rim` (234 RIMs) | RIM entry tables | 20,575 | 71,421,011 |
| `rims/*.rim` (12 global RIMs) | RIM entry tables | 1,936 | 38,914,383 |
| `patch.erf` | ERF (KotOR layout) | 97 | 7,240,279 |
| `TexturePacks/*.erf` (4 ERFs) | ERF | 11,453 | 672,040,451 |
| `lips/*.mod` (123 MODs = ERF) | ERF entries, all type 3004 LIP | 18,206 | 5,023,596 |
| loose: `dialog.tlk`, `Override/`, `streamwaves/`, `streamsounds/`, `streammusic/`, `movies/` | file walk (regular files only; `streamwaves/` contains subdirectories) | 14,950 | 1,476,740,101 |
| **total** | 402 containers | **93,053** | **3,587,078,005** |

## 2. Validators

Each type maps to a bucket (`TYPE_BUCKET`) with a validator (`VALIDATORS`). Format layouts and
quirks are in `18_FORMAT_MATRIX.md`.

## 3. Results

| type | label | bucket | count | ok | failed | open | bytes |
|---:|---|---|---:|---:|---:|---:|---:|
| 3 | TGA | tga | 5,601 | 5,601 | 0 | 0 | 114,462,157 |
| 4 | WAV | wav | 17,191 | 17,191 | 0 | 0 | 1,076,575,921 |
| 2002 | MDL | mdl | 3,072 | 3,072 | 0 | 0 | 494,604,005 |
| 2009 | NSS | text | 1,774 | 1,774 | 0 | 0 | 1,784,742 |
| 2010 | NCS | ncs | 13,139 | 13,139 | 0 | 0 | 35,869,932 |
| 2012 | ARE | gff | 117 | 117 | 0 | 0 | 463,804 |
| 2014 | IFO | gff | 117 | 117 | 0 | 0 | 193,767 |
| 2015 | BIC | gff | 1 | 1 | 0 | 0 | 4,815 |
| 2016 | WOK | bwm | 1,202 | 1,202 | 0 | 0 | 25,715,912 |
| 2017 | 2DA | two_da | 519 | 519 | 0 | 0 | 1,160,000 |
| 2018 | TLK | tlk | 1 | 1 | 0 | 0 | 5,394,446 |
| 2022 | TXI | txi | 5,616 | 5,616 | 0 | 0 | 333,478 |
| 2023 | GIT | gff | 117 | 117 | 0 | 0 | 2,996,409 |
| 2024 | BTI | gff | 1 | 1 | 0 | 0 | 514 |
| 2025 | UTI | gff | 1,055 | 1,055 | 0 | 0 | 1,106,840 |
| 2026 | BTC | gff | 3 | 3 | 0 | 0 | 8,656 |
| 2027 | UTC | gff | 1,958 | 1,958 | 0 | 0 | 6,389,952 |
| 2029 | DLG | gff | 1,167 | 1,167 | 0 | 0 | 24,743,931 |
| 2030 | ITP | gff | 16 | 16 | 0 | 0 | 109,582 |
| 2032 | UTT | gff | 1,121 | 1,121 | 0 | 0 | 1,133,322 |
| 2035 | UTS | gff | 635 | 635 | 0 | 0 | 687,907 |
| 2036 | LTR | ltr | 3 | 3 | 0 | 0 | 819,531 |
| 2038 | FAC | gff | 20 | 20 | 0 | 0 | 32,084 |
| 2040 | UTE | gff | 133 | 133 | 0 | 0 | 148,690 |
| 2042 | UTD | gff | 575 | 575 | 0 | 0 | 1,033,487 |
| 2044 | UTP | gff | 1,784 | 1,784 | 0 | 0 | 3,549,219 |
| 2047 | GUI | gff | 91 | 91 | 0 | 0 | 1,817,175 |
| 2051 | UTM | gff | 38 | 38 | 0 | 0 | 127,759 |
| 2052 | DWK | bwm | 156 | 156 | 0 | 0 | 63,776 |
| 2053 | PWK | bwm | 196 | 196 | 0 | 0 | 63,040 |
| 2056 | JRL | gff | 4 | 4 | 0 | 0 | 78,703 |
| 2058 | UTW | gff | 2,058 | 2,058 | 0 | 0 | 1,540,729 |
| 2060 | SSF | ssf | 316 | 316 | 0 | 0 | 55,216 |
| 2063 | BIK | bik | 61 | 61 | 0 | 0 | 606,082,480 |
| 3000 | LYT | lyt | 124 | 124 | 0 | 0 | 139,911 |
| 3001 | VIS | vis | 112 | 112 | 0 | 0 | 131,449 |
| 3003 | PTH | gff | 132 | 132 | 0 | 0 | 1,010,872 |
| 3004 | LIP | lip | 18,206 | 18,206 | 0 | 0 | 5,023,596 |
| 3007 | TPC | tpc | 11,536 | 11,536 | 0 | 0 | 679,007,288 |
| 3008 | MDX | mdx | 3,085 | 3,085 | 0 | 0 | 492,612,908 |

Cross-checks against `01_ARTIFACTS.md` and `06_MANIFEST.md` are in `CROSS_CHECK_SPEC`.

## 4. Findings

- **BTI (2024) / BTC (2026) are GFF V3.2**, magic `BTI `/`BTC `.
- **26 shipped 2DAs use a NUL-separated V2.b variant** (column names and row labels NUL-separated,
  column blob ends with a double NUL) in `rims/global.rim` and `rims/miniglobal.rim`; the
  `data/2da.bif` copies of the same tables are TAB-separated. `tools/formats/two_da.py` rejects the
  variant; `two_da_ascii.parse_2da_any` reads it.
- **Texture packs A/B/C carry identical resref sets** (3,294 each).
- **8,290 duplicate (resref, type) pairs across archives** (max 117 copies), which matters for VFS
  precedence.
- MDL/MDX resref pairing: 2,890 MDL resrefs, all paired with an MDX; 11 MDX-only resrefs.
- `streamwaves/` contains subdirectories (e.g. `globe/`); extensionless files there are WAV by
  RIFF probe.

## 5. Not checked by the ledger

| item | reason |
|---|---|
| MDX block-level decode | no file header; strides come from the paired MDL (`15_MDX_LAYOUT.md`), the ledger checks u32 alignment only |
| TGA exact size | shipped TGA carries trailing bytes (+26 on `chrome1.tga`); only header + lower bound enforced |
| WAV ~470-byte prefix | tolerated; the prefix is not decoded |

```bash
python -m unittest -v tools/inventory/test_resource_coverage.py
python tools/inventory/resource_coverage.py --game-dir "$KOTOR_GAME_DIR" \
    --out artifacts/coverage.json
```
