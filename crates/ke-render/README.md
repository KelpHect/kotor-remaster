# ke-render

Draws the world and the interface. One GPU scene (`scene`) feeds two frames: **Classic** makes the picture of the original,
the **Remaster** works with light on surfaces that are made of something. `src/lib.rs` says what each folder holds and how a
pass is made; [ADR 0004](../../docs/adr/0004-rust-engine-direct3d12.md) says why.

## The two frames

`Renderer::draw` brings the scene up to date, sends what changed, and hands it to one of the two. `Renderer::set_look` changes
between them from one picture to the next. Classic must not change by a single pixel when the Remaster does: they share the
scene, the shader that leaves out what the camera doesn't see (`classic/surface.as.hlsl`) and nothing else.

**Classic** (`classic.rs`): rooms, grass, shadow volumes, objects from far to near, effects, whoever hides, all with stored
colours in 8 bits and mixed as they are stored. Its order and its rules have the addresses of the executable beside them.

**The Remaster** (`remaster.rs`, `Remaster::add`):

| Stage | File | What it does |
|---|---|---|
| survey | `survey.rs` | on entering an area, on a thread of its own: sun and sky, the grid of light, places for probes |
| probes | `probes.rs` | one more picture of the surroundings in each frame, until every place has one |
| lamps | `lamps.rs` | which lamps and probes reach which cell of the space before the camera |
| solid | `solid.rs` | the G-buffer: what surfaces are made of, the light of their lightmaps, what they give off, their motion |
| wet ground | `water/wet.rs` | darkens and smooths the ground beside water |
| grass | `effects/grass` | blades of grass, with the light of the ground they stand on |
| shade | `shadows.rs`, `shade.rs` | the shadow volumes of Classic, counted for each pixel; the light stage darkens the lightmaps by them |
| light | `lighting.rs` | adds what the surfaces give back |
| sky | `sky`, `remaster/sky.rs` | air, suns and stars where the area has a sky of ours, else the domes and planes of the original |
| fog | `fog.rs` | the area's own fog, exactly as in Classic |
| water | `water` | surfaces, falls, mirrors; reads the picture behind it |
| see-through | `mixing.rs`, `blended.rs` | glass, veils, the edges of leaves, from far to near |
| effects | `effects/quads.rs` | the edges of grass, then particles, bolts, blades and flares, mixed as stored colours too |
| who hides | `effects/bent.rs` | bends the picture behind somebody in a stealth field |
| from below | `water/below.rs` | when the camera is under water |
| temporal or fsr | `temporal.rs`, `fsr.rs` | a smooth picture of the size of the display, from this frame and the ones before |
| glare | `sky/glare.rs` | how much of each sun can be seen, for the light that a lens spreads around it |
| bloom, tone | `bloom.rs`, `tone.rs` | light spreads from lamps; light becomes what a display shows, and its edges are sharpened |

A stage gets a `Stage`: the tables of the scene, the view, the light, and the `Targets` that all share. The same stages draw
the sides of the probes and the mirrors of water for other views, so none may assume that it draws the player's picture.

Conventions:

- Everything is linear light. **1 is what a white wall shows in Classic in full light**; lamps are brighter. Stored colours
  become light with the power 2.2 and back (`color.hlsli`), so a matte texture under its lightmap comes out as in Classic.
- Between `mixing.start` and `mixing.end` the picture holds **stored colours**. What is see-through was painted for that. Put
  everything that is mixed with the picture there, with the blend modes of Classic.
- Motion is where a pixel is now minus where it was, in shares of the picture, without the jitter. Depth is reversed; 0 is the
  sky. Whatever moves has to say so: `tests/remaster.rs` finds every pixel again in the last frame.
- What is mixed with the picture has no motion of its own. It writes to the **mask** how little the last frame says about the
  pixel: 0 is nothing special, 1 is that only this frame counts. A solid surface does so when its texture moves or changes.
- `frame.drawing()` is the size up to the place of anti-aliasing and upscaling, and `frame.display()` the one after it. The
  drawing may be smaller. Begin a frame with `Renderer::frame_size`.
- Each frame of the player's picture is moved by another part of a pixel (`FrameView::jitter`). Textures are sampled with
  `pass.view.mip_bias`, a bit sharper than one frame alone could show.

| Target | Format | Holds |
|---|---|---|
| picture | RGBA16F | the light so far; the solid stage starts it with what surfaces give off |
| albedo | RGBA8 | square root of the colour; how much of the light from all around arrives |
| normal | RGBA8 | direction as an octahedron, 12 bits each; roughness |
| matter | RG8 | reflectance or metalness; kind of surface, whether fog covers it, whether the original mirrors a picture in it (then the first is reflectance, and it is no metal) |
| baked light | RGB10A2 | square root of the lightmap's light; whether there is a lightmap |
| motion, depth | RG16F, D32F | |
| mask | R8 | how little the last frame says about the pixel |

That is 31 bytes for a pixel, 114 MB at 2560x1440, shared with other passes by the graph.

**What lives on from one frame to the next** is a `ke_graph::History`, kept by the stage that needs it: the smooth picture
(`Temporal`, 28 MB at 2560x1440) and the depth (`Targets::depth_before`, 14 MB more). Both are `None` when the last frame has
shown something else, because the camera has jumped, the area, the display or the look is another, or because nothing was drawn.
`Cameras::next` decides that and says `Past::Another`. Probes and mirrors have no past.

## Smooth edges and FSR

Each pixel of the display is looked for in the last picture, by the motion of what is nearest around it. There are two ways:

- **Temporal**, our own filter for every card. What it finds is brought back to the colours around the pixel in the new frame,
  and the two are mixed. The more samples a place has gathered, the less a new one counts. 0.33 ms at 2560x1440 on a Radeon
  RX 9070 XT.
- **FSR**, AMD's upscaler, version 4 on cards that can run it and 3.1 on others, from AMD's signed libraries. They aren't in the
  repository: `cargo xtask fsr` fetches them, and [`fsr-sys`](../fsr-sys/README.md) has their licence. Without them our own
  filter takes its place, and the log says so. 1.3 ms at the same size.

Both get the same things and give the same: light, as large as the display. At full size they look alike, so
`Antialiasing::Best` takes ours there and FSR when the drawing is smaller. Measured against pictures drawn with 16 times the
pixels, both are closer to them than Classic or no filter, also when they get only a quarter of the pixels. To measure a change,
draw the same view with `--size 5120x2880` and `--set antialiasing="Off"` and make it smaller.

**How large the world is drawn** is up to the player (`GraphicsSettings::drawing_size`, `Renderer::set_drawing_size`).
`DrawingSize::Automatic` goes by the time that the card needed for the last frames (`remaster/drawing.rs`), in steps of a tenth,
for `RemasterSettings::frame_rate` pictures a second. A target of the last frame may therefore have another size: sample it by
shares of the picture and never by pixels.

## Where light comes from

Nothing may be lit twice. `light.hlsli`, `light_surface`, is the one place where this is decided.

- **Lightmaps** have the sun, the lamps of the rooms and the bounced light, with their shadows. A surface with one gets only
  mirrored light besides.
- **The grid** (`grid.rs`) is worked out from the lightmaps: what light falls on surfaces that face six directions, in cells of
  a metre or more, and how much of the sun reaches each. It says how bright the room is around what has no lightmap, and lights
  what the game gives no light.
- **Sun and sky** of an area come from `content/light/<area>.json`, which `examples/find_light.rs` reads from the lightmaps.
- **A sky of ours** (`src/sky`) comes from two files: `content/sky/<area>.json` names the planet and says whether the original
  shows a morning, and `content/sky/planets/<planet>.json` has its suns, moons and air, with the sources of the numbers. The
  colours follow from what is in the air. The sun goes over the area so that it stands where the lightmaps say at the time that
  the original shows, and that is the time unless `hour` says another (`--set hour=18` in the picture tool). Its light on the
  ground is `SkyLight`. A sun's disc is as bright as it really is, but the picture only gets what a photograph shows of it;
  the glare is made from the true light. Moons light the air already but have no body yet, and the lightmaps still have the
  light of the original's time.
- **Things** get the light that the game gives them (`light_in_game`), up to a quarter more where the grid says that the room
  is brighter. They keep its colour. Of the rooms' lamps they only add the glint. What came later, such as the blade of a
  lightsaber, shines on everything.
- **Metal** without an environment map mirrors its surroundings, but is never darker than its texture is in Classic.
- **Probes** show what is mirrored, scaled to how much light arrives at the place. Where the original mirrors an environment
  map, that stays the least that is seen: the textures were painted for it, and the shipped maps are dark.
- **Lamps and screens glow** by their textures (`glow` in `content/surfaces/looks.json`), dimmed when their own lightmap says
  that they were off.

The tone curve leaves everything up to 0.76 as it is, so the colours of the games stay. Brighter light is pressed together and
loses its colour bit by bit. There is no automatic exposure: the lightmaps are exposed already.

## What it costs

At 2560x1440 on a Radeon RX 9070 XT the frames of 17 areas took 1.2 to 2.8 ms, measured while other programs kept the card from
its full clock: solid 0.2 to 0.75 ms, light 0.4 to 0.95, what is see-through up to 0.85, grass 0.4, water 0.2, bloom 0.12 to
0.26. Bloom does the same work in every area, so its time tells the clock. The target of the whole base frame is 2.5 ms.

## How to

**Add a pass to the Remaster.** A file `remaster/<name>.rs` with a struct that holds its pipelines, `new(device)` and
`add(&self, frame, stage)`, and its HLSL beside it. In `add`: `frame.pass("name")`, `pass.read`, `write` or `modify` for every
texture (that is the declaration; the graph makes barriers and leaves out what nobody reads), `stage.read_in(&mut pass)` when
it needs the view or the light (`pass.view`, `pass.light` in `pass.hlsli`). Then a field in `Remaster` and a call at its place
in `Remaster::add`. `fog.rs` is the shortest example. A stage that all views need belongs into `add_solid_things`.

**Say what a texture is made of.** Its line in `content/surfaces/textures/<set>.json`; `details` there overrides single values.
What a kind looks like is in `content/surfaces/looks.json`. `ke_render::surfaces` describes every field. A texture in no list
gets its kind from the rule in `surfaces/rule.rs`. `cargo run -p ke-render --example find_surfaces -- <install>` lists those;
the tests `surface_files` keep the files in their usual form. A new kind is a line in `surfaces/content.rs` and one in
`looks.json`.

**Add a setting.** A field with a range and a sentence in `RemasterSettings` (`remaster/settings.rs`), used by the stage. Tools
see it by itself. What belongs to an area goes into `AreaLight` (`remaster/area_light.rs`) and its file.

**Look at it.** `cargo run --release -p ke-render --example picture -- --module danm13 --look remaster --out a.png`, with
`--set exposure=0.5`, `--buffer albedo` for any texture of the frame, `--raw picture` for its numbers, `--times` for the time of
each pass, `--drawing performance` for a smaller drawing, `--frames 32` for smooth edges, `--validate` for every check of
Direct3D. On the graphics card (`--card`) only what ran with `--validate` before.
Then lay it beside Classic, region by region at full size, and write down first what looks worse.

**Test it.** `tests/remaster.rs` makes rooms of a few sheets in code and compares pixels, mostly with Classic: matte surfaces,
fog, see-through things and shiny floors must come out as bright as there. `Studio::buffer` returns any texture of the frame.
Colours in tests stay below 200, or the tone curve changes them. The shaders run on the software adapter with the debug layer
and the checks on the graphics processor; any message fails the test.

## Lanes for the rest of R1 and R2

Each of them fits into the frame at a place that is marked in `remaster.rs`. They touch different files and can run side by
side, but for the order given here.

1. **Shadows and occlusion.** Things throw the shadows of Classic now, from one lamp and only on lightmapped ground. The sun in cascades and the nearest lamps in an atlas, drawn from the same pieces with the same
   culling shader; people and things first, because the rooms' own shadows are in the lightmaps. Fills `sun_shadow` in
   `light.hlsli` and a factor for lamps; on lightmapped ground the shadow takes away the share of the sun that the lightmap has
   there (`Surroundings::sun`). Occlusion on the screen goes into `Surface::occlusion` (the alpha of `albedo`) between solid and
   light, at half size with the depth of the last frame.
2. **Anti-aliasing and FSR.** Done, as described above.
3. **Clouds, moons, fog and weather.** All as light, so that probes and water mirror them. Rain and snow are decided by the
   game (`AreaSettings::weather`) and need
   wetness in the G-buffer, as `water/wet.rs` does it. Air only where an area has it: no fog for atmosphere's sake.
4. **Light on the screen.** Reflections that search the depth, with the probes as what is left; bounced light of what moves.
   For a ray that ends on the screen, the light is in the last smooth picture at the place minus its motion, and
   `Targets::depth_before` says whether it was visible there. What is found with few rays can be gathered in a `History` of its
   own, or left to the filter behind it, which clips single bright pixels but keeps noise alive. Goes into `surroundings_of` as better values for `mirrored` and `even`.
5. **Skin and faces, hair, cloth.** Kinds exist (`Skin`, `Hair`, `Cloth`), and `matter` holds the kind of every pixel. Scattering
   under the skin as a pass after the light, a second glint for hair, a soft edge for cloth, eyes. Needs lane 1 for the
   shadow of the nose and lane 2 against shimmer.
6. **Detail of surfaces.** Normal, roughness and occlusion maps worked out from the textures when they are converted (a new
   kind of asset in ke-assets), light painted into textures taken out, anisotropic filters. Independent of the others.
7. **Displays.** HDR10 (the tone stage writes PQ into a 10-bit target when the swap chain asks), and the options of the
   screen for graphics.
