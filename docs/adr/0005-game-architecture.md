# ADR 0005 — The game side of the Rust engine

Status: accepted (2026-12-25). Completes [ADR 0004](0004-rust-engine-direct3d12.md), which settles the renderer and the
order of work.

## Context

In the C++ engine one type, `GameSession`, holds the area, party, dialogue, combat, screens and camera, and most gameplay
functions take all of it. In Rust that shape doesn't compile for long: two parts of the game can't both hold it while one
of them changes it. The facts the new shape has to fit:

- Scripts name objects by number. 0 is the object that runs the script, `0x7F000000` is no object.
- An area places about 100 objects, 370 at most. Scripts ask for "the first", "the next" and "the nearest", so the order
  of objects can be observed.
- Scripts leave work behind: `DelayCommand`, `AssignCommand` and queued actions keep a piece of a script to run later,
  and it has to survive a save.
- Recording and replaying a session needs the same result at every step.

## Decision 1: one world, objects by id

1. `World` in `ke-game` owns the whole state of the game: objects, areas, party, journal, global variables, clock, random
   streams, pending script work. Nothing else keeps game state, and there are no globals.
2. Every object is found by an `ObjectId`, the number scripts use. Objects store the ids of others, never references or
   positions in a list. An id is not used twice in a campaign, so an old one finds nothing instead of the wrong object.
3. An object is a common part (tag, template, place, script hooks, local variables) and one variant per kind: creature,
   door, placeable, item, trigger, encounter, store, waypoint, sound, area of effect. This is not an entity component
   system: with a few hundred objects it would gain no speed, and it would hide the order that scripts can observe.
4. `World` is made of parts, and a function takes the parts it needs: combat doesn't receive the journal. A function that
   changes two objects reads both, decides, then writes. No type or file collects everything again.
5. `ke-script` doesn't know the world. The virtual machine calls a `Host` trait with an action number and typed arguments;
   `ke-game` implements it, one module per family of actions.
6. Script work for later is plain data: script name, position, saved stack, object, due time. It lives in `World` and is
   saved. Effects, locations, events and talents are ordinary Rust values, freed with their last holder.
7. Every field of `World` is either saved or marked as rebuilt on loading. The build fails when a field is neither
   ([ADR 0006](0006-content-tools-and-remastered-world.md), decision 1).

## Decision 2: threads

| Thread | Does | Never |
|---|---|---|
| window | window messages, input with its time | waits for another thread |
| game | the fixed steps; hands over a snapshot after each | touches the graphics card, the disk or the sound device |
| render | screens, blending of the last two snapshots, render graph, present | reads `World` |
| audio | mixing, called by the sound device | takes a lock, allocates or reads a file |
| workers | jobs of the game, the renderer and loading | decide an order: results are joined in the order they were asked for |

- Threads exchange plain data only: input and commands go to the game; snapshots, interface views and sound events come
  out. These types live in a small crate, `ke-frame`, that contains no logic, so the game, the renderer, the interface and
  the audio don't depend on each other.
- **The free camera turns at the frame rate**, on the render thread, straight from the input. The game receives its
  heading with the next step's input. Otherwise looking around would run at 60 steps a second on a 180 Hz display.
- **Loading** builds a complete area on workers, and the game takes it over between two steps. The game clock stands still
  while it waits, so the speed of a disk never changes a result.
- **The game never asks whether a sound or movie has finished.** Lengths come from the files, so that replays, tests and a
  PC without a sound device behave the same. A skipped movie or line is a command like any other.
- When a step takes too long the game catches up by a few steps at most, then runs slower instead of freezing.
- Without a window the same steps run as fast as they can, on one thread. That is how routes are tested.

## Decision 3: the interface is its own crate

1. `ke-ui` owns the screens of both games: front end, character creation, heads-up display, dialogue, inventory, map,
   journal, shops and the rest. It reads layouts and fonts through `ke-formats` and depends on neither `ke-game` nor
   `ke-render`.
2. A screen gets an **interface view**: the values it shows, copied by the game. It returns **commands**: equip this,
   choose reply 2, save here. Only the game decides whether a command is allowed, and it runs with the next step.
3. A screen's output is a list of rectangles, text and small 3D views, which `ke-render` draws at display resolution.
4. Screens run at the frame rate, also while the game is paused. Focus, controller and keyboard navigation and scaling for
   4K and ultrawide are solved once, for all screens.
5. Rules stay out of screens. Pazaak's rules are in `ke-game`, its table is in `ke-ui`.

Screens can be tested without a game or a graphics card: made-up view in, drawing list and commands out.

## Developer tools

[ADR 0006](0006-content-tools-and-remastered-world.md) makes both available to agents through the same commands.

- The **console** sends the same commands as the interface, plus its own: go to a module, set a quest state or variable,
  give an item, change the party, heal, stop time. They are recorded in replays like all others. Test routes use them too,
  and a route says which ones it used, because a quest finished with their help proves less.
- The **inspector** shows the object under the pointer: state, action queue, effects, local variables, pending script
  work, model and materials. The game copies that object into the interface view while the inspector is open.
- Both are off unless the player or developer switches them on.

## Proof

| Stage | Added to its proof in ADR 0004 |
|---|---|
| F3 | the frame rate has no effect on the recorded steps; the camera turns on every displayed frame |
| G1 | damaged and cut-off files give an error from every reader, never a crash or an endless loop |
| G2 | the virtual machine runs its tests with a made-up host, without `ke-game` |
| G4 | saving and loading in the middle of a replay reaches the same state as not doing so, with script work pending |
| G5 | every screen is tested alone with made-up views |

## Consequences

- Two crates join the list in ADR 0004: `ke-frame` and `ke-ui`.
- The game answers the interface one step later, 1/60 s at most. Button highlights and cursors don't wait for it.
- Values are copied into snapshots and views at every step. With a few hundred objects that is cheap; measure it in F3.
- Code from the C++ engine can't be carried over function by function where it takes the whole session. Its behaviour and
  its tests are what is ported.
