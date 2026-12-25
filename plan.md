# Campaign compatibility plan

The release target is a playable campaign using a player's installed files. [Open work](TODO.md) tracks the next steps. [The architecture plan](docs/MASTER_PLAN.md) records the original design, and [ADR 0004](docs/adr/0004-rust-engine-direct3d12.md) the rewrite in Rust on Direct3D 12.

## What counts as playable

Start with character creation. Follow a single character through the campaign, save and resume at chapter boundaries, and verify an ending and the return to the menu. Preserve the character, party, inventory, journal, choices and module changes across those boundaries. Repeat for the other ending from a documented branch point. Use normal damage, actual travel and dialogue choices. Mark injected state, forced transitions, missing scripts and unrelated save slots separately.

Keep two forms of evidence. A scripted run checks state changes and makes failures repeatable. Require `expect scriptfailures = 0` on clean routes and record any missing resources separately. A rendered run checks controls, readable menus, camera direction, dialogue timing, audio and whether control returns after cinematics. A chapter stays open until both are verified. Keep game data and personal saves outside Git.

## Work order

1. **KOTOR I continuity.** Connect the [tested segments](docs/K1_QUEST_PROGRESS.md) through Taris and Dantooine. Continue through the Star Maps, Leviathan, Unknown World and Star Forge. Fix the earliest reproducible failure first and replay from the last good save.
2. **KOTOR II compatibility.** Independently verify the installed data and executable, loading, script dispatch, dialogue and saves before tracing progression from the prologue. Keep game-specific behavior separate and run the KOTOR I regressions after shared changes.
3. **Rendering and cinematics.** Preserve authored scene order, camera tracks, stunts and timing. Validate replacement assets and lighting in playable scenes, starting with Dantooine. Keep movie playback available until each replacement works through play, skip and resume. Preload travel destinations only where exit and entry scripts still run exactly once.
4. **Performance.** Profile reproducible playable scenes on a clean checkout after the compatibility checks. Compare frame times, memory, load times and image quality on the same hardware.

Use the installed data to resolve uncertain behavior. For executable-specific decisions, record the build, handler address, observed rule and a regression test. Keep observations and assumptions distinct.

## Installed builds and test boundaries

The [KOTOR I route log](docs/K1_QUEST_PROGRESS.md) distinguishes new characters from imported checkpoints. K1 action 768 checks movie playback. K2 action 768 reads a one-based script parameter. Keep action signatures tied to each game's profile, including when switching between games in tests.

For the English KOTOR II Steam build 817494, `kotor_world_k2` checks the executable hash, resources and geometry across three Ebon Hawk modules. `kotor_walk_k2_intro` starts directly in 001EBO and checks the opening conversation and script log. Neither test starts a new campaign. Record the first natural transition to Peragus and a successful reload there before counting that handoff as verified.
