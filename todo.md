# Work queue

Use the [campaign plan](plan.md) for acceptance criteria. Record the starting checkpoint, inputs, outcome and unresolved failures for each route.

## Rust engine

The stages and their proofs are in [ADR 0004](docs/adr/0004-rust-engine-direct3d12.md). In each track a stage starts when the one before it is proven.

- [ ] F1: device, queues, memory, bindless heaps, uploads, HLSL build, pipeline cache, swap chain.
- [ ] F2: job system, render graph, parallel recording, async compute, GPU timings.
- [ ] F3: GPU scene, meshlets, GPU skinning, interface drawing, Classic frame.
- [ ] F4: two-phase occlusion culling, variable rate shading, DirectStorage cache, sampler feedback.
- [ ] R1: materials, image-based light, shadows, GTAO, contact shadows, fog, bloom, ACES, TAA.
- [ ] R2: SSGI, SSR, planar water, sky, clouds, weather, decals, skin, motion blur, depth of field, upscalers.
- [ ] R3: GPU particles, sabers, cloth, blend spaces, additive layers, foot and hand IK, morph targets, visemes.
- [ ] G1: file formats and resource search order of both games.
- [ ] G2: script virtual machine and action tables.
- [ ] G3: rules, character sheets, items.
- [ ] G4: areas, objects, pathfinding, actions, dialogue, combat, party, saves.
- [ ] G5: front end, interface screens, heads-up display, minigames, movies, audio.
- [ ] G6: both campaigns from start to finish.

The gameplay items below are fixed in the C++ engine as they are found, because it is what the port is tested against.

## KOTOR I

- [ ] Reproduce the opening through the Vulkar workshop without relying on temporary checkpoint files. Verify a fresh save and reload at each handoff.
- [ ] Resolve the low-health party's Kandon fight on the branch that keeps faith with Gadon. On the other branch, continue from the Lower City after accepting Kandon's offer. Verify access, race outcome, Bastila recruitment and party state.
- [ ] Check when the original game fires player death callbacks. The engine dispatches both on knockdown. Seventeen Taris module headers name hooks missing from the checked installation. Test recovery with one surviving companion, a full wipe, reload and a module change.
- [ ] Carry the same party through the Sith base, estate, hangar, turret battle and Jedi training. Check map access and the first departure from Dantooine.
- [ ] Complete Kashyyyk, Manaan, Tatooine and Korriban. Check Star Map counts, alternative orders and the Leviathan interruption. Verify the rescue party, inventory and travel state after escape.
- [ ] Reach the Unknown World and the Star Forge from that run. Verify both endings, credits and return to menu. Record rendered checks alongside script results.
- [ ] Check `actionBarkString` (`engine/src/game/ScriptActions.cpp`): it reads argument 0 as the string reference, but `k_plev_corpse1` passes an object there and the reference second.
- [ ] Compare Force powers with the original by eye and ear. Only the rules have been checked.

## KOTOR II

- [x] Verify Steam build 817494 and the executable hash against the K2 profile. Load 001EBO, 002EBO and 007EBO in an isolated test.
- [ ] Check the 001EBO intro from module entry, including journal state, the two scripts on entry 3, T3 control and the sensor droid container heartbeat. Require zero script failures before advancing.
- [ ] Load every K2 module without a script failure, and list the script actions only K2 has.
- [ ] Give K2 its own save root and refuse a K2 campaign start until its rules are in.
- [ ] Implement and test original K2 save loading and writing separately. The current profile supports original saves only for K1.
- [ ] Rules: classes and prestige classes, feats, powers, skills, character creation and level-up.
- [ ] Companion influence, crafting and the upgrade workbench.
- [ ] Run the prologue and Peragus from a new character. Test party changes, dialogue, script actions and save round trips, then extend through Telos and the rest of the campaign.

## Interface and audio

- [ ] Controller support, key rebinding and keyboard-only navigation.
- [ ] Interface scaling for 4K and ultrawide.
- [ ] HRTF and environment reverb.

## After gameplay verification

- [ ] Drive the remaster's time of day from the game clock. Only input scripts move it, so Dantooine's two exteriors disagree by 66 minutes.
- [ ] Ship the scene settings with the engine and offer Classic or Remaster in the launcher.
- [ ] Verify Dantooine time progression, moving clouds, water, grass, shadows, saber lighting and camera continuity during play.
- [ ] Verify replacement cinematics and travel transitions, including cancellation, skipping and recovery from failed loads.
- [ ] Profile the verified routes from a clean checkout before selecting optimizations. Set frame time, memory and load time targets for a reference and a minimum PC.
- [ ] Release packaging: reproducible build, runtime libraries, shaders, notices and installer. The licence and release blockers are in [the legal review](docs/LEGAL_REVIEW.md).
