# Recon 47 - original KotOR save fields

Build `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`. The container layout and state ownership are
in [02_TECHNICAL_NOTES.md](02_TECHNICAL_NOTES.md) section 7, the byte layout in
[21_SAVE_BYTEPARITY.md](21_SAVE_BYTEPARITY.md). `savenfo.res` `LASTMODULE` selects the current nested module.

## Fields

- **IFO**: `Mod_Entry_Area`, `Mod_Entry_X/Y/Z`, `Mod_Entry_Dir_X/Y`. A saved module has `Mod_IsSaveGame=1` and
  `Mod_IsNWMFile=0`.
- **PC** (`Mod_PlayerList[0]`): name locstrings, abilities, current and maximum HP, XP, `ClassList`, `FeatList`,
  `Equip_ItemList`, `GoodEvil`, `CurrentForce`, `MaxForcePoints`. Force powers are in the per-level
  `LvlStatList[].KnownList0[].Spell` lists (read from a Jedi autosave).
- **Inventory**: `INVENTORY.ItemList` holds the unequipped items.
- **PARTYTABLE**: `PT_MEMBERS` lists NPC ids only; the PC is not a member (retail `00562c40` family).
  `PT_AVAIL_NPCS` is indexed by NPC id. The journal is `JNL_Entries` (`JNL_PlotID`, `JNL_State`).
- **GLOBALVARS**: `CatNumber`/`ValNumber`, `CatBoolean`/`ValBoolean` (bits MSB first), `CatString`/`ValString`, and
  `CatLocation`/`ValLocation` (six floats per entry).
- **GIT** lists: `Creature List`, `Door List`, `Placeable List`, `TriggerList`, `StoreList`, `Encounter List`,
  `WaypointList`, `SoundList`.

The engine's writer (`engine/src/kotor/SaveGame.cpp`, `GffWrite.cpp`) rebuilds the current module from live state and
keeps the other visited modules' archives as they were. It writes an empty `CombatRoundData` and an empty
`ActionList`, so combat rounds and queued actions are not restored. Whether retail loads a slot from this C++ writer
has not been tried. `tools/resources/kotor_save.py` is an independent validator.
