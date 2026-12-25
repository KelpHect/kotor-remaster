# GFF corpus validation

Every GFF-magic payload in the shipped 1.0.3.0 install parses and every field value resolves.
Detection is payload-based (known 4CC or printable 4CC + `V3.2`), not declared-type-based.
`lips/*.mod` hold 0 GFF payloads.

## Totals

| source | GFF resources |
|---|---:|
| BIF | 1,362 |
| module RIM | 9,712 |
| global RIM | 62 |
| patch ERF | 7 |
| **total** | **11,143** |

* 47,178,217 payload bytes, 10,270 unique payload hashes, all GFF `V3.2`.
* Declared resource type and payload magic agree on 11,143/11,143 resources.
* 236,699 structs, 1,854,982 fields, 128,539 lists, 215,078 list entries, 443,842 label entries.
* Field-data totals 5,727,013 bytes with 0 unreferenced and 0 overlapping bytes.
* List-index totals 1,376,536 bytes; no overlapping ranges.

Magics and counts: `ARE 117, BIC 1, BTC 3, BTI 1, DLG 1167, FAC 20, GIT 117, GUI 91, IFO 117,
ITP 16, JRL 4, PTH 132, UTC 1958, UTD 575, UTE 133, UTI 1055, UTM 38, UTP 1784, UTS 635, UTT 1121,
UTW 2058`.

## Structural invariants

Multi-field struct field-index ranges are **not** packed in struct-index order. Files order ranges
by creation (the root is often written last) and may carry stale unreferenced entries. Require only
that each range is in bounds and that ranges are disjoint.

Shipped quirks that are not corruption:

* 5,464 duplicate `SoundExists` labels in 29 template DLGs.
* 890 stale field-index entries in 30 files (unreferenced copies).
* 2,068 unreferenced list-index bytes in 15 GIT/ITP files.

## Type coverage 0–18

Observed: 0 uint8, 2 uint16, 3 int16, 4 uint32, 5 int32, 8 float, 10 string, 11 resref,
12 locstring, 13 binary, 14 struct, 15 list, 16 vector4, 17 vector3.

Not observed: **1 int8, 6 uint64, 7 int64, 9 double, 18 strref**. They are covered by generated
fixtures only, so engine behaviour on them is untested. All 87,705 shipped locstrings carry a
StrRef.

* Type 13 binary uses a `u32` length; 117 fields, 1,872 bytes.
* CExoLocString writes `total = 8 + substring_bytes` (it excludes its own 4 bytes); 87,705/87,705
  match.
* CExoString and ResRef lengths are byte counts.

Modded GFFs can violate these conventions (for example a wrong locstring `total`); the strict checks
are not a mod loader contract.
