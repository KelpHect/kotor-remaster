# NCS/NSS script corpus

## Corpus

BIFs and module RIMs of the owned install:

| item | occurrences | unique SHA-256 | bytes (unique) |
|---|---:|---:|---:|
| NCS (type 2010) | 13,139 | 8,666 | 28,670,606 |
| NSS (type 2009) | 1,774 | 1,731 | — |

4,473 NCS occurrences are duplicates by content. 1,784 NCS come from `data/scripts.bif`, the rest
from module `_s.rim` archives. NSS pairing is in `20_SCRIPT_CORPUS.md`. K2 has 5,120 NCS occurrences,
3,732 of them unique.

## Structure (verified)

All 8,666 unique payloads decode (`NCS V1.0`, 13-byte header, `0x42` size pseudo-op):

* 4,703,036 instructions; 37 of the 45 known opcodes occur in shipped code.
* 285,015 `ACTION` instructions; **0 unknown action IDs** against the 772-entry table.
* 5 files with operand/length warnings; 5 files that call an action with other arguments than declared (below).
* 6,061 files contain unreachable instructions after `RETN`/`JMP`.
* 466 of 772 actions are used; 306 are never referenced by shipped scripts.

Top actions by occurrence: `GetIsObjectValid` 20,675, `GetHasSpell` 19,203,
`GetBaseItemType` 11,839, `TalentSpell` 10,566, `GetIsTalentValid` 9,198,
`GetObjectByTag` 8,749, `IntToString` 7,558, `GetCreatureTalentRandom` 7,226,
`GetCreatureHasTalent` 6,965, `AssignCommand` 6,455, `Random` 6,446, `ClearAllActions` 5,685,
`GetIdFromTalent` 5,580, `DelayCommand` 5,494, `GetFirstPC` 5,397,
`GetPartyMemberByIndex` 5,185, `ActionPlayAnimation` 4,967, `GetRacialType` 4,903,
`GetHasSpellEffect` 4,450, `GetWaypointByTag` 3,882. Argument counts range 0–12
(1 argument, 145,093; 2, 82,806; 0, 18,109).

## Codec and decompilation

`tools/scripts/ncs.py` re-encodes all 8,666 scripts byte-identically. Clean-room NSS for all of them
recompiles byte-identically with per-script historical prototype headers; the compiler behaviour that
requires this is in `38_BODY_ORDER.md`.

## Calls with other arguments than declared

The machine only tells a handler how many arguments an `ACTION` instruction names. The handler takes them from the stack
itself, the last one pushed first. A cell of another type ends the script, and what a handler doesn't take stays on the
stack.

| Script | Call | What the original does |
|---|---|---|
| `k_act_carthjoin`, `k_ptar_missjoin` | `AddPartyMember` (574) with the object alone | The handler (0x0052de70) takes a number first, so the script ends here. No dialogue, module, template or script names these two. |
| `k_plev_corpse1`, used by `lev40_corpse.utp` | `ActionBarkString` (700) with an object and 1075 | The handler (0x0052c6a0) takes one number, so the script ends here and the corpse says nothing. |
| `nw_s0_lghtnbolt` | `EffectBlasterDeflectionIncrease` (469) with an object and 0 | The same (0x00534cd0). |
| `k_creditsplay` | `StartCreditSequence` (518) with a number and a string | The string isn't declared, but the handler takes it: K1 when it is passed (0x005473e0), K2 always (0x00698980). |
| `mine` of K2, for hits in the races of `211tel`, `371nar` and `510ond` | `SWMG_SetPlayerInvincibility` (648) with the number alone | The handler (0x006f77a0) takes an object first, so the script ends here. `SWMG_StartInvulnerability`, which would protect from the next hits, comes after it and never runs. |

`crates/ke-script/src/action.rs` lists what the handlers of both games really take and give, found by running them in an
emulator. A comment marks each one that differs from `nwscript.nss`.

## Only in K2

The player's input is ignored for a second after the start of a script whose name contains `a_createhk47`: 0x006fd8d0
sets a countdown that `ProcessInput` (0x007ac470) reads.

## External decompiler

NCSDecomp 1.0.2 (**BSL 1.1**) must not be shipped. It reproduces only 60.72% of the corpus; its
failures grow with script size.
