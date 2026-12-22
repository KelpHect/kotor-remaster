# Campaign work queue

Use the [campaign plan](plan.md) for acceptance criteria. Record the starting checkpoint, inputs, outcome and unresolved failures for each route.

## KOTOR I

- [ ] Reproduce the opening through the Vulkar workshop without relying on temporary checkpoint files. Verify a fresh save and reload at each handoff.
- [ ] Resolve the low-health party's Kandon fight on the branch that keeps faith with Gadon. On the other branch, continue from the Lower City after accepting Kandon's offer. Verify access, race outcome, Bastila recruitment and party state.
- [ ] Check when the original game fires player death callbacks. The engine dispatches both on knockdown. Seventeen Taris module headers name hooks missing from the checked installation. Test recovery with one surviving companion, a full wipe, reload and a module change.
- [ ] Carry the same party through the Sith base, estate, hangar, turret battle and Jedi training. Check map access and the first departure from Dantooine.
- [ ] Complete Kashyyyk, Manaan, Tatooine and Korriban. Check Star Map counts, alternative orders and the Leviathan interruption. Verify the rescue party, inventory and travel state after escape.
- [ ] Reach the Unknown World and the Star Forge from that run. Verify both endings, credits and return to menu. Record rendered checks alongside script results.

## KOTOR II

- [x] Verify Steam build 817494 and the executable hash against the K2 profile. Load 001EBO, 002EBO and 007EBO in an isolated test.
- [ ] Check the 001EBO intro from module entry, including journal state, the two scripts on entry 3, T3 control and the sensor droid container heartbeat. Require zero script failures before advancing.
- [ ] Implement and test original K2 save loading and writing separately. The current profile supports original saves only for K1.
- [ ] Run the prologue and Peragus from a new character. Test party changes, dialogue, script actions and save round trips, then extend through Telos and the rest of the campaign.

## After gameplay verification

- [ ] Verify Dantooine time progression, moving clouds, water, grass, shadows, saber lighting and camera continuity during play.
- [ ] Verify replacement cinematics and travel transitions, including cancellation, skipping and recovery from failed loads.
- [ ] Profile the verified routes from a clean checkout before selecting optimizations.
