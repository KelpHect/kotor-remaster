# ADR 0006 — Content, tools and the remastered world

Status: accepted (2026-12-25). Builds on [ADR 0004](0004-rust-engine-direct3d12.md) (renderer, order of work) and [ADR
0005](0005-game-architecture.md) (world, threads, interface).

## Context

- The remaster will grow far beyond the original's data: new models, larger places, lighting for well over a hundred
  areas.
- Most of that work is done by AI agents, together with a person who looks and decides. An agent can't use a tool that
  needs a mouse, a window in front or a guess at what is on the screen.
- The C++ engine is steered by some 200 start-up options, so every change needs a restart. Its saves list fields by
  hand.
- The original must stay playable underneath, exactly as it was.

## Decision 1: one description of every type

`ke-reflect` gives each type of game state, content and settings one description, derived from its Rust definition:
fields, units, allowed range, default, version, and whether it is saved. Saves, replays, state comparison, the
console, the inspector, the editor and the validation of files all use it. A field added to a type appears in all of
them, or the build fails.

Every file of ours carries a version. A changed type comes with the conversion from the version before it, and a
sample of each old version stays in the tests.

## Decision 2: every tool works without a hand on the mouse

1. **Everything the engine can do is a command, and everything it knows is a query.** Both have typed arguments and
   structured answers. The console, the editor's panels, test routes, the command line and the MCP server for agents
   are five ways to reach the same list. A feature that has no command is not finished.
2. **`ke`**, a command-line program, starts the engine with or without a window or connects to a running one. JSON in,
   JSON out, meaningful exit codes. The MCP server is a thin layer over it.
3. **Discover:** `describe` lists all commands, queries and types with units and ranges, generated from `ke-reflect`,
   so it can't be out of date.
4. **See:** a picture from any camera, of the final image or any buffer of the frame, written to a file without a
   window. Asked about a pixel, the engine names the object, material, lights and the content layer behind it. Two
   pictures are compared in numbers, by region.
5. **Control time:** pause, advance by steps, run until a condition holds, go to a step of a replay.
6. **Measure:** time per pass, memory, loading, as data.
7. **Change:** an edit applies at once, can be undone, and is saved to a text file. A file edited on disk is reloaded,
   so both ways work. A refused edit names the file, line, field and allowed values.
8. **Answers stay small:** a limit and a cursor, filters, and names that stay the same between runs.
9. **Every call returns.** It has a time limit; if the engine crashes or hangs, the answer is the crash record.

Commands run one after the other between two steps. The connection is local to the Windows user and off unless the
engine was started with it.

On screen the editor shows the same things to a person: place and tune lights, fog, water, materials and effects while
the game runs. `ke-tools` owns commands, command line, MCP server and editor; `ke-ui` draws the panels.

## Decision 3: content in layers

`ke-assets` finds, converts, loads and reloads all content.

1. **Layers**, each over the one before: the player's install, mods, remaster content, the player's settings. Classic
   uses the first two. Remaster content never edits the original, it covers it, and every value can say which layer it
   is from.
2. **Names, not paths.** An asset has a lasting name and is held by a handle. The asset system knows what depends on
   what, loads in the background, frees what nobody holds, and swaps an asset in place when its source changes.
3. **What we write is text; what the engine loads fast is built from it.** Scenes, materials, graphs and settings are
   JSON with a description to validate against, in a stable order, so that differences between versions can be read.
   Unknown fields and values out of range are errors.
4. **Node graphs** use one format for materials, animation, effects, camera sequences and scene logic. The file is the
   source and the picture of the graph is a view of it: a person can draw it, an agent can write it. Material graphs
   become HLSL. Logic graphs become code for the script virtual machine, so they use the original's script actions and
   are saved and replayed like its scripts.

## Decision 4: animation

1. The game says what happens: which clip or movement, since which step, how fast. `ke-anim` builds the pose, at the
   frame rate, on workers.
2. **The game never reads a finished pose.** Times and events inside a clip, such as the moment a blow lands, come
   from the file. Where a rule needs the place of a bone, it is computed from the original clip in that step.
3. Classic plays the original's clips, transitions and layers. Remaster adds blending, additive layers, foot and hand
   placement and faces on top. Neither can change the outcome of a fight.

## Decision 5: the remastered world

These parts make room for content the original never had. Their data formats are settled early, because changing those
later means converting everything again; the parts themselves are built in stage R4.

1. **The game world stays objects by id** (ADR 0005). An entity component system is quick at going through many
   thousands of similar things. The game has a few hundred at most, of about ten kinds, and its scripts depend on
   their order.
2. **The remaster's own content is an entity component system,** `ke-scene`: plants, wildlife, crowds, loose props,
   debris, effects, lights. It reads the game's snapshots and never writes to the game. Something that must matter to
   the game becomes a game object with an id.
3. **Open-world streaming.** A place is made of cells that load and unload by distance, within the memory budget. A
   position is a cell and an offset in it, and the renderer draws relative to the camera, so precision doesn't fade
   with distance. An original area is one place with one cell. A remastered planet joins several areas in one place:
   all of them can be seen, one is active, and crossing from one to the next runs their exit and entry scripts exactly
   once.
4. **Geometry with continuous detail.** The converter builds a hierarchy of meshlets, and the
   graphics card picks the level by the error it would show on screen. Only meshes with enough triangles get one. The
   original's have a single level.
5. **Physics:** rigid bodies, ragdolls, ropes and debris live in `ke-scene` and move only what is there for the eye. A
   remastered scene may use physics for play; then it runs in the fixed steps, inside the game world, and is saved and
   replayed. The first candidate is Rapier, which is written in Rust and has a deterministic mode. It is compared with
   Jolt before the choice.

## Decision 6: failure and time

1. **A failure stays small.** A missing or broken asset is replaced by a visible stand-in and reported once. A script
   fault ends that script. A remaster layer that can't load is left out. In tests each of these is an error.
2. **Every crash can be repeated.** The engine always records inputs since the last save. The crash record holds that
   replay, the log, the settings and the graphics card's dump file. The player continues from the last save.
3. **Four clocks:** game (fixed steps; stops in pause and loading), effects (follows the game's speed, at the frame
   rate), interface (never stops), sound (the device's). Everything that moves says which one it follows.

## Stages

| Stage | From this document | Proof |
|---|---|---|
| F1 | DirectX dump files where the driver has them | a forced device removal leaves a dump that opens |
| F2 | `ke-reflect`; `ke` and the MCP server with describe, pictures, timings | an agent's loop without a window: change a value, take pictures before and after, compare, undo |
| F3 | `ke-assets` with layers, handles and reload; cells and levels of detail in the formats; `ke-anim` with the original's animation; crash record; speed tests from replays | an edited asset changes in the running game; a provoked crash repeats from its record |
| R1 | scene files and the live editor, `ke-scene` | a light placed by command, by panel and by file gives the same file and picture |
| R3 | animation graphs and blending | the same fight has the same result in both looks |
| G4 | saves, console and inspector from `ke-reflect` | a field that is not saved, and not marked so, fails the build |
| G5 | screen reader support | every control of every screen has a name and a role |
| R4 | node graphs for logic, open-world streaming, continuous detail, physics, crowds and wildlife | one remastered place that joins two original areas, played through without a loading screen, with the original's scripts passing their routes |

R4 was to start when K1 can be played from start to finish on the Rust engine. Changed on 27 December 2026: it starts now, beside
the work on the games, with Dantooine of K1 as the first place. The game's behaviour stays the same in both looks, so the two don't
wait for each other.

## Not planned now

**Multiplayer** waits until both games are playable. Nothing is built for it, but fixed steps, one world, input as
commands and exact replays are what it would need first.

## Consequences

- Five crates join: `ke-reflect`, `ke-assets`, `ke-anim`, `ke-scene`, `ke-tools`; `ke-physics` follows in R4.
- A feature costs a little more, because it needs a command and a description. Testing it costs much less.
