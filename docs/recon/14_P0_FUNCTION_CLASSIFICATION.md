# Function inventory and classification

11,199 rows for `swkotor.exe` (10,849 internal functions + 350 external imports), 0 unknown, and
**0 unexplained `.text` bytes**. All 10,849 internal functions decompile (`0x44f070`, `0x5972b0`,
`0x5eeb10`, `0x656d20` need more than 60 s). This is inventory coverage, not specification: it does
not prove semantics, source equivalence or runtime reachability.

| category | count |
|---|---:|
| engine | 10,302 |
| external import | 350 |
| CRT / runtime | 441 |
| thunk / import trampoline | 76 |
| compiler helper | 30 |
| **total** | **11,199** |

565 functions are action handlers, plus dispatcher `0x0052c0d0` and initializer `0x0054c960`.

## `.text` coverage

Virtual `.text` = 3,387,856 B (`0x401000`–`0x73C1D0`):

| category | bytes |
|---|---:|
| function instructions | 3,101,994 (91.6%) |
| EH funclets | 127,686 |
| padding | 96,436 |
| data tables | 22,311 |
| other code fragments | 17,306 |
| unowned continuation instructions after jump tables | 22,123 |
| **unexplained** | **0** |

924,820 instructions in function bodies.

## Notes for analysis

* RTTI is absent (`/GR-`).
* Function bodies use every exact `AddressRange`: 663 functions carry disjoint EH ranges, so a
  min/max comparison reports false overlaps.
* 440 action targets are label-only in a fresh Ghidra analysis and must be defined by hand
  (`tools/ghidra/DefineActionHandlers.java`).
* CRT boundary off-by-one risk at `0x006fa390`/`0x0070c1e0`/`0x00713190`.
* No middleware is linked in; MSS32/Bink callers are engine wrappers.
