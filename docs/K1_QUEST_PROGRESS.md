# K1 quest progression checks, 22 December 2026

The [route results](K1_QUEST_WALKS.tsv) combine 55 routes across several builds. The combat follow-up replayed the first 36 routes. Later checks cover the opening through Taris arrival, additional Taris objectives, the escape and the Star Forge. Each route covers a specific segment of the game. A passing route can still log a missing script, as recorded in the last column.

The Windows release engine ran headlessly with fixed time steps, normal damage, movement, object interactions, conversations, combat and transitions. The opening started a new game. Other routes started from the local original saves named in [CMakeLists.txt](../engine/CMakeLists.txt). No quest state was injected. A later save can test what happens after an obstacle but cannot prove the party could get there from an earlier save. These checks cover gameplay logic. They do not validate rendering, audio, movies, manual input or an uninterrupted campaign.

## What changed in play

The original opening scripts control the player's minimum health. The log shows `k_pend_area01` enabling `SetMinOneHP` and `k_pend_1b_area` clearing it. The player reached one hit point on the bridge. The walk did not enable `--walk-godmode`.

The 166-step `opening_full` walk started a new Scoundrel at a fixed 0.05 s step. It checked Trask's proximity, fought through the bridge, leveled up, used the droid dialogue and took the escape pod to `STUNT_00`. The route reached the Taris apartment at step 101, recruited Carth, recovered and equipped the Sith disguise, entered the Lower City, removed the disguise and traded it to Gadon for the papers. It reached journal stage 30 in `tar_m11aa` after 815.4 seconds of simulation without a reload. A direct walk to `end_door15` stalled. The route crosses the bridge via two intermediate points, so direct navigation there remains unverified.

| Area | Observed outcome | Evidence |
| --- | --- | --- |
| Dantooine | The Council route reached the courtyard with `DAN_JEDI_CODE` changing from 0 to 1 and `DAN_JEDI_PLOT` at 3. After the Cort sequence, training with Zhar advanced the plot from 2 to 3. | `dantooine_a`, `dantooine_cort` |
| Dantooine | Jon's assignment set both quest flags to 1. A separate save with the Mandalorian objective complete allowed turn-in, advancing `DAN_JON_STATE` from 1 to 3. Nemo's discussion set `DAN_NEMOF_DONE` to 1. | `dantooine_jon`, `dantooine_jon_reward`, `dantooine_nemo` |
| Dantooine | The cave fight passed. A later return through the plains reached Zhar and Vandar with `DAN_JEDI_PLOT=7` and `DAN_RUINS_GONE=1`. The galaxy map launched `STUNT_12` from the departure save. | `dantooine_c`, `dantooine_f`, `dantooine_d` |
| Taris | Gadon exchanged the Sith armor for papers and the Bastila search journal reached 30. The Undercity gate sequence ended with `TAR_HENDAR=98` and Mission in the party. | `taris_2`, `taris_4` |
| Taris | Zelka accepted the serum. Gurney's follow-up ended with `Tar_RakSerum=1` intact and movement restored. Separate routes verified the disease flag reaching 99, Gendar's first talk, Sarna's invitation, Janice's droid sale state and Kebla's inventory flag. | `taris_serum`, `taris_outcasts`, `taris_gendar`, `taris_sarna`, `taris_janice`, `taris_kebla` |
| Taris | The forcefield route entered the upper sewers with Mission. From a post-rancor save, the party defeated two enemies and took the elevator to the Vulkar base. | `taris_forcefield`, `taris_vulkar` |
| Leviathan | The security menu allowed logout. The separate detention terminal and subsequent dialogue changed `Lev_Rescue` and `LEV_ELEVATOR` from 0 to 1. | `leviathan_security`, `leviathan_rescue` |
| Leviathan | The lift took the rescued party to the command deck and changed `LEV_LEVEL` from 1 to 2. A post-Saul save reached the hangar deck and set `LEV_MALAK_SPAWN=1`. A later hangar save crossed into `ebo_m40ad`. | `leviathan_command`, `leviathan_hangar`, `leviathan_escape` |
| Kashyyyk | The return to the Great Walkway succeeded. The separate `kas23_worrroz_01` dialogue route set `kas_JaarakDead` and `kas_JaarakBolts` to 1. | `kashyyyk_g`, `kashyyyk_jaarak` |

## Previously unresolved scripts

Across registered routes and supplemental probes the engine entered all 17 [affected modules](K1_DIALOGUE_LOOKUPS.tsv). Logs identified **10 of the 49 references** in live game state. The remaining 39 were not confirmed by these runs. The engine logs the first miss for a name in a module, so this is not a count of individual calls. See the [static analysis and isolated tests](K1_DIALOGUE_COMPATIBILITY.md) for all 55 sites.

| Dialogue | Missing name | What the walk established |
| --- | --- | --- |
| `end_trask01` | `k_pend_carth11` | Both opening routes still finished. |
| `dan13_cort` | `k_pdan_cort01`, `k_pdan_cort02` | The sequence returned control and training continued. The missing effects remain unverified. |
| `dan14_nemo` | `0` | E26 showed two replies. The walk chose R33. |
| `tar02_gurney021` | `k_ptar_gurneytal` | From E23 the automatic reply R24 has only the missing link to E24. The dialogue closed after the serum hand-in. |
| `tar02_kebla021`, `tar03_mission031`, `tar04_gendar041` | `talktest`, `talktoincrement`, `gendtalkcheck` respectively | The shop flag changed, the cantina conversation returned control and the Gendar flag changed. |
| `lev40_aacompdlg` | `0` | E9 presented six options, with the two failed conditions excluded. The test selected R11 and walked away. |
| `man26_gonto` | `0` | A supplemental run from save 321 reached Gonto's dialogue and opened Pazaak. The card game was not completed. |

The other supplemental area check started from save 352 in `manm28ac`, opened `man28ac_door01` and used the computer. It opened `man28ac_comp01`. This does not exercise `throw`. Likewise reaching the Ebon Hawk does not exercise the swoop droid's eleven conditions. Visits and specific script calls are different measures.

## Combat and companion follow-up

| Walk | Verified progression |
| --- | --- |
| `dantooine_b` | From save 145 the party took Jon's assignment and entered the grove. The two nearby pairs of hounds died. The walk checks both tags and the exact local counts. Bolook's opening scene changed `DAN_BOLOOKF_DONE` from 0 to 1 and set `DAN_BOLOOK_WEST=1`. The investigation itself remains open. |
| `taris_5` | Save 95 had Mission leading with `PT_SOLOMODE=1`. After turning solo off and selecting the player, the party killed the chief. Mission and Carth were 2.07 m and 1.70 m away after combat. The player freed Zaalbar, selected Zaalbar and Mission, passed the forcefield, used the rancor bait and entered the Vulkar base without loading another save. |
| `taris_6` | Save 112 supplied three odor vials in the severed arm and two frag grenades in the pile. The party took both grenades, increasing its count from 9 to 11, and put back one grenade and one vial. The encounter changed `TAR_RANCOREATING` from 0 to 1. The rancor died, both Vulkar guards died and the elevator entered `tar_m10aa`. |

These three walks reported no script failures. In the 62-step continuous Taris route the party fights near the severed arm before approaching the rancor room. Fighting later pulled the player back outside and the direct approach to the pile failed. The earlier lethal rancor fight still has unresolved `nw_o0_dying` and `nw_o0_death` lookups. The passing route uses the bait puzzle. The direct walk from the cell to the forcefield stalled near a doorway, so the passing route lines up with that door first. A Mission-led attempt also stalled near the cell after Mission went down.

Hydralysis on the build identified below confirmed the solo setter path from `00547ce0` to `00565500`. It stores the flag at offset `0x190` and conditionally calls `00563c60` on clearing it. The new assist and formation behavior is an engine choice. When a companion leads, the idle player character can assist against a visible hostile while respecting solo mode. Beyond 5 m, followers aim for the leader's walkable position before spreading into formation. Normal collision and door checks remain active.

The container screen now supports placing one unequipped, non-plot item. The tests use the same transfer function and inventory disturbance hook. Original save container stacks are expanded into the scene's per-unit list. This preserves quantities, without promising identical stack grouping on export. The headless checks do not exercise mouse input or the rendered inventory screen.

Eleven other tests passed on this build. They covered file formats, item transfers, loot, party control, companion behavior, combat, actions and save loading including an original-save round trip. The item test checks that one unit leaves a stack, can be recovered, and cannot be placed in a closed container. The companion test checks that sound alone does not trigger an assist, solo mode prevents it and a visible enemy allows it.

## Navigation follow-up

Hydralysis inspected the local 32-bit K1 `swkotor.exe` 1.0.3.0 with image base `0x00400000` and SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`. The following addresses are virtual addresses in that build. These are static observations. The gameplay results below come from the project engine.

- At `004ee52e`, the approach routine calls `00584c20` to choose between transformed use points using 3D distance. IDA 9.5 via Hydralysis traced field `+0x33c` to the `PreciseUse` column of `placeables.2da` in `00587170`. A 0.1 m approach requires that field, a zero fifth argument to `004ee440` and success from the standing test `004be5e0`. The usual stop is the actor radius plus 0.75 m (`0073e31c`). None of the 232 rows in this installation enable precise use, including row 54 for the invisible cage control.
- The reader at `00585670` and writer at `00586a70` identify `+0x44c` as `IsCorpse`. The extra 5 m at `004ee5a2` (`00743264`) belongs to that branch. The engine does not yet reproduce that separate corpse rule.
- `004f6000` passes zero as the fifth argument. It adds 0.1 m to the caller's allowance at `004f608a` and checks sight to the use point with both ends raised by 1.5 m at `004f6176`. The decompiler omitted the final distance expression. The x87 instructions at `004f617f` through `004f61b2` compare squared horizontal distance with the square of the stop distance plus allowance.
- `005890d0` recognizes link flags 1 and 2. A tagged walk through an open linked door now aims 2 m past its centre along the door normal. This is a test input choice. The existing engine crossing trigger decides whether to change modules.
- The project planner can replace a blocked destination with a safe spot. For an obstructed hook the engine accepts this correction only after arrival within 2 m of the hook with a clear walkmesh ray. The normal object reach check still applies. The 2 m limit is an engine safeguard derived from the planner's search distance.
- The Galaxy Map pauses movement. The walk driver now checks the actual use result while that screen is open. The old test timed out even after the map opened.

The engine now reads the same column and uses its sight test against walls and closed doors. The open action at `0057e8c0` supplies zero additional allowance to `004f6000`. Other callers differ, including the dialogue action at `0057a470` with 1 m. The planner approximates the standing test. Movement still enforces a 0.25 m minimum in `ScriptActions.cpp` and interactions retain a 0.6 m close-range allowance and an independent object reach check. If the radius-based offset falls inside the model, the planner searches around the hook to avoid stacking the offset and its safe-spot correction.

From save 165, `dantooine_e` handled the droid conversations, defeated both guardians, used both terminals, accessed the Star Map and returned to `danm14aa`. It confirmed `DAN_LIFE_DONE`, `DAN_DEATH_DONE` and `DAN_STARMAP_DONE` were each 1. All 35 steps passed without a logged script failure. Selecting the distant exit directly from the map still stopped 58 m short. The passing walk goes through the central chamber before selecting the exit.

In the separate save 168 check, approaching the map triggered `dan15_bastila`. The player chose three replies before a repeat attempt found no passing start link. The map use completed, `DAN_STARMAP_DONE` was 1 and the player returned through `man15_door02` to `danm14aa` with no logged script failures. This sequence does not isolate which action set the flag.

From save 365, `leviathan_a` used the Galaxy Map and selected planet 4. The engine entered `STUNT_16`, then `ebo_m40aa`, then the detention area `lev_m40aa` with `LEV_LEVEL=1` and `Lev_Escape=6`. The 11 steps passed without a logged script failure. Continuous play from capture through the Saul and Malak encounters remains unverified.

From save 321, `manaan_b` crossed two open linked doors on foot and reached `manm26ab`. Approaching `man26ab_door02` to 2.5 m, the party had zero copies of `w_sithkey`. The door refused the open attempt, remained locked and named that key. The 18 steps passed without a logged script failure. This verifies the locked entrance only. Acquiring the key and entering the Sith base between saves 321 and 325 remain unverified.

### Earlier navigation regression results

The nine gameplay reruns were `dantooine_d`, `dantooine_e`, `kashyyyk_g`, `leviathan_a`, `leviathan_command`, `leviathan_escape`, `leviathan_security`, `manaan_b` and `taris_forcefield`. The first parallel run exposed the ruins exit and Manaan approach problems described above. Both revised walks passed on replay. The Leviathan security menu still logged the missing script `0`.

The separate door transition and collision tests passed. Four timing assertions in `kotor_family_pathfinding` failed during the parallel run. Running it alone left one failure in 137 assertions. The slowest of 2,000 long queries in `end_m01aa` took 2.248 ms against a 1.667 ms limit. The mean was 0.091 ms. No timing threshold was changed.

## Taris after the sewers

The following checks use separate slots from `K1_TarisSaves_2of2`. Each ran without a reported script failure.

The same release build passed 17 targeted tests in three batches. These comprised the eight walks below plus the action, combat, companion, item and party families, world simulation, engine save/load, original save loading and the Sith checkpoint. The logs still contain resource lookup misses, including `v_con_light` model files, item templates, textures, lip sync, sound and probes for the placeholder `****`. A failed lookup can be followed by a fallback. This run does not establish asset completeness.

| Slot | Walk | Last verified outcome |
| --- | --- | --- |
| 120 | `taris_garage_lift` | Both companions arrived in the garage. |
| 122 | `taris_garage` | The party refused Kandon, defeated four opponents, took the accelerator and reached Bastila search journal stage 40. This save already had the garage key. |
| 126 | `taris_swoop_handoff` | Gadon's conversation took the party to the race platform. |
| 129 | `taris_swoop_race` | The second race, confrontation, four kills, Bastila dialogue and hideout arrival passed in a single 24-step run. |
| 130 | `taris_swoop_rescue` | Brejik and three guards died. Bastila's conversation took the party to the hideout. |
| 142 | `taris_sith` | The party rode the lift, killed the governor, took the codes and kept them on returning to the main floor. This starts inside the base and stops before the exit. |
| 147 | `taris_estate` | The 60-step route took Canderous and Carth from Javyar's cantina through the estate, Hudrow's rescue, the hangar fight and boarding to `STUNT_06` with `Tar_Destroyed=1`. |
| 156 | `taris_hudrow` | Direct use of the cage release freed Hudrow. The party used the terminal and reached Davik's hangar dialogue. |

Slot 156 reproduced a failure at 1.10 m from the cage control. The original interaction checks sight above the floor. Requiring a walkable line to the control blocked the interaction. The updated walk uses the control directly. It still needs an intermediate move to `46,146` on the way out. Both `Tar_HudrowFree` and `Tar_HawkSec` changed from 0 to 1, but authorization alone left the hangar locked. The walk checks for `tar08_comppass`, uses the terminal branch that runs `k_ptar_openhang` and requires `tar08_davik082` at the door.

The first Sith base return awarded combat XP for objects with waypoint tags. A retail save can have a different GIT object list from the module template. Restoring a snapshot by index against the template attached saved state to unrelated objects. The engine now keeps the original module GIT with the snapshot and uses it on return. Schema 4 engine saves include an optional `snapshot_git` record for those modules. Older checkpoints without the record cannot reconstruct a different original object order. The walk checks that all matches for `tar09_sw09aa06` and `tar09_mnarmory` are waypoints on both visits. The rerun logged only the governor kill.

The estate test originally stopped after 16 steps. The longer run first reached Hudrow without a computer pass. The local `tar08_davbounty` creature template lists `tar08_comppass` as droppable. The verified route loots the pass from the bounty hunter, checks both authorization flags, opens the hangar and recovers Davik's mask before boarding. This longer run used the same save and release executable as the registered test and supplied all 60 steps directly to the walk driver. The registered walk now contains those steps.

The separate `kotor_sith_checkpoint` test imports slot 142, writes a schema 4 engine checkpoint to an isolated profile, reloads it and compares the stored GIT byte for byte with the original. This passed alongside the world simulation and save/load checks.

### Why the race restarted

The original race check reached sixth gear, returned to `tar_m03af` with `Tar_SwoopRace=1` and found Brejik alive. Extending the run exposed an automatic second race. The announcer had reopened the registration menu. These checks narrowed the cause.

1. In the installed `tar03_mechanic` dialogue the winning branch reaches R40 or R41, both running `k_ptar_postrace`. Its compiled script creates Brejik and schedules action 204 on `RaceAnnoun031` with target `converse` and an empty dialogue resource name.
2. The module GIT resolves `converse` to the invisible placeable `invisible001`. Its template specifies `tar03_brejik031`. The announcer's own template specifies `tar03_announcer`, whose first choice leads back to the race.
3. IDA shows the dialogue action at `0057a470` posting an event to the target via `004b08d0`. The engine now uses the target placeable's conversation when one exists and the caller supplied no explicit resource. This is a narrow rule inferred from the event and game data. Other speaker combinations still need separate checks.
4. With the change, the same race led to the mechanic, `tar03_brejik031` and combat. The test uses steering and gear shifts. It never writes a score or quest flag.

The first continuous fight timed out after 180 simulated seconds. The combat log showed Bastila attacking unarmed for 1d2 + 2. In slot 130 she used 2d8 + 2. The dialogue runs `k_ptar_bastesc0` and `k_ptar_bastequip`, which reference the double-bladed weapon and the equip action. The equipment code had updated the model and effects but kept the weapon profile calculated at spawn. Recomputing the NPC's attacks from the worn items restored 2d8 + 2. The four opponents fell in 56.7 simulated seconds. The walk then confirmed Brejik was dead and followed Bastila's dialogue to `tar_m02af`.

## Taris to Dantooine

**The continuous run passed all 70 steps without a logged script failure.** It loaded slot 157 once, fought in the hangar, boarded the ship, won the turret battle, reached Dantooine and completed training through the Enclave courtyard. The final module was `danm14aa` with `DAN_JEDI_CODE=1` and `DAN_JEDI_PLOT=3`. This joins the two tests below and is not counted as another registered route. The separate slot 147 run overlaps this route at the hangar. The two runs have not been joined. Gaps remain between returning from the garage and delivering the accelerator, and between Bastila's rescue, the Sith base and the cantina.

The [hangar walk](../engine/tests/walk/taris_hangar.walk) started from Taris save 157 with the shield codes and hangar access already acquired. The party fought Davik and Calo, saw `TAR_ESTATEEXPLOSIONS` go from 0 to 1, recovered Davik's mask and boarded the ship. All 18 steps passed with zero logged script failures.

The original hangar script `k_ptar_calofade` queues a 1.5 second wait and a resume, then applies horror during the pause. The earlier walk stalled at E4 in `tar08_calo082`. The engine now allows a disabled actor with a paused dialogue to process leading waits up to the queued resume. Other orders remain blocked. This is a compatibility decision based on the installed script and the observed stall. The original executable's debilitation check at VA `0x005b4880` alone does not establish how retail schedules those actions.

The [escape walk](../engine/tests/walk/taris_escape.walk) started from Taris save 158 in the hangar. After boarding, it played through `STUNT_06` and `STUNT_07`, aimed and fired in `m12ab` (36 shots, 24 hits) and returned to `ebo_m12aa` with `ebo_turret_done=1`. The arrival conversation took the party to `danm13`. The walk checked all seven changes from the original saves and continued through the Council, the code test and training to `danm14aa`. All 57 steps passed with zero logged script failures. Save 159 was used only for comparison.

Before the fix, the ship conversation ended after the first line even when dialogue skipping was disabled. Destroying a travelling companion's old body removed its tag. Spawning the companion again could reuse the object ID without restoring the lookup. The party test now destroys and respawns a companion and checks that exactly one object is found by tag.

Both registered walks and the five action, party, companion, combat and 3D minigame tests passed together on the final release build. The separate 33-step `dantooine_a` walk also passed before the party and pause fixes.

The ship load reported that `K_TARIS_DESTROYED` was missing. The installed ship area's GIT has no such waypoint. The engine used the module IFO entry at (52.76, 75.73, 1.80) and the conversation completed. Whether the original executable handles this target specially remains unverified.

To reproduce the continuous version, combine the hangar steps through looting with the entire escape walk. The only save loaded is slot 157. From the repository root with `KOTOR_INSTALL` set, run the following in PowerShell.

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

The original creature checks used `count=` in several walks, but the driver treated it as an extra word. It now requires an exact number of matches. The old logs independently show the requested counts with every match dead for `g_kathhound01a` (2), `g_kathhound02` (2), `tar04_gamraidleader` (1) and `tar05_vulkar` (2). The option checker also scans `expect dead` and `expect alive` for unrecognized keys.

These runs reached the listed objectives without a reload within each row. Each used a different starting save and logged zero script failures.

| Slot | Walk | Observed outcome |
| --- | --- | --- |
| 14 | `taris_disguise` | Defeated the interrogation squad, took and equipped the commander's armor and passed the lift guard into the Lower City. |
| 120 | `taris_workshop` | Retrieved the garage key, defeated all four opponents, advanced `tar_bastsearch` to 40 and returned to the main floor with the accelerator. The lift opens automatically. |
| 126 | `taris_races` | Completed both races, defeated Brejik and his guards and returned with Bastila to the hideout. The first run limits shift input to gear five. |
| 132 | `taris_messenger` | Left the hideout, met the messenger and Canderous, bought T3 and reached the Sith base. Selecting T3 alone avoids a companion interjection on the way. |
| 137 | `taris_droid` | Bought T3 and led the party through the base entrance with Bastila present. |

On slot 132, the apartment door's `OnOpen` script `k_ptar_extapt` opens party selection with action 712. Its exit callback `k_ptar_exitapt` uses action 509 to load `tar_m02aa` at `tar02_sw02af`. Immediately following the door link used to unload `tar_m02af` before the callback could run. The test checks that party selection still happens inside the hideout. The original callback now performs the transfer.

On the first departure the same script queues a conversation on the door instead. Its UTD supplies `tar02_doordlg`. Reply 1 runs `k_ptar_firstexit`, which schedules party selection with Carth forced into the group. The loader now reads the door conversation and preserves it when older engine checkpoints have an empty field. The engine defers the linked transition while that conversation is queued.

Before the fix a new Scoundrel left the apartment alone. The first attempt against the commander ended in a party wipe. Replaying the same apartment checkpoint after the fix brought up the dialogue, selected Carth and kept him in the next area. All 69 steps passed through Gadon's exchange, with one set of papers, no remaining disguise, journal stage 30 and zero script failures.

In a repeat of the workshop fight, the walk driver chased a separate patrol behind a locked dock door after defeating the workshop group. Reducing the radius still failed because the driver measured it from the nearest party member. The 42-step walk now limits the driver's clicks to the workshop group, checks both Kandon tags and verifies exactly two dead guards. It finished with zero script failures. Other creatures continued to run their normal AI. This does not resolve general navigation to enemies behind locked doors.

## Continuing the Scoundrel's saves

The 69-step replay left an engine checkpoint at the Bek base. From there the party returned to the Lower City, showed the papers to the patrol and used the elevator. The patrol conversation started on approach. Asking for a second conversation had stalled an earlier attempt.

After reloading at the Undercity entrance, the player used two grenades at the gate. The party defeated the rakghoul, verified `TAR_HENDAR=98`, selected Carth and Mission, and entered the sewers. At that point Carth had 1/44 HP, Mission 18/21 and the player 12 HP. The party had no medpacs. These are separate runs with the same character's saves. The longer `taris_5` test starts from a different, stronger party in slot 95.

Mission disarmed the first `G_T_TRAP004` mine and the party defeated four enemies. The next approach to the cell block ended with the party down on this first attempt.

### Health and the cell block

The party can reach the Outcast healer (`Outcastwom44`) before going underground. With no serum, choose the healing reply at `tar04_outwom044:13=1`. The shipped `k_ptar_heal` script restored the player from 12/18 to 18/18, Carth from 1/44 to 44/44 and Mission from 18/21 to 21/21 on a replay from an older engine save.

* Older engine saves lacked maximum player HP and level dice. The loader now reconstructs missing dice from class levels and the installed rules. The level-three Scoundrel received three sixes. New saves record the maximum and each die.
* Mission previously bound to the outgoing scene actor sharing her tag. Recruitment now respects the requested template, and retiring a scene body no longer counts as combat death. A repeat from the Undercity entrance recruited Mission at 21/21 before healing.
* In that run the party visited the healer, took a medpac from `LowShdLndRubble`, disarmed the mine, looted `tar05_promcorpse` and killed the Gamorrean chief and five other enemies in the cell approach. A replay from the corpse checkpoint on the updated build confirmed the chief's death. The walk then triggered `missdoor_dlg` on approach to the door.

### From the cell to the Vulkar base

The Scoundrel's own checkpoints now reach `tar_m10aa`. These runs used normal damage and no journal overrides. They are separate from the 62-step run using original save 95. The steps below describe successful segments of longer runs, including retries after wipes.

1. Load the post-chief checkpoint. Approach (241.2, 182) and use `tar05_celltalker`. The trigger starts `missdoor_dlg` before the click resolves. The walk driver now accepts that handoff when both the owner's tag and dialogue match the target. Confirm the conversation, take the first replies and select Zaalbar and Mission. Check both party slots.
2. Leave via (241.2, 181) and (241, 174), use `tar05_ffcontrol`, verify `tar05_ff_dlg` and cross into `tar_m05ab`. After the first fight, collect the Bek plan and three synthesized odors from the severed arm. Deposit a grenade and one odor in the corpse pile. Verify `TAR_RANCOREATING` changes from 0 to 1, two odors remain and `tar05_stampy` is dead.
3. The first attempt on the guards wiped the party. From the post-rancor checkpoint, switch to the player, take the earned fourth level and loot three medpacs from `ChewdHmn` at (271.31, 311.70). Use the remaining frag grenade on `tar05_vulkar` and fight with healing at 75%. Both guards died. The 19-step replay took the elevator, confirmed `tar_m10aa` and saved at the entrance. The player, Mission and Zaalbar had 1/24, 1/28 and 8/60 HP respectively.

With Mission leading from the entrance save, the approach to the supply room crossed back into the sewer. With the player leading, the route via (193, 140), (181, 135) and (177, 135) reached both metal boxes. Both contained a medpac, a spike and parts. The 16-step walk ended in the base with the player at 24/24, Mission at 1/28 and Zaalbar at 2/60. The patrol droid downed Mission during that run.

The post-rancor guard fight reported two missing scripts after the player went down. Both sewer modules name `nw_o0_dying` in `Mod_OnPlrDying` and `nw_o0_death` in `Mod_OnPlrDeath`. The two names occur together in 17 Taris module IFOs. Neither resource was in the installed 25,836-entry KEY index, Taris RIMs or Override directory. The walk recovered when the other party members won the fight. Keep these misses visible until the original game's handling is established. The separate supply-room walk reported zero script failures.

### Vulkar security controls

The installed `tar_m10aa` resources identify two paths. The elevator panel (`VulkEleve`, `tar10_vulkelev`) rejects the one-spike option unconditionally. Its card check `k_ptar_mechid` looks for the tag `tar10_mechid`. The item template is `tar10_elevcar001`, carried as droppable loot by `tar10_vulkpool` near (101.56, 103.13) and `tar10_vulkpoo005` near (111.36, 90.51). Inserting the card runs `k_ptar_turtrig2`.

The security station (`VulkSec` at 149.63, 109.07) instead uses `tar10_aacompdlg`. Select the computer override, cameras, CAM-10E and shutdown. The spike checks are `k_con_com35` and `k_con_com33`. The success path leads to entry 17, which runs `k_tar_elevunlock` and references `Tar_VulkarElevator` and `tar10_thermturret`. The party has nine spikes after the supply room. These are resource-level findings. The garage walk from original save 120 starts beyond this problem.

From a checkpoint taken outside the terminal, the Scoundrel spent two of nine spikes to log in. The shutdown option remained on the menu and the flag stayed at zero. In the shipped scripts the two base costs are 2 and 8. Switching to Mission from that checkpoint worked. One spike remained, the shutdown reply disappeared, all three turrets lost their hostile flag and `Tar_VulkarElevator` became 1.

A 22-step run continued from the terminal to the garage without a reload. The party reached (157.8, 134.8), passed the security door at (155.48, 134.93) and used `tar10_elev02`. Both Mission and Zaalbar remained in the party in `tar_m10ac`. The checkpoint showed 5/24 HP for the player, 1/28 for Mission and 0/60 for Zaalbar. The walk reported zero script failures. Reloading directly after the hack and running with the player leading had ended in a wipe.

The [security replay](../engine/tests/walk/taris_vulkar_security.walk) needs this character's engine checkpoint before accessing the terminal. It is separate from the original-save CTest routes. Use an isolated copy of the checkpoint with `--module tar_m10aa --load --save <copy> --null --headless --fixed-dt 0.05 --no-audio --no-movies` and supply the walk with `--input-script`. The saved game is local and excluded from the repository.

The 20-step security replay passed from the local checkpoint with zero script failures. It checks the starting nine spikes, the one remaining spike, the change in the elevator flag, arrival in the garage and both companions. This run depends on the checkpoint taken before the terminal, stored in the test workspace under `%TEMP%/k1stable/compat/routeK1/security5/prehack.txt`. The 22-step run saved the garage arrival under `%TEMP%/k1stable/compat/routeK1/garage4/garage.txt`. Both files are temporary.

### Garage and workshop on the same character

The garage arrival is difficult with depleted health. A direct approach to the medpacs ended in a wipe. A 10-step replay in solo mode went via (40, 94), (40, 105.8) and (44, 105.8), took `tar10_garagekey` from the desk and saved with 1 HP. The next 14 steps used two medpacs from the nearby metal box and passed through (50, 98) and (65, 83) to the workshop. The player reached (104.52, 43.35) at 8/24 HP after gunfire and two hits from a trap. Both runs reported zero script failures.

The player opened the workshop door and spoke with Kandon. Refusing his offer wiped this party in 4.7 simulated seconds. Neither an attempt to reach the accelerator directly nor an approach to the second door succeeded. This is a combat failure on this character. The prior successful workshop test started from a different save.

Accepting the offer on a separate checkpoint copy returned the party to the Lower City (`tar_m03aa`). The [alternate branch replay](../engine/tests/walk/taris_kandon_deal.walk) starts from `%TEMP%/k1stable/compat/routeK1/desk4/workshop.txt` with `--module tar_m10ac`. It checks that the party still lacks the accelerator, that `Tar_KandonMission` becomes 1, and that `tar_bastsearch` and `tar_vulkarbase` reach 45 and 99 respectively.

### Kandon and alignment

The same checkpoint exposed a sign error. The shipped dark-side script moved the Scoundrel from 52 to 55 because action 201 added the direction argument and ignored the shift. Hydralysis / IDA on the installed K1 executable confirmed the behavior of `0052dfe0` (direction 3 subtracts, 2 adds, 1 moves toward 50), `005ae610` (clamp to 0–100), `005a5110` (dark through 40, neutral 41–59, light from 60) and `00547be0` (absolute setting). The engine now resolves the subject of these actions and the corresponding queries.

The 17-step replay including the final character sheet and save moved 52 to 50. It recorded `Tar_KandonMission=1`, both expected journal values and zero script failures. The world simulation suite covers both neutral boundaries, moves toward 50 from both sides, signed shifts and the score limits. Previous saves retain their recorded scores.

### Credit pickups

In an earlier save the Scoundrel carried two credit items and had zero spendable credits. In the installed K1 executable, Hydralysis / IDA showed that `0055d330` passes the stack count of an item of type 23 to `004f3db0`, which caps the balance at 999,999,999. A placed pickup gets its stack from the item template. A script can supply its own count, and a corpse can carry a separate gold amount.

On the updated build a new Scoundrel completed 43 steps aboard the Endar Spire. The metal box contained `g_i_credits002` with a stack of 10. The checkpoint recorded `gold=10` and no credit item. The item tests also cover the zero-cost five-credit template, a scripted seven-credit stack, duplicate acquisition and the balance cap. The engine does not retroactively convert inventory rows in older saves where the pickup amount may have been lost.

### Trap persistence

The initial sewer checkpoint exposed an independent save bug. After disarming the mine, saving, reloading and crossing it at (294, 160), Mission went from 18/21 HP to 9/21. The engine now stores detection, disarm, activation and flag state for traps. The same crossing after a new disarm and save left her at 18/21. A second save still recorded the mine as disarmed and unsprung. Older saves lack this history and retain the module defaults.

The `kotor_mine_checkpoint` test uses a setup fixture to enter the sewers from original save 95, disable the mine and write a separate engine save. The second process loads the save and checks the mine before and after crossing. The pair is separate from the 55 quest routes.

## Star Forge and ending

The animation family now opens the installed conversations `m01aa_c04` and `end_55a` with the third-person avatar enabled. It verifies all five participants in the first scene and both participants in the second, checks that their normal bodies are hidden and their stunt models are visible, then checks the reverse on dialogue cleanup. The initial test without an avatar caught a missing player. The corrected suite passed. These checks cover model visibility in the scene graph. They do not compare rendered frames, camera composition or audio timing.

The two starting positions below come from separate original saves. Both runs use normal damage. The headless driver skips video and audio playback.

The 24-step `finale_duel` walk starts from slot 545 and reaches active dark-side credits in one run. The walk uses a 0.05 second step and continues fighting across neutral intervals until the module changes. It requires the destination `STUNT_54a`, the death flag, `STUNT_55a`, the credits flag and an active credits panel. The separate shorter walks isolate the initial retreat and the final conversation.

The saved GIT in slot 545 contains eight untagged trigger records with `SetByPlayerParty=1`. Their heartbeat and other event fields contain the literal name `default`. The trap script itself is `k_trp_generic`. Slot 548 has no corresponding heartbeat records. The engine reports the missing name once per run even when there are many lookup attempts. No replacement script was supplied.

* **Slot 545** starts on the bridge before the duel. Approaching Malak starts `k_sta_darthmalak`. After the first attack he retreats toward a captive. The original `sta_malak_drain` script reads the entering object with action 25, compares it with Malak and checks `STA_MALAK_DRAIN`. Without NPC crossings he stood at the drain with 268 HP and the fight stopped. With crossings enabled he starts `sta_firstjedi_co` at entry 0. The introduction still requests a missing script named `default`.
* **Slot 548** starts late in the duel with `G_FinalChoice=1`. The attack triggers `sta_firstjedi_co` at entry 8. The 13 checks require both `STA_MALAK_DEAD` and `CREDITPLAY` to change from 0 to 1, plus arrival in `STUNT_54a` and `STUNT_55a` and the ending state. The run logged no script failures. A character death alone cannot satisfy these checks.

Hydralysis and IDA on the executable identified below show that VA `0x0058f140` handles events 12 and 13 using the object carried by the event. The engine now tracks crossings by living NPCs for ordinary script volumes. Initial placement inside a volume does not fire an entry. Only the controlled character requests an area transition.

The original loader at VA `0x0058da80` reads type 2 as a trap and looks up detection and disarm difficulty by trap type. The saved mines have type 2 without a separate `TrapFlag`. The loader now recognizes them and falls back to those table values when the saved fields are absent. For ordinary mine crossings, VAs `0x0058d570` and `0x0058d4a0` check eligibility before firing. The engine uses faction hostility and trap immunity. The additional original checks for an active creator and a matching key remain unverified in gameplay.

For paused conversations, VA `0x0052d330` sets the pause field, `0x0052d520` queues the resume action and `0x0057b320` clears the pause. The installed `k_psta_endjump` schedules a resume after three seconds. The stalled run had a second default conversation start ahead of that resume on `sta_invis_conv_2`. The engine now discards the duplicate self-directed start only when that placeable already owns the same paused conversation and a resume is queued. This rule is inferred from the observed queue. The original timed resume still runs.

## Finding the next route in the original data

[The save comparison tool](../engine/scripts/audit_save_routes.py) reads one numbered series at a time. It compares signed number bytes and packed Boolean flags from `GLOBALVARS.res`. With `--install` it resolves the source module's area data and looks for door and trigger templates linked to the next saved module. The report goes to standard output. It does not write saves, inject globals or copy assets.

```powershell
python engine/scripts/audit_save_routes.py 'saves/My kotor saves 1.1' --install "$env:KOTOR_INSTALL"
python engine/scripts/audit_save_routes.py saves/K1_TarisSaves_2of2 --first 157 --last 159 --all --install "$env:KOTOR_INSTALL"
```

The first series has 547 numbered slots with 165 changes of module. The install has a matching static link for 84 pairs. The other 81 can involve scripts, skipped areas, or a different branch. Play time goes backwards from slot 81 to 82. Even a matching template is only a lead. It says nothing about whether a particular door is locked or which exit the player used.

For example, Taris slots 158 and 159 have no direct link. In the installed `ebo_bast_vision` dialogue the Dantooine path starts at E21, requires a Carth line at E22 and ends with R35 running `k_ebn12_dantrans`. That script requests `danm13`. The arrival flag alone is insufficient because E21 already sets it. The walk checks the destination as well as the seven changed globals.

Hydralysis checks used the installed Windows K1 1.0.3.0 executable, SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`, image base `0x400000`. The turret routine at VA `0x0066cb40` uses origin-relative bounds for a finite axis. The dialogue speaker lookup at VA `0x0059fc30` checks for the invalid object ID `0x7f000000`. Quest values and dialogue links above come from the save files and installed resources.

## Latest release checks

The nine checks covering the three Star Forge walks, world simulation, world state, party, items, actions and combat passed together after the mine changes. The final walk driver rebuild also passed the option checker. The route table combines results across builds.

The mine preparation and reload checks both passed. The Sith checkpoint and world simulation checks also passed. A subsequent regression check caught a stale conversation on Dantooine's `dan14ad_door02`. A failed click queues `OnFailToOpen` dialogue. That old request must not block a later click with the correct key. The transition now checks for additional dialogue queued by the current `OnOpen`. Both `kotor_family_worldstate` and the 29-step `kotor_walk_taris_start` passed on the rebuilt engine.

Two isolated `kotor_family_pathfinding` reruns failed both worst-query timing checks. In the later run, across 2,000 queries per map, the Endar Spire averaged 242.7 µs and peaked at 12,925.4 µs. The Lower City averaged 119.9 µs and peaked at 12,651.5 µs. Both peaks exceed the 1,667 µs limit. Movement checks passed. Other programs were building on this computer, so these runs cannot establish the cause of the timing spikes.

## Repeat the checks

Configure the release build with the same K1 installation and save directories. CMake registers only tests whose saves exist. Check the names and count before interpreting a pass. From the repository root in PowerShell, run the following against a rebuilt engine.

```powershell
$routes = (Import-Csv docs/K1_QUEST_WALKS.tsv -Delimiter "`t").walk
$pattern = '^kotor_walk_(' + ($routes -join '|') + ')$'
ctest --test-dir engine/build/msvc-release -N -R $pattern
ctest --test-dir engine/build/msvc-release -V -R $pattern
ctest --test-dir engine/build/msvc-release -V -R '^kotor_sith_checkpoint$'
ctest --test-dir engine/build/msvc-release -V -R '^kotor_mine_checkpoint$'
ctest --test-dir engine/build/msvc-release -V -R '^kotor_(door_transition|walk_collision|family_pathfinding)$' -j 1
```

The [walk commands](../engine/tests/walk/STEPS.md) now support `expect dialogue <resref>`. A negative test on save 145 requested Nemo when Jon's trigger intervened. The assertion correctly rejected `dan14_jon`. The hangar regression also checks the actual destination after a successful door transition, since the originating door index can disappear during the load.
