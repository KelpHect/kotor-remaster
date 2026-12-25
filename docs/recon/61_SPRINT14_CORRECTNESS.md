# Recon 61 - retail behaviour around loading saves

Target install: `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

- A module's start scripts run with the save already in place. Traced on retail with a Taris save:
  `k_pebn_pophawk` finds Carth available in PARTYTABLE, destroys the placed Carth and calls `SpawnAvailableNPC`.
- `k_ptar_carstr_en` does not fire on that load, although the player loads inside trigger `tar02_carstr`: a trigger
  the player already stands in is not entered.
- The `end_m01aa` GIT references the dialogue `end_carth001`, which that module's resources lack (it ships in
  `end_m01ab_s.rim`, and retail plays it on entering `end_m01ab`).
- Entering each of the 117 modules on retail runs 178 distinct script actions.
- The install has 1,043 distinct dialogues: 22,572 entries, 25,300 replies and 67,395 links, none of them pointing
  nowhere, and 22 camera models.
