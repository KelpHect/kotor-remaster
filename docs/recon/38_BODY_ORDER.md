# 38 - How the shipped script compiler emitted KOTOR 1 scripts

Behaviour of the compiler that built the shipped NCS files, found by recompiling decompiled source to the same bytes
(build SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`).

- Function bodies are placed in the order their calls are discovered, and call arguments are discovered right to left.
  This changes the output for `k_pend_chest02`, `k_ren_visionland` and `k_sup_galaxmap` (`tools/compiler/README.md`).
  `-v129` selects the pre-1.30 rules, which do not emit the extra `NOP`.
- Trailing default arguments are omitted from the call, so a recompile needs a `nwscript.nss` prototype with the call's
  own argument count. Examples are `DestroyObject`, `ShowPartySelectionGUI`, `StartNewModule`, `EndGame`,
  `PlayPazaak`, `BeginConversation` and `ActionStartConversation` (some scripts pass 5 arguments, others 11 of the
  header's 12).
- A `return vN;` can leave two identical cleanup blocks; source recovery needs the duplicate trailing return.
- Unreachable statements after `return` are still emitted. `k_pkas_news_01` to `_04` end with a dead
  `SetGlobalNumber("tat_LinesChecked", 0);`, and `k_plev_space_hb` has a whole party-damage loop (spacewalk counter,
  party index, party member) after `return;`.
