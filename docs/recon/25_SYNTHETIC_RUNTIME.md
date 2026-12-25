# 25 — Synthetic runtime proofs

Build SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`; addresses are
VAs (image base `0x400000`).

## 5. Synthetic two-group mesh

`tools/harness/sprint1_fixture_2group.py` appends a second copy of group 0 to the first mesh node
(type 0x21) of `p_carthh` and sets `+0x100/+0x104/+0x108/+0x10c/+0x110/+0x114/+0x118/+0x11c/+0x120`
to two-entry arrays / count 2. Placed in `Override/`, the retail engine loads it (pass 1 wins), reads
count 2 at relocation site `0x4a0c5e` and enters the per-group loop at `0x4a0ce0`.

**Open:** the process then exits without a crash report, before any draw loop runs (under Mesa
llvmpipe), so two-group drawing is unobserved.

## 6. Supermodel clip chain (verified live)

`p_carthh` names supermodel `S_Female02`. During creature animation, clip lookup `0x4822a0` scans
the child's local array (`+0x58`/`+0x5c`), recurses into the `+0x64` super link on a local miss
(disasm `0x482440` scan loop → `0x482463`), and a terminal miss returns 0. Playback `0x485bd0` and
query `0x484d20` fire with the same names (`default`, `pause1`, `listen`, `tlk*` talk clips).
