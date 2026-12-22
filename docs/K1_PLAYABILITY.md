# K1 playability and compatibility

**K1 compatibility remains in progress.** The current tests cover individual systems,
the opening through Gadon's exchange on Taris and selected later saves. Neither ending has been verified through
continuous play from character creation.

## Keeping cinematics playable during the remaster

K1 mixes real-time dialogue scenes and prerecorded movies. Treat the shipped scripts as the source of scene order, branching, party changes, fade timing and the return of player control. Keep the existing movie path available for any shot without a validated replacement. A Bink file supplies finished frames and sound. Rebuilding that shot in the renderer also requires a camera track, set, actors, motion, effects and a timed audio mix.

For real-time scenes, test the original module, DLG, camera and actor tracks with the installed models before substituting remastered materials and meshes. The two finale scenes provide useful reference cases. `STUNT_54a` / `m01aa_c04` stages five participants including a screen. `STUNT_55a` / `end_55a` stages Bastila and the player's current appearance. Check that normal actors disappear during staging, stand-ins appear and the scene releases them on exit. Reaching the credits alone cannot establish that the scene rendered correctly.

On a rendered run, compare framing, animation, lip sync, lighting, fades and the first controllable frame after the scene. For future seamless travel, preload destination assets while the current scene runs. Keep module exit, save, party transfer and entry scripts ordered, and test that each runs once even if the player skips the transition. A warm cache cannot replace these gameplay checks.

## Gameplay coverage

The [22 December gameplay checks](K1_QUEST_PROGRESS.md) include
[per-route results](K1_QUEST_WALKS.tsv) from multiple builds. A combined 70-step
run passed from the hangar fight through the turret battle and Jedi training
to the Enclave courtyard. The 62-step Taris walk covers the Undercity, Zaalbar's rescue, the
forcefield, the rancor puzzle and arrival in the Vulkar base without a reload.
The ruins route uses an intermediate waypoint on the way out. The Manaan route
verifies a locked entrance. Entry to the Manaan Sith base still needs a continuous test.

The [longer Taris routes](K1_QUEST_PROGRESS.md#longer-taris-routes) cover
the disguise, the Vulkar garage round trip, both races through Bastila's rescue
and T3's purchase through entry to the Taris Sith base. Another save covers
the governor's shield codes. A 60-step run went from Javyar's cantina through
Hudrow's release and the hangar fight to boarding. A checkpoint test compares
the original module object list byte for byte after saving and reloading.

The [Star Forge checks](K1_QUEST_PROGRESS.md#star-forge-and-ending) include
one run from the bridge before the duel, through Malak's retreats, to the
active dark-side credits panel. A second run starts late in the duel. Both
use original saves.

## Combat and inventory

On the Endar Spire, party selection destroys the tutorial copy of Trask and
spawns his party avatar under the same tag. The old recovery path revived
the first copy. Entity lookup now skips destroyed objects and the recovery
scan excludes invalid avatars. On a new Scoundrel run the party member
was 2.24 m from the player after clearing the corridor before the bridge.

The original item templates for medpacs and grenades use activation property 10,
cost table 3 and cost value 1. This selects `Single_Use` in `iprp_chargecost.2da`
even though their charge count is zero. The engine now spends one unit per
activation. The item tests cover healing, a rejected power, stack consumption
and removal of the final unit. Earlier combat results may depend on repeated
use of an item that should have been consumed. Replay them on this build
before drawing conclusions about difficulty.

## Script continuity and party control

The engine's own `kotor.engine.player/4` checkpoints now preserve actor orders. Before this change, saving in the middle of `ActionWait` kept a separate `DelayCommand` timer but discarded the following `ActionDoCommand` calls for the player and an NPC. The world simulation test reproduces this with two commands per actor and a separate timer. After loading, the first pair must run after the remaining wait, then the second pair must run after another wait.

The new optional `saction` records are in queue order. `sfunctor` records hold the script name, instruction pointer, stack, base pointer and object context for queued commands and their captured closures. The engine resolves scripts against the active module on entry. Keep the same scripts and mods installed across a save and reload. The file contains no copy of their bytecode. A save that cannot serialize a queued command fails before it replaces an earlier checkpoint. The writer stages the file beside its destination and renames it after closing.

Older checkpoints remain readable. They cannot recover orders they never stored. The [original K1 save format](recon/47_ORIGINAL_SAVES.md) has its own reader and writer. This change does not add queue export to that writer, restore an in-progress dialogue screen or save every combat and animation detail.

When a follower becomes the controlled leader, an implicit `ActionFollowLeader` at the head of its queue used to wait forever for that character to follow itself. The actor now finishes that order and continues with subsequent commands. An explicit `ActionForceFollowObject` keeps its named target. The companion test switches leaders with a wait queued behind the follow order and checks that input becomes available after the wait.

### Results of the follow-up compatibility pass

The Windows release build passed 12 headless checks for campaign continuity, save loading and the save matrix, world simulation and world state, party and companion control, actions, script execution, delayed commands and collision. The world simulation test also rejected a replacement with an unbound command and reloaded the intact prior checkpoint. Two additional checks passed for the extended opening walk and dialogue files.

The short opening walk covers 18 steps on the default Soldier. An additional run on the Scoundrel passed the same route. Both used normal damage and stopped on any failed step. The previous failure was a 30-second wait for control on step 13. Both runs reached the far side of the door after handing control back to the player. The longer `opening_full.walk` passed 166 steps from a new Scoundrel through both Endar Spire areas, the escape pod, Carth's recruitment and Gadon's exchange for the Undercity papers. It uses two intermediate walking points on the bridge.

### Dialogue script lookup report

The [49 unresolved references](K1_DIALOGUE_LOOKUPS.tsv) cover 38 distinct names across 17 modules in this installation. The scan deduplicates by module, dialogue and script name. It checks mounted module dialogues, including entry and reply scripts, link conditions, starting conditions and conversation end hooks. Across 113 module groups, 10,056 of 10,105 references resolved. The 17 rows with an archive name have a candidate in another module. The other 32 rows have no matching module archive entry, including eight literal `0` references. A dash means no archive candidate was found.

The [Hydralysis comparison](K1_DIALOGUE_COMPATIBILITY.md) maps these references to [55 call sites](K1_DIALOGUE_SITES.tsv). The original executable treats a missing condition as false and continues past a missing action without its effects. The opening walk encountered the latter at `end_m01aa/end_trask01` reply 45, which requests `k_pend_carth11`. The corpus test now exercises both outcomes using the affected modules. A script from another area stays outside the active lookup. The walk also logged missing audio and other resource lookups, which can include fallback attempts.

Run `ctest --preset msvc-release -V -R "^kotor_dialogue_corpus$"` from `engine` and inspect the `dialogue lookup` lines to reproduce the report.

## K1 stabilization · 21 December 2026

The [engine audit](ENGINE_AUDIT_2026-12-21.md) describes the starting point. The changes below are in the working tree after that audit.

* **Settings.** Both launchers and the engine preserve the original text of extension keys until edited. Changing sound volume no longer writes zero over scene-light, texture or material paths. A path already lost in an older settings file must be supplied again.
* **Original slots.** A single writer stages the five files in the slot, closes them and checks module, area and gold by reading back the staged save. During promotion the previous files remain recoverable in `.kotor-save-pending`. An interrupted promotion rolls back when the engine lists, loads or rewrites that slot. After the commit rename, `.kotor-save-stage` is disposable staging data. Leave both directories alone during recovery. The tests cover all eleven boundaries around the ten file moves, validation failure and an unrelated file. Concurrent writers, physical media failure and OS power-loss durability are outside this guarantee.
* **Movement.** Force Push uses a clipped line and a bounded slide instead of an AI walk. The targeted effect can explicitly ignore the line test. NPC animation consumes a navigation speed correction once per step. The combat fixture measured a 4.52 m increase in caster distance and all 24 previously failing NPC walk checks passed.
* **Dialogue.** A non-creature conversation owner can hold a control entry when the same script has just scheduled a direct resume for that owner. The Taris fixture measured 5.2 seconds. This rule does not infer a future resume through an arbitrary chain of scripts.
* **Routes.** A waypoint path that intersects a swung door leaf now attempts a local grid detour. The Endar Spire campaign driver waits for the bridge seal's delayed script, attacks the reachable target it tracks and checks the exit using the player's door interaction. The previous transition helper could change modules even when the walker was stuck elsewhere.
* **Blocked destinations.** When a click lands outside the usable floor, the search rejects replacement points occupied by a known creature. A regression test places a creature at the first free candidate. The existing walking test accepts a stop against a physical open door leaf. In one Endar Spire stress case the player still stopped at `end_door07` after no free candidate was found. A passing test does not guarantee arrival for every click.

### Verification before the follow-up pass

Across several targeted runs, 46 of 47 distinct CTest checks passed on their latest attempt. This was a subset of the suite. On the final release build, the opening ended with the player alive after nine kills. The campaign check crossed from `end_m01aa` to `end_m01ab` by clicking the exit, saved and reloaded there, and passed the later save and planet checks. The new-game walk separately verified its route through equipping the locker contents. The combined run exceeded the existing 1.667 ms worst-query limit on both pathfinding maps. Running the same pathfinding test alone passed with maxima of 0.192 ms and 0.158 ms. The limit was unchanged.

The launcher had 31 passing Rust tests. The Python suite had 175 passes and one skip for a missing installation-local save directory. The dedicated save tests used separate fixtures.

The Windows release build used the local K1 install. All 117 module loads reported a matching area header, scene counts and zero warnings. The eight Dantooine modules were among them. This is a headless data check. The dialogue scan counted 1,043 dialogues and 67,395 links with zero invalid links. All seven original save fixtures loaded and round-tripped. The independent validators accepted the new, edited and party slots.

Both script references matched 8,666 files. The functional harness returned normally for 8,158 scripts, stopped at ActionWait for 472, exhausted the instruction budget for nine and reported 27 errors. The last group includes 24 divisions by zero in the mock world and three typed argument failures documented in [the quest trace](recon/64_QUEST_TRACE.md). These are reference outcomes. Verify them in their live quest contexts before drawing conclusions about playability. The action coverage report found 466 used actions and zero unhandled actions. Dispatch coverage alone cannot establish gameplay parity.

The full `kotor_conversation_flow` run timed out at 900 seconds. Its last completed module was `korr_m39aa` with 192 dialogues and 577 paths logged cumulatively. Its preliminary plot replay exhausted its separate time budget before either ending.

A separate conversation run for `end_m01aa,end_m01ab,stunt_00,tar_m02af` passed. It checked 117 effects across 197 paths in 13 dialogues. Of 1,276 nodes, it saw 124 on initial states, eight more with replayed plot states and another 844 with test conditions, totaling 976. One dialogue was blocked at its start and 21 paths paused out. The preliminary plot replay reached both ending modules with 18 saves and zero save mismatches. It reported 31 exceptions, all matching the existing [plot replay baseline](../engine/tests/fixtures/plot_replay_baseline.tsv) by kind and subject. This preliminary replay supplies dialogue states and runs without the standalone replay's exceptions. Verify the remaining routes through actual choices, party members, combat and item acquisition.

To repeat the core checks, set `KOTOR_INSTALL` before configuring the test build. Run the following in `engine` with the release preset built. Use a separate test directory for concurrent sessions. Inspect the registered tests first because local archives, save fixtures and VM reference files control which tests CMake registers.

```bat
ctest --preset msvc-release -N
ctest --preset msvc-release --output-on-failure -R "^kotor_(launcher|formats|mods|vm_conformance|profile_k1|family_combat|family_animation|family_pathfinding|walk_collision|walk_opening|walk_saber|door_transition|delayed_functors|campaign|save_matrix|original_save_.*|action_coverage|vm_corpus|dialogue_corpus|all_modules)$"
ctest --preset msvc-release -R "^kotor_(conversation_flow|plot_replay)$"
build\msvc-release\kotor_engine.exe --module end_m01aa --conversation-flow "%TEMP%\k1-opening-flow" --quest-trace-modules end_m01aa,end_m01ab,stunt_00,tar_m02af --quest-trace-baseline tests\fixtures\conversation_flow_baseline.tsv --null --headless --no-movies
```

In `launcher`, run `cargo test --locked --offline` with dependencies cached. From the repository root set `KOTOR_GAME_DIR` to the same install, then run `python tools/tests/run_all.py`.

### Before changing travel or rendering

Keep the current area transition as the reference. For each boundary record the outgoing module's state, queued actions and timers, party and inventory, global and local variables, arrival waypoint, entry hooks, camera and audio. Compare a cold entry, return trip and reload. A future streamed transition should prepare resources separately, switch simulation ownership once and keep the previous state intact when loading fails. Require the same script order and save results before removing the loading presentation. Frame-time optimization and graphics changes are separate work.

## What was added

### Character generation

- `engine/src/game/Chargen.*` is a deterministic state machine for the three
  base classes: 30-point attributes, class/cross-class skills, a level-1 feat,
  `portraits.2da` selection and a name.
- `--chargen` opens the interactive flow; New Game in the shipped main menu
  also starts it.
- `--chargen-test` headlessly builds a Scout, spends attributes and skill
  points, selects a feat and portrait, applies the sheet to the live session,
  saves, reloads and verifies every field.
- `GameSession::applyCharacter` and `setPlayerAppearance` feed the same sheet
  into the player avatar.

### Progression

- Level-up awards class skill points, feat points and an attribute point every
  fourth level.
- `spendSkillPoint` and `spendAttributePoint` are exposed in the character
  panel.
- Engine saves persist per-skill ranks and attribute points; original
  `SAVEGAME.sav` writes the real `SkillList` ranks instead of eight zeros.

### Player avatar and camera

- `kotor::spawnPlayerAvatar` builds the player's body from `appearance.2da`
  and attaches a `heads.2da` head.
- `--third-person` renders the avatar and uses a collision-aware orbit camera;
  tight spaces fall back to the first-person camera and hide the avatar rather
  than clipping through it.
- `--player-appearance`, `--player-name`, `--no-movies` and
  `--camera-noclip` support deterministic captures and inspection.
- MDL skinning now uses the real bone-slot map, XYZW rotation keys and the
  mesh-space bind transform, so the player and NPCs animate without the
  previous exploded vertices. The avatar plays `run`/`pause1` and follows the
  collision-validated camera.
- Party companions are spawned from their UTC templates (with separate heads
  where the body model has no `head_g`), follow the leader, play locomotion,
  and survive save/reload. `--avatar-test` asserts the player and Mission
  meshes, locomotion and companion follow.

### Dialogue faces

- The active speaker's body mesh receives the `FacialRig` viseme rotations
  through `Mdl::posedTrianglesRigged`, so jaw/mouth/brow bones animate during
  voiced dialogue.
- `kotor_media` asserts `facial_scene_dialogue` and `facial_scene_pose`.

### Playable minigames

- Pazaak, swoop and turret each have an interactive panel.
- `P`, `O` and `T` open them during play; `--start-minigame
  pazaak|swoop|turret` opens one deterministically for captures.
- Pazaak drives the existing deck/side/set rules; swoop reads W/Shift/S;
  turret fires at live approaching targets.
- The `SWMG_*` script bridge now creates a real space-minigame session:
  `SWMG_GetEnemyCount/GetEnemy` start the turret state, `SWMG_GetPlayerSpeed`
  starts the swoop state, and player/enemy/HP/event queries return live state
  instead of scalar scratch cells. The shipped minigame scripts therefore
  drive the same state the panels use.
- Story triggers still depend on the shipped scripts reaching their SWMG calls;
  the engine does not force a particular module into a minigame by name.

### Shipped character-generation screens

- `--chargen-gui` runs `classsel` -> `portcust` -> `abchrgen` -> `skchrgen` ->
  `ftchrgen` -> `name` through `GuiSystem`; `BTN_ACCEPT`, `BTN_BACK`, +/-,
  portrait arrows, `BTN_SELECT`, `END_BTN` and the name box are routed into
  `Chargen`.
- `--chargen-gui-test` exercises the same tag sequence headlessly and asserts
  class, portrait, attribute, skill, feat, name and final applied sheet.
- The class selector shows six body previews and the portrait selector shows a head preview.

### Campaign continuity gate

- `--campaign-test` runs the deterministic Endar Spire playthrough, then loads
  every retail save fixture, advances each 600 frames and asserts module
  identity, clock, player survival, entity content, scene warnings and journal
  presence. It then loads Dantooine, Kashyyyk, Manaan and Korriban anchors.

## Evidence

- `engine/tests/fixtures/retail_traces.json`
- `kotor_chargen` (CTest)
- `kotor_chargen_gui` (CTest)
- `kotor_campaign` (CTest)
- `kotor_avatar` (CTest)
- `kotor_media` facial scene assertions
- `kotor_minigame` rules gate
- `docs/evidence/s14/ctest.log`

## Historical gate (Sprint 14)

- CTest: **55/55**, 1286.79 s (120-trace differential 216.59 s).
- 117-module sweep: **117/117**, 0 failures/warnings.
- VM corpus: **8,666/8,666**, 0 mismatches, 303,616 ACTION calls.
- GL/Vulkan parity: **0.0671** mean channel diff, PASS.
- Python tools: **143 tests**, 7 skips.
- Install sentinel: **15,380 files**, 0 session changes.

## Remaining boundaries

- Companion tags/save ids still use the legacy table for some names; the visual
  party path is implemented, but full retail `PT_MEMBER_ID` parity needs the
  save-id experiment.
- The campaign gate is a multi-act continuity smoke test, not a quest-completion
  proof. A real end-to-end run still needs player input or a quest bot.
- External `.rsv` shadow files now parse ERF/MOD/SAV and RIM containers; a
  future container form still needs a fixture.
- `videoeffects.2da` post-processing (`EnableVideoEffect`/`DisableVideoEffect`,
  DLG `CamVidEffect`) runs on GL and Vulkan. Per retail, only a static dialogue
  camera applies a row, -1 leaves the state unchanged, other cameras and the end
  of the dialogue disable it, and undefined rows are rejected and counted. The
  scan-noise texture is a deterministic procedural stand-in; the retail pass
  order and per-frame noise regeneration are unverified.
- Reverb is a parameter-faithful FDN with early reflections (not bit-exact
  Miles/EAX): per-room parameters come from the ARE `EnvAudio` of the listener's
  room, sends are on positional voices only at 0.6, music and movies stay dry.
  Not implemented: Creative DSP texture, modulation (UNDERWATER), air absorption,
  LF decay, room rolloff, DecayHFRatio > 1, the AmbientScale volume ramp; ids >= 24
  map to GENERIC (inferred) and the retail level source beyond the constructor
  was not fully traced.
