# Walk steps (`--input-script`)

A walk script plays the engine through the player's own paths: the real pathfinder, the default action on an
object, the conversation panel's choices, the attack command. Steps never teleport and never write quest state.
Steps run in order; each holds the script until it reports done. A failed step ends the run (unless
`--walk-continue`). Timeouts are in game (simulated) seconds. `#` starts a comment. The older timed steps
(`wait`, `key`, `hold`, `shotas`, `waitfor ...`, `script`) still work in the same file.

    ctest: kotor_engine --new-game --input-script engine/tests/walk/opening.walk --null --headless --fixed-dt 0.0166667 \
                        --no-audio --no-movies --saves-dir <d> --settings-file <f>

## Steps

| step | meaning |
|---|---|
| `use <mine tag> [nth=<k>]` | Select a detected, armed mine using the same default click as the player. Wait for the approach and check that the mine was disarmed. Detection and the Demolitions check still apply. `optional`: OK when the mine is gone, because somebody has stepped on it. |
| `goto <waypoint\|tag\|x,y[,z]> [stop=<m>] [walk] [through] [timeout=<s>]` | Walk the leader there with the real pathfinder (`moveTo`). `through`: the walk goes through a linked door that stands open, and the step is OK when the module changes under it. A tag prefers a waypoint, else the nearest object of that tag. Waits for control first (no conversation, cutscene, movie, minigame, party screen). Retries up to 6 times when a scene takes the control mid-walk. FAIL reasons: `unreachable`, `blocked` (names the door, open/locked/key), `stuck` (no 0.3 m progress in 6 s), `ended-short`, `timeout`, `unknown-target`. |
| `use <tag> [nth=<k>] [timeout=<s>]` | The player's default action on a door or placeable: walk into reach, then open / use / transition (`performDefaultAction`). OK outcomes: opened, closed, transition, looted, used. `nth=<k>`: the k-th nearest of several objects sharing the tag (body bags). `use BodyBag <resref>`: the nearest bag whose loot holds that item (FAIL `no-container-holds`). FAIL: `locked` (with key name), `refused`, `walk-ended-short`, `not-usable`, `stuck`, `timeout`. |
| `talk <tag> [timeout=<s>]` | The same for a creature: walk to it and start its conversation (through its OnDialogue hook when it has one). OK once a conversation is up. FAIL: `no-conversation`, `hostile`. With the word `attack` a hostile creature is clicked (default action = attack, repeated every 3 s) until its conversation starts, for creatures that yield in their damage hook. |
| `opendoor <tag> [must\|locked <key>]` | Attempt to open a door in reach as the controlled creature. A locked door runs its OnFailToOpen hook. Use `must` to require an opening or `locked <key>` to require a refusal with the door still locked and the named key required. |
| `levelup [optional]` | The sheet's Auto Level Up: take the level the XP has earned (retail 005af480 gives the player no level from XP alone), spend the points with the recommended picks, grant the class feats. FAIL when a level was waiting and none was taken; `optional` passes with nothing waiting. |
| `leader <player\|n>`, `unlock <tag>` (Security, up to 25 tries), `loot [<resref>...]` (Take All on the open container; fails when a named item is not in it), `equip all|<resref>` | Party and inventory helpers. |
| `dialogue <policy> [timeout=<s>]` | Run the conversation that is up, or starts next, to its end with the policy; OK when it has ended. FAIL: `stalled` (30 s without progress), `timeout`. |
| `autodialogue <policy>` / `autodialogue off` | Answer every conversation that starts while any later step runs (scripted cutscenes, arrival conversations). |
| `fight [range=<m>] [kills=<n>] [heal=<pct>] [powers=<a,b,..>] [optional] [timeout=<s>]` | Combat with the real rules: while an enemy is within range (default 20 m) the controlled creature attacks the nearest (`attackEntity`, the attack command a click on it sends, so a hostile beyond the 20 m of the nearest-target key is walked to as well) and the party fights on its own AI. OK after 1.5 s with no enemy in range and at least `kills` (default 1) enemies fallen; `optional` allows none. FAIL: `no-enemy` (nothing fell), `party-wiped`, `timeout` (lists remaining enemies and distance). `heal=<pct>`: every 1.5 s a medpac goes to a party member at or below that percent (as `heal`). `powers=a,b,..`: while Force points last the controlled creature casts these known powers (id, or part of the power label such as `lightning`, `choke`, `drain_life`) in turn on the nearest hostile through `cast`'s path, a second apart, and attacks when none is castable; the line `WALK fight cast power=<id> on=<tag> fp=<n>` reports each. |
| `fights [heal=<pct>] [powers=<a,b,..>]` | Only in `ke`: how the player fights from now on, also when somebody attacks the party during a `goto`. A `fight` line can say its own `heal` and `powers`. |
| `equip <resref> left` | Only in `ke`: a weapon for the left hand. |
| `cast <power id or name> [on=<tag>]` | A known Force power as the radial menu casts it (`useForcePower`, the cast action 00514af0 and the power's impact script); the target defaults to the caster. FAIL: `unknown-power`, `unknown-target`, `refused` (not known or not enough Force points). |
| `item <resref> [on=<tag>]` | An inventory item used as the inventory screen's Use does (`useItem`, the item's own spell, 004f8c70); the target defaults to the controlled creature. FAIL: `no-item`, `unknown-target`, `refused`. In `ke` the line is done when the item is used up or changed, and the player asks up to three times. |
| `bash <tag> [timeout=<s>]` | Only in `ke`: the leader breaks the nearest door or box with this tag open, with the attack that the display offers for it. |
| `save` | Only in `ke`: saves the game, loads it, compares both worlds, and goes on with the loaded one. |
| `give <resref> [equip]` | Authoring and captures only: makes the item in the controlled character's inventory as CreateItemOnObject does (ACT_31), then wears it through the normal equip rules when `equip` is given. FAIL when the item cannot be made, or worn (`equip`: the class and feat rules refuse it). |
| `jedi [guardian\|consular\|sentinel]` | Authoring and captures only: the player becomes a Jedi of that class (default guardian) through the script action AddMultiClass (ACT_389, retail 0052ddc0), as Dantooine's `k_pdan_makejedi` does. The class's level-1 feats come with it (feat.2da `<class>_list` 3, `_granted` 1: Weapon Proficiency Lightsaber 43, Jedi Defense 55, Force Sensitive 116, ...), so a lightsaber then equips through the normal rules. Logs `WALK jedi class=<id> held=<0/1> saber_feat=<0/1>`. FAIL when the class is not held. |
| `stance draw\|sheathe` | Authoring and captures only: `draw` brings the controlled creature's weapons out with no enemy present, as entering combat does (retail SetCombatState 004f2610 reaching CSWCItem::PowerItem 00647130): the combat stance, and a held lightsaber hums, plays its power-up sound and runs its `powerup` clip into `powered`. Held until `stance sheathe` (004f2610 state 0: power-down sound, blade out). |
| `sheet` | Route authoring: prints the controlled character's class, level, Force points, known powers, feats, inventory and each party member's hit points and powers (`WALK sheet ...`); changes nothing. |
| `race [maxgear=<n>] [timeout=<s>]` | Play the swoop race that is up or starts next, as a player: the only inputs are the steering axis and the gear shift (the fire key, one gear per press, up to `maxgear`, default 6); it reads the public minigame view only (boost pads, obstacles) and the race runs through the shipped scripts and our minigame code at the walk's fixed step. OK when the minigame has ended (`ticks=`, `peak_speed=`, `gear=`); FAIL `no-race`, `timeout`. |
| `turret [timeout=<s>]` | Wait for a type 2 gunner battle and use mouse aim and fire until the minigame exits. The default timeout is 180 simulated seconds. Logs shots and hits, and requires at least one player hit. Follow with destination and quest checks to verify the scripted outcome. |
| `module <name> [timeout=<s>]` | Wait until the game is in this module. |
| `expect kind <tag> <kind>` | Requires at least one match and checks the object type of every entity with that tag, including after a module revisit. |
| `fight targets=<tag,tag,...> [kills=<n>] [heal=<pct>] [timeout=<s>]` | Limit the driver's attack choices and encounter checks to the specified creature tags, ignoring case. Other enemies and party members still run their AI. Use `expect dead` to check each target group. |
| `fight through [range=<m>] [heal=<pct>] [timeout=<s>]` | Keep fighting through scripted retreats and neutral intervals until a module change. Requires an enemy encounter. Follow it with `expect module` and plot checks. The module change replaces the usual kill count condition. |
| `expect module <name>` | The state assertions: `expect global <NAME> <op> <n>`, `expect journal <TAG> <op> <n>`, `expect alive\|dead <tag>`, `expect near <tag> <m>`, `expect party <NPC tag>`, `expect credits`, `expect item <resref> <op> <n>` (inventory stack count). Ops: `= != < > <= >=`. |
| `expect dialogue <resref>` | Check the active conversation by name. With automatic answers off, put this after `talk` or `use` and before `dialogue`. A trigger can open a different conversation on the way to an NPC. |
| `expect localbool <tag> <index> = 0` | Check a local Boolean on the first object with this tag. Use 1 for true. A missing object fails even when expecting zero. |
| `expect scriptfailures <op> <n>` | Compare the total script failures observed so far, including repeats across modules. Missing, undecodable and refused scripts count, as do script or functor statuses other than `returned` and `blocked`. Use `expect scriptfailures = 0` before `end` to fail on any such error. Without this check the driver only logs them. `ke` leaves out files that the game doesn't have, because the original goes on without them, and the one loop of the game's own scripts that never ends. |
| `expect disarmed <tag> [range=<m>]` | Require exactly one matching mine within range (default 4 m) and verify that it is disarmed and has never sprung. |
| `expect dead <tag> [range=<m>] [count=<n>]` | Require all matching creatures to be dead. The optional range is measured from the controlled character. The optional count checks how many creatures matched. The same filters work with `expect alive`, which requires at least one survivor. |
| `solo on`, `solo off` | Toggle solo mode using the HUD action. The log records the previous and current settings. |
| `deposit <resref>`, `closeloot` | Move one unit from the party inventory into an open container, or close the container without taking anything. Deposits reject equipped items and plot items. The container's inventory event runs normally. `closeloot` closes an open shop as well (Rust engine only). |
| `buy <resref> [n]`, `sell <resref> [n]` | Rust engine only. Buy or sell that many (default 1) of an item in the open shop, or in the one that opens within 30 s, so the line can follow a `talk` at once. FAIL when there are not enough of it or the credits don't suffice; the report names the total. |
| `idle <seconds>` | Let the game run (services conversations from `autodialogue`). |
| `partyselect [<NPC tag> ...]` | Wait for the party-selection screen a script opened, optionally choose the named companions (unticks the others, ticks the named, as the screen's clicks do; FAIL `unknown-companion`, `cannot-tick`), and press Accept (the exit script runs). |
| `globals [<word> ...]` | Route authoring: prints the non-zero globals whose name contains a word (`WALK globals ...`); changes nothing. |
| `heal [below=<pct>]` | The player's medpac use (default 50 percent): for each party member below 60 percent of its hit points, uses a `g_i_medeqpmnt*` item from the inventory on it through `GameSession::useItem` (the inventory screen's Use, the item's own spell and effect). It never sets hit points; with no medpacs it does nothing and is OK with `medpacs=0`. Safe in committed walks (unlike `--walk-godmode`). |
| `list [kinds=door,creature,...] [range=<m>]` | Print the objects around the leader (route authoring; changes nothing). |
| `galaxy list\|<row>` | The galaxy map screen: `list` prints the planets on offer, a planetary.2da row number picks one (the map's own script then runs). FAIL: `map-not-open`, `planet-unavailable`. |
| `note <text>` | A line in the report. |

### Lightsabers for `give`

The item's ModelVariation picks the model (`w_lghtsbr_00<n>`, `w_dblsbr_00<n>`, `w_shortsbr_00<n>`), and the model names the blade texture (`w_lsabre<colour>01`). From the shipped UTIs and models:

| resref | saber | blade |
|---|---|---|
| `g_w_lghtsbr01` .. `05` | lightsaber (baseitem 8) | blue, red, green, yellow, violet |
| `g_w_lghtsbr06` | lightsaber (variation 6) | red |
| `g_w_dblsbr001` .. `005` | double-bladed (baseitem 9) | blue, red, green, yellow, violet |
| `g_w_dblsbr006` | double-bladed (variation 4) | yellow |
| `g_w_shortsbr01` .. `05` | short lightsaber (baseitem 10) | blue, red, green, yellow, violet |
| `g_w_drkjdisbr001` / `002` | Dark Jedi lightsaber / double-bladed | red |

All three need feat 43 (Weapon Proficiency Lightsaber, baseitems `reqfeat0`): use `jedi` first. The `g_w_sbrcrstl*` items are crystals (baseitem 11), not sabers.

### Dialogue policies

| policy | meaning |
|---|---|
| `first` (default) | The first reply not yet said in this conversation, else the last one (a hub's way out is its last reply); "continue" and "end" entries take their only option. A conversation past 300 nodes is reported as `stalled`. |
| `index <i> <i> ...` | One 0-based position in the shown list per decision that has a reply to say; falls back to first when used up or out of range. |
| `hint <dlg>:<entry\|*>=<i>,...` | Position by conversation resref and entry number; `*` matches any entry; falls back to first. |
| `hint <dlg>:<entry\|*>=r<n>,...` | The reply with number `n` in the file, once and as soon as it can be said. Only the Rust player knows this one. |
| `hintfile=<path>` | Hints one per line: `<dlg> <entry\|*> <i>`. |

`dialogue ... optional` passes when no conversation starts within its timeout.

Add `noskip` to let spoken lines finish instead of clicking through them.

## Boxes and screens the walk closes

Every frame, the walk does what the player does on a box or screen that holds the world, whatever the step:

| box or screen | the walk's action |
|---|---|
| tutorial window | OK (`WALK note step=<n> tutorial <id> dismissed`) |
| status summary | OK |
| upgrade screen (ShowUpgradeScreen, e.g. Zhar's lightsaber on danm13) | Back: closes it and leaves the item as it is (`WALK note step=<n> upgrade screen closed (Back)`) |

## Output (stable, one line each)

    WALK step <n> OK   <line> | t=<s>s module=<m> pos=<x>,<y>,<z> [detail]
    WALK step <n> FAIL <line> | t=<s>s module=<m> pos=... reason=<why> ...
    WALK dlg step=<n> resref=<dlg> entry=<node> options=<k> sayable=<k> pick=<i> reply=<node|end> via=<first|index|hint|continue>
    WALK load step=<n> from=<m> module=<m> ms=<wall ms of the frame that loaded it>
    WALK script-fail step=<n> module=<m> kind=<status|missing|decode|refused> script=<s> line=<log line>
    WALK frames count=.. avg_ms=.. p50_ms=.. p99_ms=.. max_ms=.. stalls_over_250ms=.. stall_total_ms=..
    WALK resource-misses distinct=.. total=..   then   WALK miss kind=<ext|tex> resref=<r> count=<n>   (top 80)
    WALK summary steps=.. ok=.. fail=.. finished=<0|1> exit="..." sim_s=.. last_module=..
    WALK RESULT PASS | WALK RESULT FAIL first_failed="<line>"

Exit code 40 on any FAIL or when the run ended (time limit, window closed) before the script did. Dialogue lines
carry resrefs and node numbers only, never the text.

## Flags

| flag | meaning |
|---|---|
| `--new-game` | Start a new game: default quick-built character (male Soldier), `end_m01aa` through the same `startNewGame` the front end calls. The continuous run starts here. |
| `--walk-godmode` | Route discovery only: a party member at 60% of its hit points or less is healed to full (it only prevents party death; damage, kills and fights are otherwise the game's). Never use it in a test. |
| `--walk-continue` | Keep going after a failed step. |
| `--start-wp <tag>`, `--seed-file <f>` | Per-module probing only (never in the continuous run): stand the leader on a waypoint after the load; `--seed-file` lines `global NAME = N`, `journal TAG = N`, `party A,B`, `gold N`, `xp N`. |