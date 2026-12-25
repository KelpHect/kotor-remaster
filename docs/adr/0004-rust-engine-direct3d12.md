# ADR 0004 — A Rust engine on Direct3D 12

Status: accepted (2026-12-25). Supersedes the language, graphics API, shader toolchain and platform choices of
[ADR 0001](0001-runtime-and-renderer.md) (C++23, Vulkan 1.4 with an OpenGL 4.5 reference, Linux). The rest of ADR 0001
stands, above all: one simulation, two looks (Classic and Remaster), and no GPU API in gameplay code.

## Decision

1. **The engine is rewritten in Rust.** C and C++ remain only as thin interop for libraries that have no equal in Rust:
   DirectStorage and AMD's FSR SDK. Direct3D 12 itself is called from Rust through our fork of the
   `windows` crate ([ADR 0007](0007-dependencies.md)).
2. **The original is what the Rust engine is tested against:** its executables, recordings of it, and its files. The C++
   engine in `engine/` is a help for comparing, not a judge, because it is known to be wrong in many places. It takes no
   more fixes (since 25 December 2026) and is deleted when the Rust engine passes the same campaign routes and draws every
   scene at least as well.
3. **Direct3D 12 is the only graphics API**, on Windows 10 22H2 and Windows 11, written against directly with no portability
   layer.
4. **Feature level 12_2 is required** (GeForce RTX 20, Radeon RX 6000, Intel Arc and later). It guarantees mesh shaders,
   variable rate shading tier 2 and sampler feedback, and with Shader Model 6.6 direct indexing of descriptor heaps. One
   hardware tier means no second code path for any core system.
5. **No ray tracing.** Direct light uses shadow maps and contact shadows; indirect light uses image-based lighting,
   screen-space GI and ambient occlusion; reflections use screen space, prefiltered cubemaps and, for water, a planar
   view.
6. **The foundation comes before features.** Nothing is drawn outside the render graph, no pass creates its own
   descriptors, pipelines, barriers or upload buffers, and every pass can be recorded on any thread.
7. **The game runs on the graphics card only.** There is no software rendering mode: without a card that meets the
   requirements the program says so and stops. Automated tests alone use WARP, Microsoft's software adapter, because it
   supports the same feature level: every pass is tested with the debug layer and GPU-based validation on, and no
   unproven shader runs first on real hardware, where a hang can take the display down. Pictures and frame times are
   judged on the graphics card.

## Crates

One Cargo workspace at the repository root. An arrow of dependency points only downwards.

| Crate | Owns |
|---|---|
| `ke-engine` | the program: window, input, frame loop, command line, settings |
| `ke-tools` | commands and queries, the `ke` command line, the MCP server for agents, the live editor |
| `ke-ui` | the screens of both games: layout, focus, scaling; view in, commands and drawing list out |
| `ke-render` | GPU scene, streaming, culling, materials, lights, passes, Classic and Remaster frames, interface drawing |
| `ke-scene` | the remaster's own content: lights, plants, wildlife, props, effects; reads the game, never changes it |
| `ke-anim` | poses from clips: the original's animation, and the Remaster's blending on top |
| `ke-game` | the simulation: areas, objects, pathfinding, dialogue, combat, party, quests, minigames, saves |
| `ke-rules` | 2DA-driven d20 rules, separate for K1 and K2 |
| `ke-script` | NCS virtual machine and the action tables of both games |
| `ke-audio` | mixer, streaming, spatial audio |
| `ke-frame` | the plain data that threads exchange: input, commands, snapshot, interface view, sound events |
| `ke-assets` | content layers, names and handles, conversion, background loading, reload |
| `ke-formats` | the games' file formats and the resource search order; reads untrusted bytes, contains no `unsafe` |
| `ke-graph` | render graph: passes, resource lifetimes, barriers, queue scheduling, parallel recording |
| `ke-gpu` | device, queues, timelines, memory, descriptor heaps, uploads, readback, pipelines, shaders, swap chain |
| `ke-jobs` | worker threads and frame-scoped tasks |
| `ke-reflect` | one description of every type, for saves, replays, tools and file checks |

`unsafe` is confined to the crates that [ADR 0007](0007-dependencies.md) names. No outside crates are used: that ADR lists
what we write instead, and adds `ke-math`, `ke-log` and `ke-platform` at the bottom of this table. HLSL lives beside
`ke-render` and is compiled offline to signed DXIL.

The game hands the renderer an immutable **frame snapshot** (camera, instances, bone palettes, lights, emitters, area
settings). The renderer never reads or writes simulation state. K1 and K2 differ in data and in explicit profile types,
never in `if` statements spread through shared code. [ADR 0005](0005-game-architecture.md) has the world, the threads and
the interface; [ADR 0006](0006-content-tools-and-remastered-world.md) has content, tools, animation and the remastered
world, with what they add to the stages below.

The simulation advances in **fixed steps of 1/60 s**, the step the C++ engine's tests use, whatever the frame rate. The
renderer blends the last two snapshots. The result depends only on the starting state, the inputs and the random seeds,
never on thread timing or the order of a hash map, so a recorded session replays to the same state at every step.

Positions stay in the game's own space from file to shader: right-handed, Z-up, metres. Only the projection matrix knows
about Direct3D's clip space, with reversed depth.

## Core systems

- **Device:** Agility SDK beside the executable, so every player has the same runtime. Capabilities are read once into a
  plain struct. The debug layer, GPU-based validation and PIX markers are switches. When the device is lost, the player
  gets a message and the log gets the driver's reason and the DRED record.
- **Memory:** placed resources from pooled heaps. Per-frame linear upload memory, GPU upload heap when the machine has
  resizable BAR, deferred release keyed by fence value. Allocations count against the budget Windows
  grants, and streaming gives memory back before it is exceeded.
- **Bindless:** one shader-visible resource heap and one sampler heap for the whole program, one root signature, 32-bit
  handles in GPU structures. No descriptor tables.
- **Render graph:** a frame is a list of passes declaring what they read and write. The graph drops unused passes, places
  transient resources in shared memory, issues enhanced barriers, moves eligible passes to the compute queue, and
  records command lists on worker threads. Submission order does not depend on thread timing. Every pass is timed on the
  CPU and GPU, and any resource can be shown on screen. Passes take the drawing size from the graph, separate from the
  display size, so that dynamic resolution and FSR need no special cases.
- **Frame delivery:** variable refresh rate, frame cap, even pacing, and AMD Anti-Lag 2 where the driver has it.
- **Pipelines:** every pipeline the game can need is described by data, precompiled at first start on worker threads and
  stored on disk keyed by driver and shader hash. A pipeline that is missing during play is a bug that the tests catch,
  not a hitch. Development builds recompile an edited shader and swap its pipelines while the game runs.
- **Geometry:** rooms, models and creatures are cut into meshlets at load. Amplification and mesh shaders draw them;
  culling runs on the GPU in two phases against a hierarchical depth buffer, per instance and then per meshlet.
- **Animation on the GPU:** skinning, morph targets, cloth and dangly meshes run in compute and keep last frame's
  positions for motion vectors.
- **Assets:** one converted format for textures, meshes and animations, built from the player's own install and mods and
  kept outside the install and this repository. Entries are keyed by the content of their sources, so changing a mod
  converts only what it touches.
- **Streaming:** DirectStorage loads the converted assets. Textures are tiled; sampler feedback decides which tiles are
  resident. The next area is loaded ahead when the player nears its door.
- **Shading rate:** a rate image from last frame's contrast and motion, plus per-draw rates for fog and particles.

## The Remaster frame

1. Streaming updates; skinning, cloth and particle simulation (compute queue).
2. Instance and meshlet culling, G-buffer and motion vectors; depth pyramid; second culling phase; decals.
3. Shadow cascades for sun and moons, a cached atlas for point and spot lights.
4. Ambient occlusion, contact shadows, screen-space GI and reflections (compute queue where it overlaps).
5. Clustered lighting: metallic-roughness materials, image-based light, skin and cloth models, rim light.
6. Sky, clouds, froxel fog and weather.
7. Transparent surfaces, water with its planar view, particles, sabers.
8. Temporal anti-aliasing or FSR upscaling, motion blur, depth of field, bloom, exposure, tone mapping, HDR or SDR output.
9. Interface at display resolution.

## The Classic frame

Classic reproduces the original's fixed-function result: its draw order, blending, vertex light, stencil shadow volumes and
environment maps, from the same GPU scene and through the same graph. It has no Remaster pass in it and its pictures are
compared with the original's.

## Order of work

Two tracks run side by side because they meet only at the frame snapshot and the file formats: F3 needs G1. A stage is
finished when its proof passes; the next one in its track doesn't start on an unproven stage.

**Renderer**

| Stage | Contents | Proof |
|---|---|---|
| F1 | device, queues, memory, bindless heaps, uploads, shader build, pipeline cache, swap chain | WARP tests with zero validation messages; a forced device removal ends in a message and a log |
| F2 | job system, render graph, parallel recording, async compute, profiler, debug views, shader hot reload, frame delivery, memory budget | graph unit tests; identical pictures with 1 and N recording threads; use stays under a small forced budget |
| F3 | fixed simulation steps, record and replay, converted assets, GPU scene, meshlets, GPU skinning, interface drawing, Classic frame | picture comparison with the OpenGL renderer and the original in every module |
| F4 | two-phase occlusion culling, variable rate shading, DirectStorage, sampler feedback, quality presets, dynamic resolution, area preloading | same picture with culling on and off; measured frame and load times |
| R1 | materials, image-based light, shadows, GTAO, contact shadows, fog, bloom, tone mapping, TAA | never worse than the Vulkan remaster in the showcase scenes |
| R2 | SSGI, SSR, planar water, sky, clouds, weather, decals, skin, motion blur, depth of field, FSR | same, every module |
| R3 | GPU particles, sabers, cloth, blend spaces, additive layers, foot and hand IK, morph targets, visemes | animation and effects checks, both looks |
| R4 | the remastered world: open-world streaming, continuous detail, physics, node graphs, crowds | in ADR 0006 |

**Game**

| Stage | Contents | Proof against the original, with the C++ engine as a help |
|---|---|---|
| G1 | formats and resource search order, both games | every resource of both installs decodes to the same dump |
| G2 | script virtual machine and action tables | the full script corpus gives the same instruction traces |
| G3 | rules, character sheets, items | the same tables, derived values and rolls from the same seeds |
| G4 | areas, objects, pathfinding, actions, dialogue, combat, party, saves | the walk routes of `engine/tests/walk` give the same state traces, at 30, 60 and 180 frames per second; a recorded session replays to the same state |
| G5 | front end, all interface screens, heads-up display, minigames, movies, audio | the same screen and event checks; pictures of every screen |
| G6 | K1 from character creation to both endings; K2 the same | [the campaign plan](../../plan.md) |

When F3 and G5 are proven, the OpenGL renderer and the Linux builds go. When R2 and the K1 half of G6 are proven, `engine/`
goes.

## Consequences

- Players need a DirectX 12 Ultimate card. The original game remains the answer for older ones.
- Linux and Steam Deck are not targets; Proton's Direct3D 12 translation may run the engine but is not tested.
- For a while there are two engines. The port moves behaviour, not structure. The C++ tests and routes say where to look;
  the original says what is right.
- Algorithms that proved themselves in the Vulkan remaster (sky, clouds, water, grass, saber volumes, surface
  classification) are ported to HLSL; their code structure is not.
- FSR is the only upscaler: FSR 4 on Radeon cards, FSR 3.1 on the others. DLSS and XeSS wait until there is hardware to test
  them on; the renderer hands over the same inputs all three need. The FSR libraries are optional at build time and not
  committed, and their licence is checked before a build that contains them is distributed.
