# 21 — Save byte layout

Measured on an engine-written quicksave and the other retail slots. Outer entries of that quicksave:
`AVAILNPC0`/`AVAILNPC2` (2027), `INVENTORY` (type 0), `REPUTE` (2038), `tar_m02af` (2057); the
nested `tar_m02af.sav` holds the `m02af` GIT, `m02af` ARE and `Module` IFO.

## 1. Writer

`tools/resources/kotor_save_parity.py` re-encodes a slot either verbatim (from parsed tables and
raw slices) or from scratch (`--mode parity`). Both are byte-identical on every retail ERF and GFF
(5/5 files and the nested module on the quicksave). The retail engine loads a slot rewritten either
way through the normal Load Game screen and leaves its files unchanged.

```bash
python tools/resources/kotor_save_parity.py rewrite-parity "<slot>" "<out-slot>" --mode parity
python -m unittest tools.tests.test_save_parity
```

## 2. Retail layout rules

ERF/MOD/SAV:

1. 160-byte header; `offset_to_localized_string == offset_to_key_list == 160`
   when there are no localized strings; header tail `[56:160)` all zero;
   the engine writes its own `build_year`/`build_day` (126/296);
   `description_strref=0`.
2. Key records are raw 24-byte: resref latin-1 NUL-padded **preserving case**
   (`AVAILNPC0`, `tar_m02af`), `res_id == entry index`, type u16, unused u16=0.
3. Resource records: 8-byte `(offset, size)`; **payloads are packed contiguously with no
   alignment**; zero inter-payload gaps; zero trailing bytes.
4. Quirk: the outer `INVENTORY` entry carries **type 0**, not 2037 — so match it by
   name.

GFF: sections are contiguous from offset 56 in the order
struct/field/label/field_data/field_index/list_index, zero trailing. Field data is packed with
**no alignment**. Nested GFFs use the engine's append order and field-index allocator:

* `FUN_00411730` appends a field row and grows that struct's fidx array via
  `FUN_00411020`; labels and field rows are global append order, so the root's
  list fields, child rows and later root scalars interleave
  (GLOBALVARS root fidx `[0,1,2,3,1189,…,1192]`).
* `FUN_00411020` grows the array **in place** when it is the last thing in the
  fidx buffer, otherwise it appends the grown copy and leaves the old one
  orphaned. PARTYTABLE's 56 stale slots (224 B, final root array at slot 397)
  are exactly these incremental copies.
* `FUN_004113d0` writes the six sections at `0x38`-relative offsets;
  `FUN_00413030`/`FUN_00412db0` drive the save-time compaction.

`kotor_save_parity.gff_bytes_retail` therefore preserves the parsed struct slots, global field-row
order and fidx table while re-encoding every value. New content is written by the canonical
semantic writer (`kotor_gff_write.py`), which pads field data to 4 bytes.

The quicksave's `Screen.tga` was synthesized (`10_SAVE_VFS.md`); any writer copies it as a blob.
