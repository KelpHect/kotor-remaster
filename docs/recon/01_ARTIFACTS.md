# Recon 01 — Artifacts, provenance, content inventory

Target: Star Wars: Knights of the Old Republic (2003), English, user-owned install.
No game content is committed to the repo.

## 1. Artifact of record

| Field | Value |
|---|---|
| Path | `<KOTOR_INSTALL>\swkotor.exe` |
| Product | KotOR 1.0.3.0, BioWare Corp. |
| Size | 4,042,752 bytes |
| SHA-256 | `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6` |
| MD5 | `a9f8b94a9423dfa4de8c9b44ff57d932` |
| mtime (UTC) | 2026-10-22T23:52:58Z |
| Format | PE32, x86, image base `0x400000`, entry RVA `0x2fb38d` (VA `0x6fb38d`) |
| Imports | OPENGL32, GLU32, DINPUT8, MSS32 (Miles), BINKW32, KERNEL32, USER32, GDI32, ole32, VERSION, IMM32 |
| Sections | `.text` va `0x1000` vsize `0x33b1d0`; `.rdata` va `0x33d000`; `.data` va `0x38d000`; `.rsrc` va `0x436000` |
| Wrapper | No `.bind` section; entry point in `.text` |

No PDB and no Rich header, so the compiler fingerprint is still open. No DRM circumvention is performed.

A different, wrapped build (SHA-256 `34e6d971c034222a417995d8e1e8fdd9f8781795c9c289bd86c499a439f34c88`,
`.bind` section, entry `0x86d2ed`) is not this file and must not be cited.

## 2. Installation inventory

3.4 GB. Per-kind and per-directory file counts are in `06_MANIFEST.md`.

## 3. Archive parsing results (verified)

### chitin.key

- 569,239 bytes, 25,836 base resources, 26 BIF archives, 22-byte key records.
- Header is `KEY V1  `; community docs call the KotOR variant V1.1. The 12-byte file records are
  `{size u32, nameOffset u32, nameLength u16, drives u16}` (all drives values are 1).
  Reading nameLength as u32 yields 65,549 and is invalid for this build.
  BIF name offsets are absolute file offsets.
- The final 4-byte field of a key record is the `ResId`:
  **BIF index = `resid >> 20`, table index = `resid & 0xFFFFF`**.
- 2DA keys occupy `resid` 0..208, consistent with BIF 0 = `2da.bif`.
- MDL/MDX keys span BIF indices 2, 18, 19, 20 = `items.bif`, `models.bif`, `party.bif`, `player.bif`.

### BIFF archives

- Signature `BIFF V1  `, 20-byte header: `varCount`, `fixedCount`, `offsetToVarTable`.
- Resource records: 16 bytes `{id, offset, size, type}`; variable table at `offsetToVarTable`,
  fixed table immediately after `varCount * 16`. Resource payloads are uncompressed. A claimed
  extra V1.1 flag dword is not present.
- Key-to-BIF reconciliation is exact for all 26 archives (e.g. `models.bif`: 6,444 keys / 6,444
  records; `2da.bif`: 209 / 209).

### RIM modules

- Signature `RIM V1.0`, 20-byte header (reserved u32, count at +12, entry-table offset at +16).
- Entries are 32 bytes: `{resRef[16], type, id, offset, size}`.
- 234 RIM files in `modules/`, **20,575 resources**, **71,421,011 bytes** of entry payload;
  117 area pairs (`X.rim` + `X_s.rim`), 117 each of ARE/GIT/IFO.
- `rims/`: 12 global/menu RIMs, **1,936 resources**, **38,914,383 bytes**:
  WAV 375, NCS 492, 2DA 306, MDL 239, MDX 252, SSF 210, UTI 62.

### ERF archives (patch and texture packs)

- Header: `entryCount` at `0x10`, localized-string offset at `0x14`, key list at `0x18`,
  resource list at `0x1C`. Keys are 24 bytes, resource records 8 bytes.
- `patch.erf` (7,243,543 bytes): **97 entries** — 84 TPC, 7 GUI, 4 2DA, 1 MDL, 1 MDX. It is the
  1280×1024 UI/texture patch (resrefs like `1280x1024back`, `keymap`, `inventory`, `PFHA01*`) and
  overrides base UI data.
- `TexturePacks/swpc_tex_gui.erf`: 1,571 entries — 1,570 TPC + 1 TXI.
- `TexturePacks/swpc_tex_tpa.erf`, `tpb`, `tpc`: 3,294 TPC each, with identical resrefs. They are
  texture-quality sets; the selection rule is in `08_VFS_DYNAMIC.md`.
- Total texture-pack content: **11,452 TPC** (642 MB on disk) before dedup by resref.

### TLK

- `dialog.tlk` (5,394,446 bytes): `TLK V3.0`, language id 0 (English), **49,265 string entries**,
  40-byte entries (`20 + count * 40 == entriesOffset`), text blob at `0x1E11BC`.

## 4. Resource type table (observed payload signatures)

`signature` = magic read from the payload; `inferred` = role inferred from context and not
parser-confirmed here.

| ID | Ext | Confidence | Evidence |
|---:|---|---|---|
| 3 | TGA | signature + spec | binary Targa image; lightmaps paired with TXI |
| 4 | WAV | signature | `RIFF....WAVEfmt` |
| 2002 | MDL | signature | binary model |
| 2009 | NSS | signature | `//forward declares...` source text |
| 2010 | NCS | signature | `NCS V1.0` bytecode |
| 2012 | ARE | signature | `ARE V3.28` |
| 2014 | IFO | signature | `IFO V3.28` |
| 2015 | BIC | signature | `BIC V3.28` |
| 2016 | WOK | inferred + spec | `BWM V1.0` area walkmesh |
| 2017 | 2DA | signature | `2DA V2.b` |
| 2022 | TXI | signature | `islightmap 1...compresste...` |
| 2023 | GIT | signature | `GIT V3.28` |
| 2024 | BTI | signature | GFF template, 1 sample |
| 2025 | UTI | signature | `UTI V3.28` |
| 2026 | BTC | signature | GFF template, 3 samples |
| 2027 | UTC | signature | `UTC V3.28` |
| 2029 | DLG | signature | `DLG V3.28` |
| 2030 | ITP | signature | `ITP V3.28` |
| 2032 | UTT | signature | `UTT V3.28` |
| 2035 | UTS | signature | `UTS V3.28` |
| 2036 | LTR | inferred | `LTR V1.0`, resref `humanf` |
| 2038 | FAC | signature | `FAC V3.28` |
| 2040 | UTE | signature | `UTE V3.28` |
| 2042 | UTD | signature | `UTD V3.28` |
| 2044 | UTP | signature | `UTP V3.28` |
| 2047 | GUI | signature | `GUI V3.28` |
| 2051 | UTM | signature | `UTM V3.28` |
| 2052 | DWK | inferred + spec | `BWM V1.0`; seen on door models |
| 2053 | PWK | inferred + spec | `BWM V1.0`; seen on placeable models |
| 2056 | JRL | signature | `JRL V3.28` |
| 2058 | UTW | signature | `UTW V3.28` |
| 2060 | SSF | signature | `SSF V1.1` |
| 3000 | LYT | signature | `#MAXLAYOUT ASCII` |
| 3001 | VIS | signature | room visibility list |
| 3003 | PTH | signature | `PTH V3.28` |
| 3008 | MDX | signature | binary vertex data |

TPC is type 3007 and is absent from the base BIFs.

## 5. Content counts by source

Base archives (25,836):

- NCS 1,784; NSS 1,774; MDL 2,832; MDX 2,832; TGA 5,601; TXI 5,615; WAV 1,928; 2DA 209; GUI 84;
  WOK 1,202 / DWK 156 / PWK 196; UTC 205; UTI 557; UTP 317; UTM 106; UTE 65; UTD 50; UTT 21;
  UTW 9; SSF 16; LYT 124; VIS 112; DLG 32; JRL 1; BIC 1; BTI 1; BTC 3; ITP 16; LTR 3; FAC 0.

Module RIMs (20,575):

- NCS 10,863; UTC 1,753; UTW 2,049; UTP 1,467; UTI 436; DLG 1,135; UTT 1,100; UTS 635; UTD 525;
  UTE 68; UTM 38; FAC 20; PTH 132; ARE/GIT/IFO 117 each; JRL 3.

NCS counts include the same script names across modules; unique counts are in `09_SCRIPTS.md`.

## 6. Reproduce

```bash
python tools/inventory/kotor_inventory.py \
  --game-dir "<KOTOR_INSTALL>" \
  --out artifacts/inventory.json

python tools/inventory/resource_probe.py \
  --game-dir "<KOTOR_INSTALL>" --per-type 1

python tools/inventory/pe_summary.py \
  "<KOTOR_INSTALL>/swkotor.exe"
```
