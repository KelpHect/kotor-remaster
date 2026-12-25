# K1 quest progression checks

The [route results](K1_QUEST_WALKS.tsv) list 55 routes, run across several builds in December 2026. Each covers a segment of the game. A passing route can still log a missing script, as recorded in the last column.

The Windows release engine ran headlessly with fixed time steps, normal damage, movement, object interactions, conversations, combat and transitions. The opening starts a new game. Other routes start from local original saves named in [CMakeLists.txt](../engine/CMakeLists.txt). No quest state is injected. A later save can test what happens after an obstacle but cannot prove the party could get there from an earlier save. These checks cover gameplay logic, not rendering, audio, movies, manual input or an uninterrupted campaign.

## Opening

The original scripts control the player's minimum health: `k_pend_area01` enables `SetMinOneHP` and `k_pend_1b_area` clears it. The player can reach one hit point on the bridge without `--walk-godmode`.

The `opening_full` walk starts a new Scoundrel at a fixed 0.05 s step, fights through the bridge, levels up, uses the droid dialogue and takes the escape pod to `STUNT_00`. It reaches the Taris apartment, recruits Carth, recovers and equips the Sith disguise, enters the Lower City, trades the disguise to Gadon for the papers and reaches journal stage 30 in `tar_m11aa` without a reload. A direct walk to `end_door15` stalls, so the route crosses the bridge through two intermediate points and direct navigation there is unverified.

## Verified outcomes by area

| Area | Observed outcome | Walks |
| --- | --- | --- |
| Dantooine | The Council route reaches the courtyard with `DAN_JEDI_CODE` from 0 to 1 and `DAN_JEDI_PLOT` at 3. After the Cort sequence, training with Zhar advances the plot from 2 to 3. | `dantooine_a`, `dantooine_cort` |
| Dantooine | Jon's assignment sets both quest flags to 1. A separate save with the Mandalorian objective complete allows turn-in, advancing `DAN_JON_STATE` from 1 to 3. Nemo's discussion sets `DAN_NEMOF_DONE` to 1. | `dantooine_jon`, `dantooine_jon_reward`, `dantooine_nemo` |
| Dantooine | From save 145 the party takes Jon's assignment, enters the grove and kills two pairs of hounds. Bolook's opening scene sets `DAN_BOLOOKF_DONE` and `DAN_BOLOOK_WEST` to 1. The investigation is open. | `dantooine_b` |
| Dantooine | The cave fight passes. A later return through the plains reaches Zhar and Vandar with `DAN_JEDI_PLOT=7` and `DAN_RUINS_GONE=1`. The galaxy map launches `STUNT_12` from the departure save. | `dantooine_c`, `dantooine_f`, `dantooine_d` |
| Dantooine | From save 165 the party handles the droid conversations, defeats both guardians, uses both terminals, reaches the Star Map and returns to `danm14aa` with `DAN_LIFE_DONE`, `DAN_DEATH_DONE` and `DAN_STARMAP_DONE` at 1. Selecting the distant exit from the map stops 58 m short, so the walk goes through the central chamber first. | `dantooine_e` |
| Taris | Gadon exchanges the Sith armor for papers and the Bastila search journal reaches 30. The Undercity gate sequence ends with `TAR_HENDAR=98` and Mission in the party. | `taris_2`, `taris_4` |
| Taris | Zelka accepts the serum. Gurney's follow-up ends with `Tar_RakSerum=1` intact and movement restored. Separate routes verify the disease flag reaching 99, Gendar's first talk, Sarna's invitation, Janice's droid sale state and Kebla's inventory flag. | `taris_serum`, `taris_outcasts`, `taris_gendar`, `taris_sarna`, `taris_janice`, `taris_kebla` |
| Taris | The forcefield route enters the upper sewers with Mission. From a post-rancor save the party defeats two enemies and takes the elevator to the Vulkar base. | `taris_forcefield`, `taris_vulkar` |
| Taris | From save 95 (Mission leading, `PT_SOLOMODE=1`) the party kills the chief, frees Zaalbar, passes the forcefield, uses the rancor bait and enters the Vulkar base without loading another save. From save 112 the odor vial and grenade deposit sets `TAR_RANCOREATING=1`, the rancor and both guards die and the elevator enters `tar_m10aa`. | `taris_5`, `taris_6` |
| Leviathan | The security menu allows logout. The detention terminal and dialogue change `Lev_Rescue` and `LEV_ELEVATOR` from 0 to 1. | `leviathan_security`, `leviathan_rescue` |
| Leviathan | From save 365 the Galaxy Map (planet 4) leads through `STUNT_16` and `ebo_m40aa` to `lev_m40aa` with `LEV_LEVEL=1` and `Lev_Escape=6`. The lift reaches the command deck with `LEV_LEVEL=2`. A post-Saul save reaches the hangar with `LEV_MALAK_SPAWN=1`, and a later hangar save crosses into `ebo_m40ad`. Continuous play from capture through the Saul and Malak encounters is unverified. | `leviathan_a`, `leviathan_command`, `leviathan_hangar`, `leviathan_escape` |
| Kashyyyk | The return to the Great Walkway succeeds. The `kas23_worrroz_01` dialogue route sets `kas_JaarakDead` and `kas_JaarakBolts` to 1. | `kashyyyk_g`, `kashyyyk_jaarak` |
| Manaan | From save 321 the party crosses two open linked doors into `manm26ab`. With zero copies of `w_sithkey`, `man26ab_door02` stays locked and names that key. Acquiring the key and entering the Sith base between saves 321 and 325 are unverified. | `manaan_b` |

In a separate check from save 168, approaching the map triggers `dan15_bastila`; after three replies a repeat attempt finds no passing start link. Which action sets `DAN_STARMAP_DONE` is not isolated.

## Unresolved scripts

Walks entered all 17 [affected modules](K1_DIALOGUE_LOOKUPS.tsv) and logged 10 of the 49 missing references in live game state. The other 39 are not confirmed. The engine logs only the first miss for a name in a module. The [static analysis and isolated tests](K1_DIALOGUE_COMPATIBILITY.md) cover all 55 sites.

| Dialogue | Missing name | What the walk established |
| --- | --- | --- |
| `end_trask01` | `k_pend_carth11` | Both opening routes still finish. |
| `dan13_cort` | `k_pdan_cort01`, `k_pdan_cort02` | The sequence returns control and training continues. The missing effects are unverified. |
| `dan14_nemo` | `0` | E26 shows two replies. The walk chooses R33. |
| `tar02_gurney021` | `k_ptar_gurneytal` | From E23 the automatic reply R24 has only the missing link to E24. The dialogue closes after the serum hand-in. |
| `tar02_kebla021`, `tar03_mission031`, `tar04_gendar041` | `talktest`, `talktoincrement`, `gendtalkcheck` respectively | The shop flag changes, the cantina conversation returns control and the Gendar flag changes. |
| `lev40_aacompdlg` | `0` | E9 presents six options, with the two failed conditions excluded. |
| `man26_gonto` | `0` | From save 321 Gonto's dialogue opens Pazaak. The card game is not completed. |

From save 352 in `manm28ac`, opening `man28ac_door01` and using the computer opens `man28ac_comp01`, which does not exercise `throw`. Reaching the Ebon Hawk does not exercise the swoop droid's eleven conditions.

## Taris after the sewers

These use separate slots from `K1_TarisSaves_2of2`. Each ran without a reported script failure. The logs still contain resource lookup misses (`v_con_light` model files, item templates, textures, lip sync, sound and probes for `****`), so they do not establish asset completeness.

| Slot | Walk | Last verified outcome |
| --- | --- | --- |
| 120 | `taris_garage_lift` | Both companions arrive in the garage. |
| 122 | `taris_garage` | The party refuses Kandon, defeats four opponents, takes the accelerator and reaches Bastila search journal stage 40. This save already has the garage key. |
| 126 | `taris_swoop_handoff` | Gadon's conversation takes the party to the race platform. |
| 129 | `taris_swoop_race` | The second race, confrontation, four kills, Bastila dialogue and hideout arrival pass in one run. |
| 130 | `taris_swoop_rescue` | Brejik and three guards die. Bastila's conversation takes the party to the hideout. |
| 142 | `taris_sith` | The party rides the lift, kills the governor, takes the codes and keeps them on returning to the main floor. It starts inside the base and stops before the exit. |
| 147 | `taris_estate` | Canderous and Carth go from Javyar's cantina through the estate, Hudrow's rescue, the hangar fight and boarding to `STUNT_06` with `Tar_Destroyed=1`. |
| 156 | `taris_hudrow` | Direct use of the cage release frees Hudrow. The party uses the terminal and reaches Davik's hangar dialogue. |

At slot 156 the original interaction checks sight above the floor, so no walkable line to the cage control is needed; the walk still needs an intermediate move to `46,146` on the way out. `Tar_HudrowFree` and `Tar_HawkSec` change from 0 to 1, but authorization alone leaves the hangar locked: the walk checks for `tar08_comppass`, uses the terminal branch that runs `k_ptar_openhang` and requires `tar08_davik082` at the door. The local `tar08_davbounty` creature template lists `tar08_comppass` as droppable, and the estate route loots it from the bounty hunter.

A retail save can have a different GIT object list from the module template, so restoring a snapshot by index against the template attaches saved state to unrelated objects. The engine keeps the original module GIT with the snapshot (schema 4 `snapshot_git` record); older checkpoints cannot reconstruct a different object order. `kotor_sith_checkpoint` imports slot 142, writes a checkpoint, reloads it and compares the stored GIT byte for byte with the original.

## Taris to Dantooine

One continuous run from slot 157 passes without a logged script failure: the hangar fight, boarding, the turret battle, Dantooine and training through the Enclave courtyard, ending in `danm14aa` with `DAN_JEDI_CODE=1` and `DAN_JEDI_PLOT=3`. It joins the two walks below and is not a separate registered route. The slot 147 run overlaps it at the hangar, but the two have not been joined. Gaps remain between returning from the garage and delivering the accelerator, and between Bastila's rescue, the Sith base and the cantina.

The [hangar walk](../engine/tests/walk/taris_hangar.walk) starts from save 157 with shield codes and hangar access. The party fights Davik and Calo, `TAR_ESTATEEXPLOSIONS` goes from 0 to 1, Davik's mask is recovered and the party boards. The original `k_ptar_calofade` queues a 1.5 second wait and a resume, then applies horror during the pause. The engine lets a disabled actor with a paused dialogue process leading waits up to the queued resume. That is a compatibility decision from the script and the observed stall at E4 in `tar08_calo082`; the original debilitation check at VA `0x005b4880` does not establish how retail schedules those actions.

The [escape walk](../engine/tests/walk/taris_escape.walk) starts from save 158 in the hangar, plays `STUNT_06` and `STUNT_07`, wins the turret battle in `m12ab`, returns to `ebo_m12aa` with `ebo_turret_done=1`, and continues through `danm13` to `danm14aa`, checking all seven global changes against the original saves.

The ship load reports `K_TARIS_DESTROYED` as missing. The installed ship area's GIT has no such waypoint, so the engine uses the module IFO entry at (52.76, 75.73, 1.80). Whether the original executable handles this target specially is unverified.

To reproduce the continuous version, join the hangar steps through looting with the escape walk. From the repository root with `KOTOR_INSTALL` set, in PowerShell:

```powershell
$out = New-Item -ItemType Directory -Force "$env:TEMP/k1-hangar-through-courtyard"
$hangar = Get-Content engine/tests/walk/taris_hangar.walk -Raw
$escape = Get-Content engine/tests/walk/taris_escape.walk -Raw
($hangar -split '(?m)^use ramp ', 2)[0] + $escape | Set-Content "$out/through.walk" -Encoding utf8
engine/build/msvc-release/kotor_engine.exe --module end_m01aa `
    --state-trace-load "saves/K1_TarisSaves_2of2/000157 - Game156" `
    --input-script "$out/through.walk" --null --headless --fixed-dt 0.0166667 `
    --no-audio --no-movies --saves-dir "$out/saves" --settings-file "$out/settings.ini"
```

## Longer Taris routes

Each row reached its objective from a different starting save without a reload and logged zero script failures.

| Slot | Walk | Observed outcome |
| --- | --- | --- |
| 14 | `taris_disguise` | Defeats the interrogation squad, takes and equips the commander's armor and passes the lift guard into the Lower City. |
| 120 | `taris_workshop` | Retrieves the garage key, defeats all four opponents, advances `tar_bastsearch` to 40 and returns to the main floor with the accelerator. The lift opens automatically. |
| 126 | `taris_races` | Completes both races, defeats Brejik and his guards and returns with Bastila to the hideout. The first run limits shift input to gear five. |
| 132 | `taris_messenger` | Leaves the hideout, meets the messenger and Canderous, buys T3 and reaches the Sith base. Selecting T3 alone avoids a companion interjection. |
| 137 | `taris_droid` | Buys T3 and leads the party through the base entrance with Bastila present. |

On slot 132 the apartment door's `OnOpen` script `k_ptar_extapt` opens party selection with action 712, and its exit callback `k_ptar_exitapt` uses action 509 to load `tar_m02aa` at `tar02_sw02af`, so the linked door transition must not unload `tar_m02af` first. On the first departure the same script queues a conversation on the door instead: its UTD supplies `tar02_doordlg`, and reply 1 runs `k_ptar_firstexit`, which opens party selection with Carth forced into the group.

In the workshop fight the walk driver can chase a patrol behind a locked dock door, so `taris_workshop` limits its clicks to the workshop group. General navigation to enemies behind locked doors is unsolved.

## Continuing a new Scoundrel

Engine checkpoints carry a new Scoundrel from the Bek base to `tar_m10aa`, in segments of longer runs that include retries after wipes. These runs used normal damage and no journal overrides.

* From the Bek base the party shows the papers to the patrol, whose conversation starts on approach, and uses the elevator. From the Undercity entrance, two grenades at the gate, `TAR_HENDAR=98`, Carth and Mission selected, into the sewers.
* The Outcast healer `Outcastwom44` is reachable before going underground. With no serum, reply `tar04_outwom044:13=1` runs `k_ptar_heal` and restores the party.
* Mission disarms the first `G_T_TRAP004` mine. After looting a medpac from `LowShdLndRubble` and `tar05_promcorpse`, the party kills the Gamorrean chief and `missdoor_dlg` starts on approach to the door.
* Approach (241.2, 182) and use `tar05_celltalker`; the trigger starts `missdoor_dlg` before the click resolves. Take the first replies and select Zaalbar and Mission.
* Leave through (241.2, 181) and (241, 174), use `tar05_ffcontrol` (`tar05_ff_dlg`) and cross into `tar_m05ab`. Collect the Bek plan and three synthesized odors from the severed arm, deposit a grenade and one odor in the corpse pile, and `TAR_RANCOREATING` goes to 1 with `tar05_stampy` dead.
* Before the guards, take the fourth level and three medpacs from `ChewdHmn` at (271.31, 311.70), use a frag grenade on `tar05_vulkar` and heal at 75%. The elevator then enters `tar_m10aa`.
* In the base, with the player leading, (193, 140), (181, 135) and (177, 135) reach two metal boxes with a medpac, a spike and parts. With Mission leading, the approach crosses back into the sewer.

The post-rancor guard fight reports two missing scripts after the player goes down. Both sewer modules name `nw_o0_dying` in `Mod_OnPlrDying` and `nw_o0_death` in `Mod_OnPlrDeath`; the two names occur together in 17 Taris module IFOs, and neither resource is in the installed 25,836-entry KEY index, Taris RIMs or Override directory. The original asks for the first only: `Mod_OnPlrDying` never runs, because its event goes to somebody who is dying (004dfa40) and the test for that always says no (0063e7f0). `Mod_OnPlrDeath` runs for each member of the party that goes down (004e0ac0, 004ef890), companions too, after the member's own OnDeath script.

### Vulkar security controls

The elevator panel (`VulkEleve`, `tar10_vulkelev`) rejects the one-spike option unconditionally. Its card check `k_ptar_mechid` looks for the tag `tar10_mechid`. The item template is `tar10_elevcar001`, droppable loot on `tar10_vulkpool` near (101.56, 103.13) and `tar10_vulkpoo005` near (111.36, 90.51). Inserting the card runs `k_ptar_turtrig2`.

The security station (`VulkSec` at 149.63, 109.07) uses `tar10_aacompdlg`: computer override, cameras, CAM-10E, shutdown. The spike checks are `k_con_com35` and `k_con_com33`; success leads to entry 17, which runs `k_tar_elevunlock` and references `Tar_VulkarElevator` and `tar10_thermturret`. The base costs are 2 and 8 spikes. The Scoundrel cannot afford the shutdown; Mission can, after which `Tar_VulkarElevator` is 1 and all three turrets lose their hostile flag. The party then passes the security door at (155.48, 134.93) and uses `tar10_elev02` into `tar_m10ac`.

The [security replay](../engine/tests/walk/taris_vulkar_security.walk) needs a local engine checkpoint taken before the terminal, which is not in the repository. Run it on a copy with `--module tar_m10aa --load --save <copy> --input-script <walk> --null --headless --fixed-dt 0.05 --no-audio --no-movies`.

### Garage and workshop

With depleted health a direct approach to the garage medpacs ends in a wipe. In solo mode via (40, 94), (40, 105.8) and (44, 105.8) the player takes `tar10_garagekey` from the desk, uses medpacs from the nearby metal box and passes (50, 98) and (65, 83) to the workshop. Refusing Kandon there wipes this party. **This combat failure is open.** Accepting his offer returns the party to `tar_m03aa` without the accelerator, with `Tar_KandonMission=1`, `tar_bastsearch=45` and `tar_vulkarbase=99` ([alternate branch replay](../engine/tests/walk/taris_kandon_deal.walk), from a local checkpoint with `--module tar_m10ac`).

## Retail behaviour behind these routes

Static observations from the local K1 `swkotor.exe` 1.0.3.0, SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`, image base `0x00400000` (virtual addresses).

### Approach and use

- At `004ee52e` the approach routine calls `00584c20` to choose between transformed use points by 3D distance. Field `+0x33c` is the `PreciseUse` column of `placeables.2da` (`00587170`). A 0.1 m approach requires that field, a zero fifth argument to `004ee440` and success from the standing test `004be5e0`. The usual stop is the actor radius plus 0.75 m (`0073e31c`). None of the 232 rows in this installation enable precise use, including row 54 for the invisible cage control.
- The reader `00585670` and writer `00586a70` identify `+0x44c` as `IsCorpse`. The extra 5 m at `004ee5a2` (`00743264`) belongs to that branch. The engine does not reproduce that corpse rule.
- `004f6000` passes zero as the fifth argument, adds 0.1 m to the caller's allowance at `004f608a` and checks sight to the use point with both ends raised 1.5 m at `004f6176`. The decompiler omits the final distance expression; the x87 instructions at `004f617f` through `004f61b2` compare squared horizontal distance with the square of stop distance plus allowance.
- The open action `0057e8c0` supplies zero additional allowance to `004f6000`; the dialogue action `0057a470` supplies 1 m.
- `005890d0` recognizes link flags 1 and 2. A tagged walk through an open linked door aims 2 m past its centre along the door normal. That is a test input choice; the engine's crossing trigger decides whether to change modules.

Engine differences: the planner only approximates the standing test and can replace a blocked destination with a safe spot (for an obstructed hook it accepts arrival within 2 m with a clear walkmesh ray, a limit derived from the planner's search distance). Movement enforces a 0.25 m minimum in `ScriptActions.cpp` and interactions keep a 0.6 m close-range allowance. The Galaxy Map pauses movement.

### Party, dialogue and alignment

- Solo mode: `00547ce0` to `00565500` stores the flag at offset `0x190` and calls `00563c60` when clearing it. Companion assist and formation behaviour is an engine choice.
- Alignment: `0052dfe0` (direction 3 subtracts, 2 adds, 1 moves toward 50), `005ae610` clamps to 0–100, `005a5110` (dark through 40, neutral 41–59, light from 60), `00547be0` sets absolutely.
- Credits: `0055d330` passes the stack count of a type 23 item to `004f3db0`, which caps the balance at 999,999,999. A placed pickup gets its stack from the item template; a script can supply a count, and a corpse can carry separate gold.
- The dialogue action `0057a470` posts an event to its target through `004b08d0`. The engine uses the target placeable's conversation when it has one and the caller names no resource (inferred; other speaker combinations need checks). The Taris race depends on it: `k_ptar_postrace` schedules action 204 on `RaceAnnoun031` with target `converse` and an empty resref, and `converse` resolves to the invisible placeable `invisible001` with `tar03_brejik031`.
- Bastila's equip script (`k_ptar_bastesc0`, `k_ptar_bastequip`) requires NPC attacks to be recomputed from worn items (2d8 + 2 with the double blade).
- `0066cb40` (turret) uses origin-relative bounds for a finite axis. `0059fc30` (speaker lookup) checks for the invalid object ID `0x7f000000`.

## Star Forge and ending

The animation family opens the installed conversations `m01aa_c04` and `end_55a` with the third-person avatar and checks that the participants' normal bodies are hidden, their stunt models visible, and the reverse on cleanup. It checks model visibility only, not rendered frames, camera composition or audio timing.

Both ending runs use separate original saves and skip video and audio.

* **Slot 545** (`finale_duel`, 0.05 s step) starts on the bridge before the duel and reaches the active dark-side credits, requiring `STUNT_54a`, the death flag, `STUNT_55a`, the credits flag and an active credits panel. The original `sta_malak_drain` reads the entering object with action 25 and checks `STA_MALAK_DRAIN`, so NPC volume crossings are needed for `sta_firstjedi_co` to start. Its introduction requests a missing script named `default`.
* **Slot 548** starts late in the duel with `G_FinalChoice=1`. The attack triggers `sta_firstjedi_co` at entry 8. The checks require `STA_MALAK_DEAD` and `CREDITPLAY` to change from 0 to 1 plus arrival in `STUNT_54a` and `STUNT_55a`.

The saved GIT in slot 545 has eight untagged trigger records with `SetByPlayerParty=1` whose heartbeat and other event fields contain the literal name `default`; the trap script itself is `k_trp_generic`. Slot 548 has no such heartbeat records.

Retail: VA `0x0058f140` handles events 12 and 13 using the object carried by the event. The loader `0x0058da80` reads type 2 as a trap and looks up detection and disarm difficulty by trap type; saved mines have type 2 without a `TrapFlag`. `0x0058d570` and `0x0058d4a0` check eligibility before a mine fires; the engine uses faction hostility and trap immunity, and the checks for an active creator and a matching key are unverified. For paused conversations, `0x0052d330` sets the pause field, `0x0052d520` queues the resume and `0x0057b320` clears the pause. `k_psta_endjump` schedules a resume after three seconds; the engine discards a duplicate self-directed start only when the placeable already owns the paused conversation and a resume is queued (inferred).

## Finding the next route

[The save comparison tool](../engine/scripts/audit_save_routes.py) reads one numbered series, compares signed number bytes and packed Boolean flags from `GLOBALVARS.res`, and with `--install` looks for door and trigger templates linked to the next saved module. It writes nothing.

```powershell
python engine/scripts/audit_save_routes.py 'saves/My kotor saves 1.1' --install "$env:KOTOR_INSTALL"
python engine/scripts/audit_save_routes.py saves/K1_TarisSaves_2of2 --first 157 --last 159 --all --install "$env:KOTOR_INSTALL"
```

A matching template is only a lead: it says nothing about whether a door is locked or which exit the player used. For example, Taris slots 158 and 159 have no direct link; in `ebo_bast_vision` the Dantooine path starts at E21, needs a Carth line at E22 and ends with R35 running `k_ebn12_dantrans`, which requests `danm13`.

## Repeat the checks

Configure the release build with the same K1 installation and save directories. CMake registers only tests whose saves exist, so check names and count before reading a pass. From the repository root in PowerShell, against a rebuilt engine:

```powershell
$routes = (Import-Csv docs/K1_QUEST_WALKS.tsv -Delimiter "`t").walk
$pattern = '^kotor_walk_(' + ($routes -join '|') + ')$'
ctest --test-dir engine/build/msvc-release -N -R $pattern
ctest --test-dir engine/build/msvc-release -V -R $pattern
ctest --test-dir engine/build/msvc-release -V -R '^kotor_sith_checkpoint$'
ctest --test-dir engine/build/msvc-release -V -R '^kotor_mine_checkpoint$'
ctest --test-dir engine/build/msvc-release -V -R '^kotor_(door_transition|walk_collision|family_pathfinding)$' -j 1
```

The walk commands are in [STEPS.md](../engine/tests/walk/STEPS.md).
