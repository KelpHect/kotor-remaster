# Recon 59 - faction reputation: repute.2da and REPUTE

Target install:
`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

## repute.2da

A square 21 x 21 table (V2.b) with an unusual layout:

- the row label is the numeric faction id (`0`..`20`);
- column 0 (`label`) holds the faction name, not a relation;
- row 0 holds the player's relations to factions 1..20;
- cell `[faction][column]` (column >= 1) is that faction's standing toward the faction with that id.

Names in id order: `Player`, `Hostile_1`, `Friendly_1`, `Hostile_2`, `Friendly_2`, `Neutral`, `Insane`,
`ptat_Tuskan`, `glb_xor`, `Surrender_1`, `Surrender_2`, `Predator`, `Prey`, `Trap`, `Endar_Spire`, `Rancor`,
`Gizka_1`, `Gizka_2`, `Czerka`, `Zone_Controller`, `Sacrifice`.

Player relations are symmetric; faction-to-faction cells are directional. Standing 0 is hostile, 50 neutral, 100
friendly, and below 50 counts as hostile.

## Saved REPUTE

`REPUTE` is a `FAC ` GFF:

- `FactionList`: 21 structs with `FactionName`, `FactionParentID` (-1) and `FactionGlobal` (1);
- `RepList`: 405 structs with `FactionID1`, `FactionID2`, `FactionRep`.

405 = 441 - 36: every pair whose value is 100 is omitted, and a missing pair means 100. A Taris save matches
`repute.2da` except `Player / ptat_Tuskan`, stored as 50 after play.

The engine also lets a faction with a `FactionParentID` and no cell of its own take its parent's
(`engine/src/game/Factions.cpp`); that rule is not traced from retail.
