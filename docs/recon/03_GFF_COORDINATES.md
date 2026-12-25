# Recon 03 — GFF wire layout

Verified on `m12ab.git` and `m12ab.are` with [`tools/formats/gff.py`](../../tools/formats/gff.py);
the whole-corpus invariants are in `07_GFF_CORPUS.md`. Spec anchor: MIT Kaitai
`bioware_gff_common.ksy` / `GFF.ksy` (OpenKOTOR/bioware-kaitai-formats).

## 1. Wire semantics (verified)

**Header** (56 B): `magic[4] + version[4]`, then 12 x u32 in order
struct off/count, field off/count, label off/count, field-data off/**byte len**,
field-index off/**byte len**, list-index off/**byte len**.

**Struct** (12 B): `u32 type_id, u32 data_or_offset, u32 field_count`.
Root type is `0xffffffff`. For `field_count > 1` the value is a byte offset into the field-index
table. For `field_count == 1` it is a **direct field-table row** (IFO/UTC/UTD single-field list
elements need this).

**Field** (12 B): `u32 type, u32 label_index, u32 data_or_data_offset`. Type comes first.

**Labels**: 16-byte NUL-padded ASCII, **file-local** (only labels actually used).

**Field-index table**: `u32[field_count]`, slot -> field-table row. This indirection is
load-bearing: a struct's rows need not be contiguous.

**List**: value is a byte offset; record = `u32 count` then `count x u32 struct index`.

**Value locations**: inline types 0,2,4,5,8; field-data types 10 (u32 len + bytes),
11 (u8 len + bytes), 12 (u32 total, strref, count, substrings), 17 (3 floats). Types 14/15 are a
struct index and a list offset.

## 2. Seen in GIT

GIT root fields: `UseTemplates`, `AreaProperties` (struct type 100), `Creature List`, `Door List`,
`Encounter List`, `List`, `SoundList`, `StoreList`, `TriggerList`, `WaypointList`,
`Placeable List`, `CameraList`. Sound instances are struct type 6, placeables type 9. A zero
`Bearing` can be stored as -0.0 (`0x80000000`).

Open: whether these struct type IDs are template IDs or engine-assigned.
