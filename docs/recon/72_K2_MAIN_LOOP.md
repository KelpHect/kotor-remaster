# Recon 72 - The main loops of KotOR 1 and 2

What one frame does in `swkotor.exe` (1.0.3) and `swkotor2.exe` (Steam, SHA-256 `6a522e71...ffef`), read in both. **The
order of the steps, the timers and the limits are the same**; the differences are listed under each part. Addresses are
K1, then K2. Client and server are two objects in one process and one thread.

## The frame: 0x004041f0, 0x00407920

Repeats until a quit flag is set:

1. One window message, if there is one. **A pass that handles a message draws nothing**, so a flood of input delays the
   frame.
2. Otherwise: process priority if changed, a new device if the screen mode changed, clear the picture (not while a
   movie plays).
3. The client's step (0x00602eb0, 0x00781be0).
4. The server's step (0x004babb0, 0x00533830), when a game is loaded.
5. Debug text, swap of the buffers (not while a movie plays), `Sleep` when a debug switch asks for it.
6. If a frame rate limit is set, a loop that waits until 1000 / limit ms have passed. The end of a module load takes the
   limit from a debug variable (0x004c5880, 0x0055a650); in the code I found nothing else that sets it.

There is no fixed step: each step works with the time since the last one, and no step is ever cut short or split. The
picture shows the world before this frame's server step, because the client goes first.

K2 also calls Steam's callbacks before each pass and copies its own frame buffer before the swap (0x00436b90).

## Clocks

A world timer counts microseconds from the high resolution counter, times a speed in percent, and gives everybody the
time of the last snapshot. Taking the snapshot is the first thing in each step (0x004adbd0, 0x0051a860).

| Server field | Runs | Used for |
|---|---|---|
| +0x10048 world | while nothing is paused | nearly everything |
| +0x1004c | also in a time stop (state 1), stands still in a pause (state 2) | objects that are exempt from a time stop |
| +0x10050 pause | always | the queue of the interface; exempt objects during a pause |

- The pause bits are at +0x10078: 2 is the pause by the player or by auto-pause, 1 the time stop. The client has the
  same three clocks and bits (+0x24, +0x28, +0x2c, bits +0x1cc).
- GetActiveTimer (0x004b6c40, 0x00538e00) picks the clock for one object from a list of exempt ids.
- The game's calendar starts in the year 1340, month 6, day 1, at 23:59:56, with 5 real minutes to the hour by default.
- The end of a load stops all clocks, sets them to "now" and starts them again (first row of the next table). So the
  time of a load doesn't reach the game (concluded).

## The client's step

| | Step | K1 | K2 |
|---|---|---|---|
| 1 | After a load: wait for the movie, take the load screen away, restart the clocks, fade in | 0x005f6e20 | 0x007983e0 |
| 2 | Snapshots of the clocks | | |
| 3 | While a load or save runs: messages from the server, in one state input, and out | | |
| 4 | K1 only, in the same case: draw the load screen with a step of 1/30 s | 0x00401c10 | - |
| 5 | Resource manager: finish asynchronous loads | 0x00408d40 | 0x00714300 |
| 6 | Party: follow path, scripts for distance | 0x00637050 | 0x007e6ce0 |
| 7 | Input | 0x006227e0 | 0x007ac470 |
| 8 | Death sequence, return to the main menu | 0x005f7330 | 0x0079c260 |
| 9 | Game speed: 0.25 with the slow motion switch, else 1 | 0x005f2f60 | 0x0079c3f0 |
| 10 | Messages from the server | | |
| 11 | Camera; while the tutorial box is open its turning is stopped instead | 0x005f5e10 | 0x0078c350 |
| 12 | Every client object once, in list order, then the module (scene, effects) | 0x006048c0 | 0x007a23a0 |
| 13 | Which room the leader or the dialogue camera is in | 0x005ee860 | 0x00783dc0 |
| 14 | The running dialogue: its server side here, then its panel (0x006339c0, 0x007cd0f0) | 0x004cd580 | 0x005467b0 |
| 15 | What is under the cursor, combat mode (only in the game's own input mode, not in a fade) | 0x005fa5a0 | 0x0079a4c0 |
| 16 | Status summary, 0.25 s after nothing else is in its way | 0x0062ef90 | 0x007cf270 |
| 17 | Interface: update, then draw all panels from the bottom up, then the mouse | 0x0040ce70, 0x0040cc50 | 0x00411870, 0x004113a0 |
| 18 | Rumble, sound engine, screenshot | 0x005f5370 | 0x00783ee0 |
| 19 | Delayed auto-pause, pause request, tutorial window | 0x005f3f10 | 0x0079e420 |

An auto-pause waits 1 s when it comes within 5 s of a call that puts the next one off (0x0079e9a0). A request to pause
is only sent at the end of the step; the server reads it in the same frame, after it has set its clocks, so this frame's
time still passes.

Differences in K2:

- The party's step also switches the full-screen effects of Force Fury and Force Sight on and off.
- The scripts for party members are the same: `k_hen_retreat` beyond 25 m from the leader, at most once a second (row 16
  of `ranges.2da`), `k_hen_exit5m` and `k_hen_enter5m` at 5 m. New points for following are worked out when the last
  member is 7 m or more from his place.
- After a death K2 doesn't slow the game down.
- When a delayed auto-pause comes due, K2 pauses with reason 1 and then asks again with the right one, which does
  nothing any more. So the pause always shows reason 1.
- K1 writes an error file for failed reads at the end of the step; K2 has dropped that.

## The server's step

Autosave clock first: it sets a flag after 900,000 ms (0x004b1ee0, 0x00539c20). Then one of two branches.

**While a load or save runs** (application +0x14 is not 0): take messages, then one part of the load, or the whole save,
and out. No object moves.

**Otherwise:**

1. Snapshots of the three clocks, by the pause bits.
2. Messages.
3. Fallen party members (0x004b6da0, 0x0053a0c0). When all have fallen, the death sequence starts. Else once a second it
   looks for enemies in the area that see the party; after 5,000 ms without one, everybody who lies gets up, and members
   more than 40 m from the leader are put beside him, except in solo mode.
4. The map's fog (0x004b4e80, 0x0053a8b0).
5. Objects: the AI master, below.
6. Client objects of what was made in this step (0x004b6950, 0x00537510).
7. A module change that was asked for, unless the pause for a lost controller is on. K2 first sets the global numbers
   `000_Human_Conf_Active`, `000_Beast_Conf_Active` and `000_Droid_Conf_Active` to 0.
8. A pending autosave, when the leader is in an area that is on the screen. K2 drops it when no party member has more
   than 1 vitality point.
9. Shutdown timer.

So a script that starts a new module sees its own step finish first, and an autosave holds the state after the objects'
step.

## The AI master: 0x004b0b70, 0x0051d790

Five lists of objects, by AI level 4 to 0. The whole step has 10,000 microseconds; each level from 4 down may use 60 %
of what is left, level 0 all of it. For each level, until its time is over or each object had its turn:

1. Every object of the level that is walking (current action 1 or 61; K2 also 70, the walk of a puppet), or whose state
   of movement (K2 +0x11b0) is 4 to 6, is moved on. This has no budget check, and is done again before each single
   object.
2. All events that are due, for any object: the queue is sorted by time.
3. One object's own step. The index stays for the next frame, so with too little time the objects take turns.

The turn of a level also ends when a step queues an event that is due at once; the next level then handles it first.

A step of more than 75,000 microseconds is only reported. Afterwards the changed positions and animations go to the
client objects, and then either the module or its area has its step, **one frame the module, the next the area**
(0x004c6dc0, 0x005573e0).

AI levels: party members and player characters 4, in a fight at least 2, others 1 when a player is in the area, else 0
(set by the creature itself).

## Timers of the objects

| Object | What | K1 | K2 |
|---|---|---|---|
| Module | heartbeat script | 6,000 ms | the same |
| Area | heartbeat script; weather drawn anew | 6,000 ms; 300,000 ms | the same |
| Creature | heartbeat script | 3,000 to 4,199 ms at random | the same |
| | perception, list 1 | 300 to 699 ms in a fight, else 4,000 | the same |
| | perception, list 2 | 200 ms in a fight, else 4,000 | the same |
| | end of round script while in a fight | 3,000 ms | the same |
| | queue of the interface filled again | 300 ms, on the pause clock | the same |
| | combat round | 3,000 ms | the same |
| | numbers for stealth | 20,000 ms | the same |
| Door, placeable, trigger, encounter | heartbeat script | 6,000 ms | the same |

- Door, placeable and trigger run the script for the first time 6 s after their first step. In K2 a placeable whose
  first step falls into the first 6 s of a day in the calendar runs it at once (0x005f4c00).
- A new creature: both run the spawn script in its first step. K2 always runs the first heartbeat and both perceptions
  in the same step (0x0056b8a0); K1 (0x004eb6e0) leaves that out for creatures that aren't in the party and have no id
  in +0xa24, and they come later by their timers. K2 also scales the vitality before the spawn script.
- Heartbeats count on the world clock, so they stand still in a pause.
- A creature of AI level 0 only looks round after 150 of its steps.

Order in a creature's step (0x004fe210, 0x00569320): AI level, spawn and heartbeat and perception, combat round,
effects, actions, height of the ground, AI state, mines, state of the fight, end of round script, regeneration, look at
target, queue of the interface, eight countdowns, combat numbers if something changed, AI level again, stealth
experience. New in K2 are only the rules of regeneration (see [71](71_K2_SYSTEMS.md)).

## Actions: 0x0057f4a0, 0x005d56b0

An object works through its queue until an action isn't finished, or 1,000 microseconds are over, or the action was a
walk, a jump or a drive (1, 5, 48, 51). A result of 1 puts the action back at the front, 4 at the end, anything
else takes it away. Limits, both games: over 75 actions a report, over 500 clearing begins from the front, over 1,000
all go; over 500 effects a report, over 1,000 all temporary and permanent ones go.

K2 has five more kinds of action:

| Id | Action | Code |
|---|---|---|
| 67 | force a locked door: walks there, 2 s of animation 10429, then it opens without a roll; ordered by the player | 0x005dec20 |
| 68 | total defense | 0x005d29f0 |
| 69 | meditate | 0x005d2ea0 |
| 70 | a puppet follows its owner | 0x005bf940 |
| 71 | switch weapons | 0x005df920 |

Ordering an attack sends event 34 to a door in both games; K2 sends it to a placeable too (0x00568540).

## What wasn't compared

The inside of the input step (0x007ac470 is twice as long as K1's), of the camera and of the client's creature step
(0x007664b0). The steps of area effects, projectiles and sounds have the same calls and the same constants, but were not
read line by line.
