# Script corpus ledger

Corpus totals, action usage, recompile status and the calls with other arguments than declared are in
`09_SCRIPTS.md`.

## Tools

`tools/scripts/`: `ncs.py` (codec, readback and semantic modes), `actions.py` (772-entry table
loader, usage, anomaly detection), `status.py` (decompile-status classes), `corpus.py` (read-only
install scan and pairing ledger). The action id→name map comes from `artifacts/action_table.json`,
built from the shipped `nwscript.nss` prototype order and the table writes
(`02_TECHNICAL_NOTES.md` §3).

```bash
python tools/scripts/corpus.py --game-dir "<KOTOR_INSTALL>" \
  --table artifacts/action_table.json --out artifacts/scripts
python -m unittest discover -s tools/scripts/tests
```

## NSS ↔ NCS pairing

Pairing is by resref, case-insensitive.

| metric | value |
|---|---:|
| NSS occurrences, all in `data/scripts.bif` | 1,774 |
| NSS unique SHA-256 | 1,731 |
| base BIF NCS occurrences (`data/scripts.bif`) | 1,784 |
| unique NCS first seen in base BIF | 1,637 |
| unique NCS with a same-resref NSS anywhere | 1,680 (19.39% of 8,666) |
| unique NCS without any NSS | 6,986 (mostly module `_s` RIM scripts) |
| unique base NCS with base NSS | 1,611 / 1,637 (98.41%) |
| NSS resrefs with no matching NCS resref | 20 (e.g. `k_inc_*`, `e3_scripts`, `fightback`) |

## Per-module action usage

Over the 117 module `_s` RIMs there are 315,121 ACTION ops by occurrence (285,015 over the unique
corpus). Example: `end_m01aa` has 6,087 ACTION ops and 190 distinct actions (top: `Random` ×156,
`SetFacing` ×18, `PrintString` ×9).
