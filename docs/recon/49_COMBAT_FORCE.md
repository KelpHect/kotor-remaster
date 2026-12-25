# Recon 49 - Force powers, feats, and the party in a fight

Build `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

- Force powers are the `spells.2da` rows with `usertype=1` (44). `forcepoints` is the cost, `goodevil` is `G`, `E` or
  `-`, and `range` is a letter code (`W`, `T`, `M`, `S`).
- `feat.2da` has 125 rows.
- The Jedi classes are `classes.2da` rows 3 (Guardian), 4 (Consular) and 5 (Sentinel).
- `baseitems.weapontype` 4 marks a ranged weapon.
- Battle Meditation has no small-scale rule: its description says it is for large fleets and armies and "is not
  applicable to small-scale combat".

## The party in a fight

KOTOR 1. Who counts as an enemy is in `59_FACTIONS.md`.

**Difficulty.** Every loss of hit points of a member of the party (or of the player's creature) is multiplied by
`MULTIPLIER` of the row of `difficultyopt.2da` that the option `Difficulty Level` names, 0.5, 1 or 1.5, and cut to whole
points (004f3830), before temporary hit points take their share. What the party deals stays the same.
`GetDifficultyModifier` (005474f0) answers the same number. The second table, `diffsettings.2da` (00550c50: no critical
hits on the player, weighted damage rolls, one hit point kept), does nothing: its level is always 2 (004b1b00), and that
column gives 100% and empty cells to all that is read. `GetGameDifficulty` (00538ca0) answers that 2, not the option.

**Healing.** Nobody gets hit points back with time: `regeneration.2da` has 0 for health in and out of combat, and 1 for
Force points out of combat only. The rest is the AI's script `k_ai_master` (in the styles default, Jedi support and
boss, at the start of each round), and it does little for the party: a companion looks at the **leader's** health alone,
whichever member it means to check. Is that under half, it uses Heal or Cure if it has one of them. It never uses a
medpac, because the script only allows that for oneself. Others heal themselves under half, with Heal or Cure, Death
Field or Drain Life on an enemy, or the best medpac they have; droids look at the party's leader instead, enemies too,
and so repair nobody. The player has to keep the party on its feet.

**Down and up again.** A member of the party without hit points is down, not dead (004ef890). 004b6da0 looks after them,
in real time:

- All of them down: the death sequence (005f7200).
- Some down: once a second it looks for a creature outside the party, hostile to it (standing 10 or less) and aware of
  one of its members (004f7650). When it has found none for 5 seconds, each member who is down is put on a safe place
  within 5 m and gets up with **1 hit point** and an empty queue (004e13c0). A member far from the leader is taken to
  its goal on the trail (`73_PATHFINDING.md`).

**While somebody talks.** From the moment a script calls ActionStartConversation until the conversation is over the game
counts as talking (in-game GUI +0xb4, set by 0062ec60). In that time:

- the party deals no damage and its hits have no effects (005bb440); nor does anybody to a plot object;
- clicks and commands of the player do nothing (00620350, 00621210);
- another ActionStartConversation and any ActionBarkString are dropped (0052d5b0, 0052c6a0);
- `GetIsConversationActive` (0053ef70) says yes, which makes `k_ai_master` leave its orders alone.

The call empties the leader's queue at once. The state ends with the window (006332b0), a new module, or the action
being cleared or failing.

**Not settled:** the fights that the C++ engine loses with the play of its walk tests, Kandon's in `tar_m05aa` (three
characters, three medpacs) and the one in the hangar of `tar_m08aa`. There is no recording of either. That engine has
the rules for difficulty, healing and getting up again, but numbers of creatures wrong that decide such fights
(`engine/docs/BUILD.md`).
