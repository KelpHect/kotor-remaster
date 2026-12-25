# Recon 43 - rule table layout

Facts about the 2DA tables of the KotOR 1.0.3.0 install
(`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`).

- `cls_atk_*` and `cls_st_*` rows are indexed by `level-1`: the row labels start at 0 while the `level` column starts
  at 1.
- `exptable` row `level=2, xp=1000` is the first level-up threshold. The last row holds `0xFFFFFFFF`, a hex sentinel
  that does not fit a signed 32-bit integer.
- `baseitems.equipableslots` is a hexadecimal mask (Long Sword `0x00030`).

`end_trask01.dlg` has 19 conditional `StartingList` entries. At the start of the game `k_pend_trask00` returns 1 and
entry 54 is picked.
