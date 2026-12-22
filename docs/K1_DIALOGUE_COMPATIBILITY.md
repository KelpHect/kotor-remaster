# K1 dialogue script compatibility

The [49 unresolved lookups](K1_DIALOGUE_LOOKUPS.tsv) represent 38 script names in 27 module/dialogue pairs across 17 modules. The [site table](K1_DIALOGUE_SITES.tsv) records all 55 uses. The engine found 10,056 of 10,105 distinct references across 113 module groups on this installation.

**Keep lookups scoped to the current module.** A missing condition evaluates to false. A missing action has no script effects and the conversation continues under its normal rules. These outcomes match the original executable's handling of an unsuccessful resource request. They do not prove that retail encounters every miss in every save or that a quest is complete.

## What happens at the 55 sites

| DLG field | Sites | Behavior when the script is unavailable |
| --- | ---: | --- |
| StartingList.Active | 10 | Try the next start. No passing start means no conversation. |
| RepliesList.Active | 20 | Omit this option on the affected links. None sets `DisplayInactive`. |
| EntriesList.Active | 6 | Try the next entry. If none passes, end the conversation. |
| Entry Script | 13 | Continue processing the entry without the script's effects. |
| Reply Script | 6 | Continue processing the reply without the script's effects. |

**31 condition references** account for 36 links. The other **18 action references** account for 19 nodes. Eight references use the literal name `0` on 11 links. An empty field is unconditional. The one-character name requests a script.

Of the 49 references, 32 have no matching module archive entry. The remaining 17 have a same-name compiled script in another module. The independent resource scan checks the NCS header in a separate mount. A matching name alone cannot establish that its behavior is appropriate in the current area.

| Active module | Other module with a match | References |
| --- | --- | ---: |
| `ebo_m40ad` | `ebo_m12aa` | 11 |
| `end_m01aa` | `end_m01ab` | 3 |
| `kas_m22ab` | `kas_m22aa` | 2 |
| `manm28ac` | `manm28ab` | 1 |

## Branch impact

The audit follows links twice, first allowing all conditions, then excluding only missing conditions. It ignores choice order, available script results, speaker availability and plot state. The difference is **94 entries and replies** that lose all paths from the start in this model. This counts downstream nodes once per module/dialogue pair. It cannot establish how many players would have seen them.

* **Taris** — `tar_m02ac/tar02_gurney021` R24 is the only structurally reachable source that loses every outgoing link. Its only link to E24 requires `k_ptar_gurneytal`. The two `hasserum` links in `tar_m04aa` both have alternative paths to their targets.
* **Dantooine** — `danm13/dan13_tareelok` loses 18 nodes. The missing start condition `k_pdan_taree01` blocks E0, so its check of `k_pdan_taree05` cannot be reached that way. E2 and E13 still have that check. The four misses in `dan13_cort` are actions. A literal `0` at E26 in `danm14aa/dan14_nemo` blocks a path to nine nodes.
* **Leviathan** — Two `0` links in `lev_m40aa/lev40_aacompdlg` account for 22 nodes, the largest group in a single dialogue.
* **Endar Spire** — `end_m01aa/end_trask01` R45 requests `k_pend_carth11` as an action. The prior engine opening walk logged the miss and continued. This agrees with the failure path below. The presence of the name in `end_m01ab` does not justify executing it here.

In the table, E and R denote zero-based entry and reply indices. `possible` indicates a structural path to the source, not a witnessed visit. Of 36 failed links, 34 point to blocked targets and two to targets with an alternate path. Exactly one of the 55 source sites is itself behind a missing condition.

## Hydralysis evidence

Static inspection of the local 32-bit `swkotor.exe` version 1.0.3.0, 4,042,752 bytes, SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`. Addresses below are virtual addresses at image base `0x00400000`. Hydralysis file disassembly and data reads establish the behavior on a failed lookup. The archive inventory and engine tests supply separate evidence about the names. No retail playthrough was recorded for this audit.

| Original code | Observation |
| --- | --- |
| `005A36C7`, `005A39C1`, `005A08BC` | Start, reply and next-entry paths call the same condition helper at `0059EC90`. Exhausting next-entry links returns without scheduling another entry at `005A08E3–005A0901`. |
| `0059ECAD–0059ED58` | Comparison with the empty string at `0073D71C` passes an empty field immediately. A named condition calls `005D0FC0`. Success requires a returned nonzero integer of type 3. A failed load returns false without consulting a previous result. |
| `005A2EFE–005A3023`, `005A3AFC–005A3BD1` | The reply-link field at offset `+0x14` comes from `DisplayInactive` at `0074A704`, default zero. A failed condition skips the reply when the flag is clear. A set flag takes a separate display path. This audit rejects that case for an unresolved reply. |
| `0059ED70`, `0059EDCF` | The action helper skips an empty name and otherwise calls the same runner. It discards the result. Calls include `005A0810` and `005A4819`. |
| `005D0FC0`, `005D45D0`, `005D2260` | The loader selects NCS type 2010 (`0x7DA`) through `005D1AC0`. A null request at `005D22BC` yields −95 at `005D22CF`. The runner takes its failure branch at `005D4622` and returns zero. |

## Verification on 22 December 2026

The Windows release build passed all 55 isolated cases. The independent scan matched the 49 lookup records, the 55 site records and the engine's condition, action and pass counts. The corpus test also parsed 1,043 dialogues and checked 67,395 links with zero invalid indices. All six Python regression tests passed.

The separate headless dialogue and world simulation tests passed. The 18-step opening walk logged one missing NCS request for `k_pend_carth11` and reached its final destination. Only this miss was observed on that route. The other cases were exercised in isolation.

## Reproduce

With the K1 release build configured for the same installation, run from the repository root in PowerShell. Use the log immediately after this test because CTest overwrites it.

```powershell
ctest --test-dir engine/build/msvc-release -R '^kotor_dialogue_corpus$' -V
python engine/scripts/audit_dialogue_lookups.py --install "$env:KOTOR_INSTALL" --log engine/build/msvc-release/Testing/Temporary/LastTest.log --check docs/K1_DIALOGUE_SITES.tsv
python -m unittest discover -s tools/tests -p test_engine_gates.py
```

The C++ test mounts each affected module in a game session and exercises the unresolved names in isolated conversations with the corresponding field types. It checks start selection, option visibility, continuation, termination and script diagnostics. The Python check reads the installed GFFs through a separate VFS, verifies the exact inventory against the engine log, compares condition/action/pass counts and checks the site table. Use `--out` with a separate filename to inspect differences. A changed installation or mod can legitimately change the inventory.
