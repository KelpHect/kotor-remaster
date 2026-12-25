# Recon 59 - faction reputation: repute.2da and REPUTE

Target install: `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

## repute.2da

A square 21 x 21 table (V2.b) with an unusual layout:

- the row label is the numeric faction id (`0`..`20`);
- column 0 (`label`) holds the faction name, not a relation;
- row 0 holds the player's relations to factions 1..20;
- cell `[faction][column]` (column >= 1) is that faction's standing toward the faction with that id.

Names in id order: `Player`, `Hostile_1`, `Friendly_1`, `Hostile_2`, `Friendly_2`, `Neutral`, `Insane`, `ptat_Tuskan`,
`glb_xor`, `Surrender_1`, `Surrender_2`, `Predator`, `Prey`, `Trap`, `Endar_Spire`, `Rancor`, `Gizka_1`, `Gizka_2`,
`Czerka`, `Zone_Controller`, `Sacrifice`.

Player relations are symmetric. Faction-to-faction cells are directional: `Friendly_1` and `Friendly_2` stand at 0
toward `Trap` and `Friendly_1` toward `Rancor`, who stand at 50 toward them; `Insane` stands at 50 toward `Czerka` and
gets 0 back. A faction is not always its own friend either: `Insane` stands at 0 toward itself, `Surrender_1`,
`Surrender_2`, `Predator`, `Prey`, `Trap`, `Rancor` and `Sacrifice` at 50.

## Friend, enemy, neutral

`CSWSObject::GetReputation` (0057cb80) says how one object stands toward another:

1. 50 when the other does not exist, or when either has no faction.
2. An area of effect counts as whoever made it, on both sides.
3. 100 toward itself, and between two members of the party (00513ff0). A member of the party counts as faction 0,
   whatever faction its template names.
4. Everything else is the table's cell `[own faction][other's faction]` (0052b420, 50 for a faction the table does not
   have), cut to 0..100.

The bands are the same at all 47 places that ask: **10 or less is an enemy, 90 or more a friend, neutral between**.
0057cd90 gives them as 2, 1 and 0. No place compares with 50.

- `GetIsEnemy`, `GetIsFriend` and `GetIsNeutral` (00537ce0) ask how the **first** argument stands toward the second,
  which is the caller when it is left out. A placeable is an enemy only when its `placeables.2da` row says `Hostile`
  (+0x340).
- `GetNearestCreature` with a reputation criterion (0054b550) asks how the candidate stands toward the searcher.

## Saved REPUTE

`REPUTE` is a `FAC ` GFF:

- `FactionList`: 21 structs with `FactionName`, `FactionParentID` (-1) and `FactionGlobal` (1);
- `RepList`: 405 structs with `FactionID1`, `FactionID2`, `FactionRep`.

405 = 441 - 36: every pair whose value is 100 is omitted, and a missing pair means 100. A Taris save matches
`repute.2da` except `Player / ptat_Tuskan`, stored as 50 after play.

The engine also lets a faction with a `FactionParentID` and no cell of its own take its parent's
(`engine/src/game/Factions.cpp`); that rule is not traced from retail.
