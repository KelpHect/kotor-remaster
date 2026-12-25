# NCS/NSS script corpus

## Corpus

BIFs and module RIMs of the owned install:

| item | occurrences | unique SHA-256 | bytes (unique) |
|---|---:|---:|---:|
| NCS (type 2010) | 13,139 | 8,666 | 28,670,606 |
| NSS (type 2009) | 1,774 | 1,731 | — |

4,473 NCS occurrences are duplicates by content. 1,784 NCS come from `data/scripts.bif`, the rest
from module `_s.rim` archives. NSS pairing is in `20_SCRIPT_CORPUS.md`.

## Structure (verified)

All 8,666 unique payloads decode (`NCS V1.0`, 13-byte header, `0x42` size pseudo-op):

* 4,703,036 instructions; 37 of the 45 known opcodes occur in shipped code.
* 285,015 `ACTION` instructions; **0 unknown action IDs** against the 772-entry table.
* 5 files with operand/length warnings; 5 files with an action-arity anomaly (below).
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

## Action-arity anomalies

Arguments are pushed **right-to-left**, so `args[0]` is the last push. The `ACTION` instruction
carries the pop count; extras are the deepest pushes (they never shift declared parameters), and a
missing slot is an undefined/stale read, not zero.

| resref | action | argc | finding |
|---|---|---:|---|
| `k_act_carthjoin` | `AddPartyMember` (574) | 1 | legacy 1-arg `AddPartyMember(object)` form; engine must accept it |
| `k_ptar_missjoin` | `AddPartyMember` (574) | 1 | same legacy form (`OBJECT_SELF`) |
| `k_creditsplay` | `StartCreditSequence` (518) | 2 | extra trailing string is inert and deepest; declared int is unaffected |
| `k_plev_corpse1` | `ActionBarkString` (700) | 2 | slot 1 object, slot 2 int 1075; whether the engine reads slot 2 is **open** |
| `nw_s0_lghtnbolt` | `EffectBlasterDeflectionIncrease` (469) | 2 | slot 1 object, slot 2 0; slot-2 semantics **open** |

The two 574 sites are content-critical join scripts, so the K1 engine must implement the older
1-arg form although the shipped prototype declares two parameters. The 700/469 cases need
dispatcher evidence.

## External decompiler

NCSDecomp 1.0.2 (**BSL 1.1**) must not be shipped. It reproduces only 60.72% of the corpus; its
failures grow with script size.
