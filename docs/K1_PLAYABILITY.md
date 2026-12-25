# K1 playability and compatibility

**K1 compatibility remains in progress.** Tests cover individual systems, the opening through Gadon's exchange on Taris and selected later saves. Neither ending has been verified through continuous play from character creation.

## Verified routes

The [quest progression checks](K1_QUEST_PROGRESS.md) hold the route details and [per-route results](K1_QUEST_WALKS.tsv).

* **Opening.** `opening.walk` covers the short route on the default Soldier, and passed on a Scoundrel too. `opening_full.walk` runs from a new Scoundrel through both Endar Spire areas, the escape pod, Carth's recruitment and Gadon's exchange for the Undercity papers. It crosses the bridge through two intermediate walking points.
* **Hangar to the Enclave.** One run goes from the hangar fight through the turret battle and Jedi training to the Dantooine courtyard.
* **Taris.** The [longer Taris routes](K1_QUEST_PROGRESS.md#longer-taris-routes) cover the disguise, the Vulkar garage round trip, both races through Bastila's rescue, T3's purchase through entry to the Taris Sith base and the governor's shield codes. Other routes cover the Undercity, Zaalbar's rescue, the forcefield, the rancor puzzle and arrival in the Vulkar base.
* **Star Forge.** The [ending checks](K1_QUEST_PROGRESS.md#star-forge-and-ending) include one run from the bridge before the duel to the active dark-side credits panel. They use original saves.
* **Manaan.** The route verifies the locked entrance to the Sith base only.

These are headless gameplay checks. They do not validate rendering, audio, movies or manual input.

## Missing

* A quest-driven run from character creation to credits with cold reloads, companion changes, journal and plot checks, and checkpoints for both endings.
* Entry to the Manaan Sith base.
* A rendered comparison of the finale scenes (framing, camera, audio timing).
* Full retail `PT_MEMBER_ID` parity for companion tags and save ids. Some names use the legacy table, and it needs the save-id experiment.
* The `kotor_campaign` test is a multi-act continuity smoke test, not a proof that quests complete.
* A physical open door leaf can still stop a click: in one Endar Spire stress case the player stopped at `end_door07` with no free replacement point. A passing test does not guarantee arrival for every click.
* `kotor_family_pathfinding` has a 1.667 ms worst-query limit that it can exceed when other work loads the machine.
* `kotor_conversation_flow` over every module exceeds its 900 second timeout.
* A container format other than ERF/MOD/SAV or RIM for external `.rsv` shadow files needs a fixture.
* `videoeffects.2da` post-processing runs on GL and Vulkan. Per retail, only a static dialogue camera applies a row, -1 leaves the state unchanged, other cameras and the end of the dialogue disable it, and undefined rows are rejected and counted. The scan-noise texture is a procedural stand-in; the retail pass order and per-frame noise regeneration are unverified.
* Reverb is a parameter-faithful FDN with early reflections, not bit-exact Miles/EAX. Per-room parameters come from the ARE `EnvAudio` of the listener's room, sends are on positional voices only at 0.6, and music and movies stay dry. Not implemented: Creative DSP texture, modulation (UNDERWATER), air absorption, LF decay, room rolloff, DecayHFRatio > 1 and the AmbientScale volume ramp. Ids >= 24 map to GENERIC (inferred), and the retail level source beyond the constructor is not fully traced.

## Saves and script continuity

Engine checkpoints (`kotor.engine.player/4`) preserve queued actor orders, including `DelayCommand` timers and `ActionDoCommand` closures. Scripts are resolved against the active module on load and no bytecode is stored, so keep the same scripts and mods installed across a save and reload. A save that cannot serialize a queued command fails before it replaces an earlier checkpoint. Older checkpoints load but cannot recover orders they never stored.

The [original K1 save format](recon/47_ORIGINAL_SAVES.md) has its own reader and writer. It does not export the action queue, restore an in-progress dialogue screen or save every combat and animation detail. The writer stages the slot and reads it back before promoting it. During promotion the previous files remain in `.kotor-save-pending`, and an interrupted promotion rolls back when the engine next lists, loads or rewrites the slot. `.kotor-save-stage` is disposable staging data. Leave both directories alone during recovery. Concurrent writers, physical media failure and OS power loss are outside this guarantee.

## Item use

The original item templates for medpacs and grenades use activation property 10, cost table 3 and cost value 1. This selects `Single_Use` in `iprp_chargecost.2da` although their charge count is zero, so each activation spends one unit.

## Missing script lookups

The [49 unresolved references](K1_DIALOGUE_LOOKUPS.tsv) and their [55 call sites](K1_DIALOGUE_SITES.tsv) are covered in [dialogue script compatibility](K1_DIALOGUE_COMPATIBILITY.md). Walks also log missing audio and other resource lookups, which can include fallback attempts.

The VM functional harness over 8,666 scripts has outcomes that need checking in their live quest contexts: scripts that stop at ActionWait, that exhaust the instruction budget, and errors that include divisions by zero in the mock world and three typed argument failures ([quest trace](recon/64_QUEST_TRACE.md)).

## Cinematics during the remaster

K1 mixes real-time dialogue scenes and prerecorded movies. The shipped scripts are the source of scene order, branching, party changes, fade timing and the return of player control. Keep the movie path available for any shot without a validated replacement. A Bink file supplies finished frames and sound, so rebuilding its shot also needs a camera track, set, actors, motion, effects and a timed audio mix.

For real-time scenes, test the original module, DLG, camera and actor tracks with the installed models before substituting materials and meshes. The finale scenes are useful references. `STUNT_54a` / `m01aa_c04` stages five participants including a screen. `STUNT_55a` / `end_55a` stages Bastila and the player's current appearance. Check that normal actors disappear during staging, stand-ins appear and the scene releases them on exit. Reaching the credits does not establish that the scene rendered correctly.

On a rendered run, compare framing, animation, lip sync, lighting, fades and the first controllable frame after the scene. For seamless travel, preload destination assets while the current scene runs, keep module exit, save, party transfer and entry scripts ordered, and test that each runs once even if the player skips the transition.

## Before changing travel or rendering

Keep the current area transition as the reference. For each boundary record the outgoing module's state, queued actions and timers, party and inventory, global and local variables, arrival waypoint, entry hooks, camera and audio. Compare a cold entry, return trip and reload. A streamed transition should prepare resources separately, switch simulation ownership once and keep the previous state intact when loading fails. Require the same script order and save results before removing the loading presentation.

## Repeat the checks

Set `KOTOR_INSTALL` before configuring the test build. Run in `engine` with the release preset built, and use a separate test directory for concurrent sessions. Local archives, save fixtures and VM reference files control which tests CMake registers, so list them first.

```bat
ctest --preset msvc-release -N
ctest --preset msvc-release --output-on-failure -R "^kotor_(launcher|formats|mods|vm_conformance|profile_k1|family_combat|family_animation|family_pathfinding|walk_collision|walk_opening|walk_saber|door_transition|delayed_functors|campaign|save_matrix|original_save_.*|action_coverage|vm_corpus|dialogue_corpus|all_modules)$"
ctest --preset msvc-release -R "^kotor_(conversation_flow|plot_replay)$"
build\msvc-release\kotor_engine.exe --module end_m01aa --conversation-flow "%TEMP%\k1-opening-flow" --quest-trace-modules end_m01aa,end_m01ab,stunt_00,tar_m02af --quest-trace-baseline tests\fixtures\conversation_flow_baseline.tsv --null --headless --no-movies
```

Plot replay exceptions are compared by kind and subject with the [baseline](../engine/tests/fixtures/plot_replay_baseline.tsv). The replay supplies dialogue states itself, so verify routes through actual choices, party members, combat and item acquisition as well.

In `launcher`, run `cargo test --locked --offline` with dependencies cached. From the repository root, set `KOTOR_GAME_DIR` to the same install and run `python tools/tests/run_all.py`.
