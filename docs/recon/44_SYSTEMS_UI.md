# Recon 44 - store, encounter and loot templates

Data layout in the KotOR 1.0.3.0 install
(`0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`).

## Stores

- A GIT `StoreList` entry names its template in `ResRef`, not `TemplateResRef`.
- The template is a UTM (type 2051): `Tag`, `LocName`, `MarkUp`, `MarkDown`, `BuySellFlag` (1 sells to the player,
  2 buys from the player), and `ItemList` structs with `InventoryRes` and `Infinite`. A store can list the same item
  resref more than once.
- Items are UTI (type 2025) templates with `BaseItem`, `Cost`, `StackSize`, `Identified`, `Tag`, `LocalizedName`.
- The K1 action table has no call that sets a store's gold.
- Example: `tar_m02ac` has 7 stores, and `keblastore` has 41 stock entries with MarkUp/MarkDown 100/40.

Neither the UTM templates nor the GIT store records carry a faction or reputation field.

## Encounters

- A GIT `Encounter List` entry has `TemplateResRef`, a position, a `Geometry` polygon and a `SpawnPointList`.
  Geometry points are relative to the encounter position; spawn-point `X/Y/Z` are world coordinates, with
  `Orientation`.
- The template is a UTE (type 2040): `Active`, `Difficulty`, `MaxCreatures`, `RecCreatures`, `ResetTime`, `Respawns`
  (0 none, -1 unlimited, otherwise a count), `SpawnOption` and `CreatureList`. Each creature row has `ResRef` (UTC),
  `Appearance`, `CR` and `SingleSpawn`.

`tar_m03aa` has four encounter volumes, and eight creatures spawn from them on module entry.

## Placeable loot

A UTP (type 2044) placeable carries its contents in `ItemList`, one struct per item with `InventoryRes`.
