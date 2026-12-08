# Remaster: ray tracing on Vulkan

Lane rm-rt. Code: `engine/src/render/VulkanRemaster.{h,cpp}`, glue in `VulkanScene.cpp` and
`VulkanBackend.cpp`, shaders in `engine/shaders/rt/`. Settings: `RayTracingSettings` in
`engine/src/render/RemasterSettings.h` (`RemasterSettings::rayTracing`).

Ray tracing runs inside rm-frame's remaster frame (`docs/remaster/frame.md`): it needs `--remaster`
(or `remaster.enabled = 1`). The rays shade into the remaster frame's HDR target at render resolution,
with its jittered view-projection, before the frame's upscaler and resolve. Asked without the remaster
frame, the options are ignored with a log line and Classic runs unchanged (gate `classic` row).

## Rules this follows

- **Classic stays the oracle.** With every option off (the default), the backend creates the device
  exactly as before, with no new extensions, features or buffer usage flags. `VulkanRemaster` is never
  initialised and no draw changes. Even with `--remaster`, the ray query extensions are added only when
  an `rt_*` option asks. `--remaster --rt-stats` alone creates the object but runs nothing, and its
  frame equals `--remaster` alone byte for byte (gate `stats` row).
- **Opt-in per feature, each with a fallback.** Remaster is Vulkan only; GL keeps Classic.
- **No change to game state, timing or simulation.** Everything here runs in the renderer, after the
  frame's game update.

## Options

All of them need `--remaster`. The settings.ini keys sit beside rm-frame's under `[remaster]`.

| Flag | settings.ini | What it does | Fallback without ray queries |
|---|---|---|---|
| `--rt-shadows` | `remaster.rt_shadows=1` | Ray-traced shadows from the area's lights and the object lights | Shadow maps (`--shadow-maps`) |
| `--rt-ao` | `remaster.rt_ao=1` | Ray-traced ambient occlusion | remaster frame without it |
| `--rt-reflections` | `remaster.rt_reflections=1` | Ray-traced reflections by surface material (Fresnel, GGX for rough surfaces, denoised) | Classic environment map |
| `--rt-gi` | `remaster.rt_gi=1` | One-bounce diffuse GI with a world-space radiance cache | remaster frame without it |
| `--shadow-maps` | `remaster.shadow_maps=1` | Raster dynamic shadows (S17-01): a distance cube for the shadow light | (raster) |
| `--rt-denoiser auto\|svgf\|none\|amd` | `remaster.rt_denoiser=0..3` | Denoiser for AO and GI | `amd` logs that it is DX12-only and uses `svgf` |
| `--rt-ao-rays n` | `remaster.rt_ao_rays=n` | AO rays per pixel (default 2) | |
| | `remaster.rt_gi_strength`, `remaster.rt_shadow_strength` | GI and shadow strength, percent (60, 85) | |
| `--rt-soft-shadows` | `remaster.rt_soft_shadows=1` | Soft ray-traced shadows from each light's real source: its fixture's glowing triangles, or a sphere | hard ray-traced shadows (needs `--rt-shadows`) |
| `--rt-shadow-rays n` | `remaster.rt_shadow_rays=n` | Shadow rays per light per pixel for soft shadows (default 2) | |
| | `remaster.rt_light_radius` | Sphere radius of a light without fixture triangles, cm (default 10) | |
| `--rt-emissive` | `remaster.rt_emissive=1` | Glowing surfaces light the scene: screens, lamps, lightsaber blades, force powers (ReSTIR DI) | remaster frame without it |
| | `remaster.rt_emissive_strength` | Emissive light strength, percent (default 100) | |
| `--rt-unsupported` | | Acts as if the device had no ray queries (tests the fallbacks) | |
| `--rt-stats` | | GPU timestamps per remaster pass, logged every 60 frames | |

The settings are read once, at start, like rm-frame's device features: toggling them needs a restart.

The log always gets one line that names what runs, for example
`remaster: shadows=rt ao=rt reflections=off gi=off denoiser=svgf textures<=4096`.
Each fallback adds its own line saying what was asked, why it cannot run and what runs instead.

## Ray query, not an RT pipeline

KotOR's ray work is short and coherent: one visibility ray per light per pixel, a mirror ray, and
a couple of AO and GI rays. Hit shading is simple: texture × lightmap, or ambient plus point lights.
There is no material graph that would need hit-group shaders. So we chose
**`VK_KHR_ray_query`**, used inline:

- in compute only: `rt_shadows.comp` and `rt_reflections.comp` for shadows and reflections,
  `rt_ao.comp`, `rt_gi.comp` and `rt_emissive.comp` for AO, GI and emissive light. The scene fragment
  shader (`scene_rt.frag`: rm-frame's `scene.frag` built with `REMASTER`) reads what the shadow and
  reflection passes wrote. That keeps Classic's forward shading as it is and changes only the terms
  that rays replace (see "Rays from compute").

An RT pipeline would add a shader binding table, a second shading path for every material, and a
full-screen dispatch for each effect, for no gain at these ray counts. It is the better fit for
path tracing, which is out of scope. Ray queries also run on every RDNA2+ / Turing+ device,
the same as pipelines.

Device requirements, checked by `queryRemasterCaps`:

- extensions: `VK_KHR_acceleration_structure`, `VK_KHR_ray_query`, `VK_KHR_deferred_host_operations`;
- Vulkan 1.2 features: `bufferDeviceAddress` and descriptor indexing (runtime arrays, partially
  bound, variable count, non-uniform sampled image indexing). rm-frame's remaster device already
  enables every supported 1.2 feature; the backend chains the acceleration structure and ray query
  feature structs onto it (`RayTracingDeviceFeatures`).

If any of these is missing, the fallbacks apply.

## Rays from compute

No fragment or vertex shader runs a ray query: `scripts/shaders.py reflect` fails on any graphics module
that declares `RayQueryKHR`. On the RX 9070 XT (driver 26.11.2, `unk_m41aa`, lane rm-audit, 4 Dec) any
frame drawn with the old ray query build of `scene_rt.frag` reset the GPU (TDR, `VK_ERROR_DEVICE_LOST`
on frame 2-3), even with `KOTOR_RT_PHASE=norays`, where no query and no counter atomic ran, while
every compute pass with ray queries ran on the same scene, TLAS and set. So shadows and reflections
moved to compute:

1. **G-buffer** (`gbuffer.frag`, `RM_TRACED` build while `--rt-shadows` or `--rt-reflections` runs):
   besides the normal and albedo, two RGBA16F targets: `gShade` (xyz the scene shader's own shading
   normal, front-facing and bump-mapped; w = 8 + flags: 1 a shadow receiver (shade mode 0), 2 lightmapped,
   4 environment mapped) and `gGeometry` (the triangle's geometric normal facing the eye). It records
   every batch that writes depth and is not additive, as below.
   With `--rt-reflections`, a **mirror layer** follows: the same shader built `RM_MIRROR` (only the shade
   and geometry outputs) on its own depth (D32), shade and geometry targets, recording only the
   environment-mapped batches, so it holds the nearest mirror surface at every pixel. The G-buffer
   keeps one surface per pixel: on `lev_m40aa` the mirror floor under the bunks is seen through a nearer
   blended floor, which holds the G-buffer pixel, and without the layer those pixels lost their reflection.
2. **`rt_shadows.comp`**, one invocation per pixel: for each frame light with the shadow flag (the only
   lights the scene shader ever traced: an object light casts only when it is one of them), the
   first 16 in frame order (nearest the eye first), the visibility from the G-buffer surface, against
   dynamic casters only on a lightmapped pixel and everything otherwise, hard or soft
   (`--rt-soft-shadows`, the light's source) exactly as the fragment shader traced it. A light behind
   the shading normal or too faint to count gets no ray. Output: **RGBA16UI, 4 bits per light slot**
   (15 = lit, 16 slots, four per channel; a base storage format, unlike RG32UI); a caster past the 16th counts as lit.
3. **`rt_reflections.comp`**, per mirror-layer pixel: the mirror ray (`reflect(view, normal)` with
   the bump-mapped normal), its closest hit shaded with fog. Output: **RGBA16F**, rgb the hit, a = 1
   where the ray hit.
4. **Scene pass** (`scene_rt.frag`, `RM_TRACED`): set 5 holds the frame block (binding 1), the shadow
   target (6), the reflection target (7), the G-buffer depth (8) and the mirror layer's depth (9). A
   fragment uses the shadow target only where the G-buffer's surface at its pixel lies at its own
   position (within twice the ray offset): the same surface; and the reflection target only where the
   mirror layer's surface does. A light's visibility comes from its slot, and the blocked share comes off
   the Classic light as before; a hit replaces the environment map's sample. A fragment the G-buffer does
   not hold (an additive surface, or one behind a blended surface that holds the pixel) gets no traced
   shadow, where the fragment shader traced one: the one known difference from the per-fragment rays.

Budgets and diagnostics stay: each pixel traces at most 64 shadow rays, and both passes together
reserve their rays from the frame's ray counter (`rtFrame.budget`, 2^26 rays, scaled down by the
canary) in chunks of 8. `KOTOR_RT_PHASE=norays` runs the passes without reserving a ray (every light
lit, every mirror ray a miss), `counter` reserves and starts no query, `trivial` and `noquery` work as
in the other passes. The passes record in the `scene` watchdog segment, just before the scene pass
(outside rendering), as the fragment rays counted there before: a slow traced pass turns off only
`rt_shadows` and `rt_reflections`. The G-buffer and the mirror layer stay in `prepare`.

Below the full workload (the canary's 1/4 and 1/16) the two passes trace at a lower resolution instead of
until the budget runs out (`rt_traced.glsl` tracedStride, `rtFrame.shadowParams.y`): one pixel of each 2x2
(1/4) or 4x4 (1/16) block traces, a different one each frame, and the others blend the nearby traced pixels
on their own plane (tent weights), or trace themselves at an edge. Before, a 1/16 budget ran dry a quarter
down the screen (every invocation reserves 8 rays) and the shadows and reflections below it vanished: the
player's shadow on Tatooine came and went with the shared GPU's load. AO keeps at least one ray per pixel;
GI and emissive have no budget. `--rt-full-workload` (or `KOTOR_RT_FULL_WORKLOAD=1`) skips the canary ramp for
captures on a shared GPU, logged as FORCED FULL WORKLOAD; the watchdog's limits still hold.

Barriers: the G-buffer's and the mirror layer's attachment writes before the compute reads (`COLOR_ATTACHMENT_OUTPUT` and
`LATE_FRAGMENT_TESTS` to `COMPUTE_SHADER` and `FRAGMENT_SHADER`), and the passes' storage writes before
the scene pass reads them (`COMPUTE_SHADER` to `FRAGMENT_SHADER`). The shadow and reflection targets are
one per frame in flight; the G-buffer and mirror images are shared, ordered by `beginFrame`'s full barrier after
the last frame's remaster work. All of them stay in `GENERAL`.

## Acceleration structures

KotOR content falls into three kinds:

| Content | BLAS | Updates |
|---|---|---|
| Area rooms (one static mesh per area, `meshes_[0]`) | One BLAS for the whole area, key `kStaticKey`, `PREFER_FAST_TRACE` | Built once per area; rebuilt only if its batches change |
| Other meshes without an entity (rooms moved by scriptloop clips, animated room parts) | One BLAS per mesh, key = its uid | Refit like creatures when they animate |
| Creatures (CPU-skinned every frame by `refreshEntityMeshes`) | One BLAS per mesh and per frame in flight, `ALLOW_UPDATE \| PREFER_FAST_BUILD` | Refit (`MODE_UPDATE`) when the mesh's vertex revision changes. Full rebuild after 64 refits, so quality does not drift |
| Doors and placeables (entity meshes; animated ones are rewritten like creatures) | Same as creatures | Same: a mesh whose vertices never change is never refit |

Not in any BLAS: the retail water and surf a scene file's `water` block hides (lane water draws its own surface);
they are not drawn, so rays do not see them either.

Details:

- Each included `TextureBatch` is one BLAS geometry, so the hit's geometry index selects its record.
- Each entity mesh keeps one BLAS copy per frame in flight. Frame N+1 then never refits a BLAS
  that frame N's rays may still read.
- **The TLAS is rebuilt every frame**, one per frame in flight. Each instance holds:
  - the entity transform (bearing and position, the same model matrix the raster pass uses);
  - a mask: 1 for static, 2 for dynamic. Lightmapped surfaces trace their area-light shadows
    against dynamic objects only, because the lightmap already holds the static shadows;
  - a custom index: the instance's first geometry record. The record index is the custom index
    plus the geometry index.
- Meshes that leave (despawned creatures, unequipped items) free their BLAS after 120 unused frames.
  Freed structures wait in a graveyard until no frame in flight can still use them.
- Rays ignore VIS: a room the camera cannot see can still cast a shadow or show up in a reflection.

### What goes into a BLAS

| Batch | In the BLAS | Why |
|---|---|---|
| Opaque | Yes, as `OPAQUE` geometry | |
| Alpha-tested (`alphaRef >= 0`, e.g. grates, foliage cards) | Yes, as non-opaque geometry with an alpha test | Alpha-cutout textures |
| Alpha-blended (`blend == Alpha`) | Yes, tested at alpha 0.5 (or its alpha reference, if higher); environment-masked ones keep their reference | A pane at 30 % alpha still blocks rays |
| Additive (glows, beams) | No | Light, not matter |
| Water (`envOnlyAlpha >= 0`) | No | Its look is the reflection itself |
| Grass (`maxDistance > 0`) | No | Thousands of cards; the cost does not pay |
| Force shells, unlit particles, depth-test-off (lens flares) | No | Effects |
| Effect models, distortion passes | No | Not world geometry |

### Alpha cutouts in rays

Each geometry record (`GeomRecord`, 48 bytes, in an SSBO) holds:

- the buffer device addresses of its vertex and index buffers;
- its first index;
- its texture and lightmap indices into a bindless `sampler2D textures[]` array;
- flags: alpha-test, lightmap, dynamic, unlit;
- alphaRef.

In `rayQueryProceedEXT` loops, a non-opaque candidate fetches its triangle's UVs through those
addresses and reads the texture alpha at a LOD picked from the ray's footprint. It commits the hit
only if the alpha passes `alphaRef`. The bindless array is the scene's own texture list (the
`VkImageView` and sampler of each `GpuTexture`), so indices match `TextureBatch::texture`. If an
area has more textures than the device can bind (4096 at most here), the log says so, and textures
past the limit cannot alpha-test.

## Interfaces shared with the path tracer (lane rm-pt)

Lane rm-pt (full path tracing, caustics) reuses these. They are general on purpose; they hold
KotOR's own data and nothing invented.

- **Acceleration structures**: `VulkanRemaster::buildAccelerationStructures`. One TLAS per frame in
  flight; instance custom index + geometry index = the geometry record.
- **Geometry records** (`rt_common.glsl` `GeomRecord`, 64 bytes, set binding 2): per batch, the vertex
  and index buffer addresses, first index, texture, lightmap, envmap and bumpmap indices, bump specular,
  GL material diffuse and transparency hint, flags (alpha test, lightmap, dynamic, unlit, envMask, alpha
  blended). `traceClosest` returns the hit `Surface`; `hitMaterial(surface, lod)` turns it into a
  `HitMaterial` (albedo, alpha, emission, lightmap light, reflectivity, envmap). `shadeSurface` is
  the Classic-style shading of a hit.
- **Light list** (`rt_lights.glsl` `RtLight`, binding 3, `rtFrame.counts.x` entries): every area light
  (position, colour × multiplier, GL attenuation, shadow and dynamic flags) and its source shape:
  a range of fixture triangles in the emissive list, or a sphere (`remaster.rt_light_radius`).
  `lightSamplePoint` samples it, `lightIrradiance` evaluates it.
- **Emissive triangle list** (`RtEmissive`, binding 4, `rtFrame.counts.y` entries, world space,
  rebuilt every frame by `VulkanRemaster::writeLights`): triangles with self-illuminated vertices
  (screens, lamps), additive batches (lightsaber blades, glows) and additive particles (force powers,
  sparks, fire). `emissivePoint`, `emissiveNormal` and `emissiveRadiance` sample and evaluate them; the
  light is the texel (a coarse mip) × the self-illumination or vertex colour, × alpha for additive ones.
  Up to 16384 triangles; fixtures are grouped by their light, the free triangles last.
- **Random numbers**: `rtSeed(pixel, salt)` and `rtRandom(state)`.
- Set 0 of the compute passes: 0 TLAS, 1 frame block, 2 records, 3 lights, 4 emissive triangles,
  5 textures (variable count, last). The scene pipelines' set 5 holds no TLAS ("Rays from compute").

## Lights

Lights come from the area's own list (`Scene::lights`, the module's light nodes), never invented.
All of them go into `lights[]`; the 32 nearest the eye also go into the frame UBO (`rt_frame.glsl`)
for the scene shader's loops:

- position, colour × multiplier, the object binder's quadratic attenuation `9 / (2 r²)`, and the
  light's shadow flag (stored as 1 + its `lights[]` index, so the soft shadows find its shape);
- lights that are ambient-only or have no radius or no colour are skipped.
Shadows keep Classic's lighting and **subtract** what a ray finds blocked. A fully lit pixel stays
exactly the Classic colour:

- **Entities** (creatures, doors, placeables): the three object lights Classic already shades them
  with (the push block's lights). Only those whose area light has the `shadow` flag cast; each of
  those is traced against all geometry. A blocked light's diffuse term is removed
  (`litTerm = max(vLit - blocked, 0)`). Tracing every light was tried first: fill lights placed under
  the floor or inside rock darkened whole creatures in `unk_m41aa`, so the module's own shadow flags
  decide.
- **Rays** start on the side of the triangle that faces the light, so a surface lit only through its
  smoothed normal does not shadow itself. The last 10 % of each ray, at least 0.25 m and at most
  1 m, is not traced, so a lamp's own housing does not block its light.
- **Lightmapped surfaces**: the lightmap holds static shadows already. Lights flagged `shadow` cast
  the shadows of dynamic objects onto it, traced against mask 2 only. The covered fraction darkens
  the lightmap by `shadowStrength` (default 0.85) times that light's share of the light at that
  point: `light = max(lightmap - blocked, lightmap × (1 - strength))`.
- **The stencil shadows** (Classic's blob/volume shadows) are skipped while ray-traced shadows or
  shadow maps run, so a shadow is not drawn twice.

### Soft shadows (`--rt-soft-shadows`)

KotOR lights are points; their real size is the fixture they sit in. A self-illuminated triangle whose
centre lies within 0.75 of a light belongs to that light's fixture (`writeLights`), and the shadow
rays aim at uniform points on those triangles, so a long fluorescent panel throws a long penumbra and a
small bulb a tight one. A light without fixture triangles uses a sphere of `remaster.rt_light_radius`
(10 cm). Each pixel traces `rt_shadow_rays` rays per casting light (default 2) with a new pattern every
frame; the temporal upscaler (FSR) or the eye averages them. There is no shadow-map resolution limit:
the shadow is as sharp as the rays. Moving objects are in the TLAS like everything else.

## Emissive lighting (`--rt-emissive`, ReSTIR DI)

Glowing surfaces cast real light (`rt_emissive.comp`), at render resolution, after the G-buffer:

1. **Candidates**: 8 per pixel, uniform over the emissive list, a uniform point on each. Their weight
   is the unshadowed light they would bring (radiance × both cosines / distance²) over the source pdf;
   one survives (weighted reservoir sampling). Its shadow ray runs at once.
2. **Temporal reuse**: the pixel's position goes through the last frame's view-projection; if the last
   frame's world position there matches, that reservoir joins, capped at 20 × the candidate count. A cut
   or a resize turns this off for one frame. The result is kept for the next frame.
3. **Spatial reuse**: up to 4 neighbours within 20 pixels with a similar normal and plane, then the
   final shadow ray, then the light arriving / π, clamped against fireflies.
4. The SVGF denoiser cleans it (its own history), and the composite adds `albedo × light` on every lit
   surface, lightmapped or not (a lightmap holds the area lights, not the glow of a screen or a saber).

Area lights stay with the Classic lighting (lightmaps and object lights); the shared list lets the
path tracer sample them with the emissive triangles.

## Reflections

Every surface reflects by its material (`docs/remaster/materials.md`, `shaders/rt/rt_specular.glsl`). Retail
marks reflective materials with an environment map (water, glass, polished metal, wet floors); the material
table adds what the surface is, and the two combine:

| Class | F0 | Strength | Roughness (table) |
|---|---|---|---|
| metal | the albedo's hue, 0.55 to 0.9 by its brightness | 1; 0.25 and at least 0.4 rough without a retail env map | 0.35, at most 0.25 when retail-shiny |
| water | 0.02 | 1 | 0.05 |
| glass | 0.04 | 1 | 0.05 |
| polished | 0.05 | 0.6 | 0.2, at most 0.15 |
| stone, wood, fabric, skin, foliage, unknown | 0.03 to 0.04 | 0.3 | 0.55 to 0.95 |
| sky, emissive | - | 0 | - |

- The weight is Schlick's Fresnel with a roughness-limited grazing term (`F0 + (max(1 - r, F0) - F0)(1 - cos)^5`)
  times the strength. A rough surface never turns into a mirror: stone reaches about 0.05 at grazing angles.
- Retail's env weight (`1 - texel alpha`, 0046ff70) multiplies the strength of an env-masked texture, so the
  artist's mask stays, and lifts a retail-shiny dielectric's F0 up to 0.15.
- `rt_reflections.comp` traces one ray per pixel where the weight at the view is at least 0.03: for the mirror
  layer's surface (environment-mapped, as before), or for the G-buffer's own surface when it has no env map but
  its material reflects and lies in front. `gbuffer.frag` writes the material record and texel alpha into the
  geometry target's w (RGBA32F). Below roughness 0.1 the ray is the mirror direction; above it a GGX
  visible-normal sample (at most roughness 0.6), jittered per pixel and frame.
- The hit is shaded as texture x lightmap (or ambient + lights) with fog. A miss keeps the Classic
  environment map on a mirror-layer surface and adds nothing elsewhere. A hit on a sky-class surface (a painted dome,
  MDL no fog) counts as a miss: the ray left the area, so the dome's painted clouds never show in a reflection, also
  where the dome stays in the TLAS (no procedural sky, no scene file).
- `scene_rt.frag` lays the reflection on at the weight, and the surface's own colour gives up as much (metal
  most). Water (retail: the map alone at `wateralpha`) blends at `0.35 x wateralpha + weight`: faint looking
  down, a mirror at grazing angles. An alpha-blended pane's reflection raises its cover.
- Rays see the whole TLAS, so objects off screen, behind the camera and moving appear in reflections. Water
  batches are not in the BLAS but still trace rays.

### Reflection denoiser

Between `rt_reflections.comp` and the scene pass (`VulkanRemaster::denoiseReflections`,
`shaders/rt/rt_refl_denoise.glsl`):

1. `rt_refl_temporal.comp`: reprojects each pixel's traced surface with the camera's motion (`prevViewProj`)
   into the last frame's history; a tap counts only on the same layer, within 2 cm + 1 % of the distance and
   0.1 of the roughness. The history is clamped to this frame's 3 x 3 neighbourhood (mean +- (1 + 1.5 r)
   sigma) and kept 4 frames at roughness 0.1, up to 32 at 0.5 and above.
2. `rt_refl_atrous.comp` twice (spacing 1, then 2, times 1 to 3 by roughness): 5 x 5 edge-stopping weights on
   layer, plane, normal (power 16), roughness and luminance (looser while the history is young). The second
   writes the target the scene pass reads.

A sharp surface (roughness below 0.1: water, glass) passes through untouched: its ray has no noise, so it
cannot ghost. Images: the traced surface (two, by frame parity), the history (two) and one intermediate, all
RGBA32F. History drops on a cut (`tuning2.z`) and on a resize.

## AO and GI (screen passes)

In a relit frame the AO multiplies the live sun too (relight has its own sky occlusion and shadows), so it darkens
to at most 0.35 there (`kRelitAoFloor`, composite.frag: `mix(0.35, 1, ao)`): a crease the rays see as closed went
black in full sun (unk_m41aa's shoreline lip). AO rays skip their first few centimetres (6 cm, 0.4 % of the eye distance further out): where two terrain meshes
meet with one a hair above the other, every ray from the lower one started under the upper and the seam went black.

1. **G-buffer prepass.** Every batch that writes depth and is not additive is recorded once more
   (the solid ones and the sorted blended ones: retail blends most default-state surfaces, so most
   walls and characters are alpha-blended batches), with rm-frame's remaster vertex shader
   (`scene_rm.vert`), pipeline layout and frame block, so the geometry matches the scene pass's
   jittered depth, into a normal target (RGBA16F) and an albedo target (RGBA8) with their own D32
   depth. `normal.w` holds the surface kind: 1 lightmapped, 0.5 dynamically lit, 0.25 unlit or
   glowing (vertex self-illumination of at least one half: lamps and light panels take no AO, GI or
   emissive light).
2. **Rays.** `rt_ao.comp` traces `aoRays` cosine rays within `aoRadius` (1.2 m) and stores the open
   fraction. `rt_gi.comp` traces one cosine ray per pixel and stores the light arriving (irradiance / π).
   What the hit sends back depends on the frame (see "GI" below). A miss reads the sky.
3. **Denoise** (below).
4. **Composite.** Inside the scene pass, after every surface the G-buffer holds (the solid ones, then
   the sorted blended ones that are not additive) and before the additive glows and the particles, two
   full-screen triangles on the HDR colour target only: a multiply (`ZERO, SRC_COLOR`: `dst × ao`)
   and an add (`ONE, ONE`: `gi·albedo·strength·ao`). The motion and reactive targets are masked out.
   Two draws replace a dual-source blend, so no extra device feature is needed. The sorted order
   puts every additive surface last, so the split keeps the single pass's draw order. Additive glows
   and particles stay un-occluded, as in Classic.
   A blended texel at or below half cover is a hole to the G-buffer, as to the rays (`kotor::matterAlphaRef`): the
   surface behind a leaf card's clear part or a pane keeps the pixel, its traced shadows, AO and GI. Grass cards
   (not in the BLAS) take GI but no AO (`rt_kind.glsl`): half their hemisphere is the ground.
   Both draws are weighted by the surface's **cover**, the G-buffer albedo's alpha: the alpha the
   scene shader blends a blended batch with (1 for every other batch). A blended batch without an
   alpha reference rasterises its clear texels too (retail leaf cards, `lda_leaf02` in danm13), so
   the G-buffer holds them; at full weight their GI made pale clumps and their AO dark cards in the
   canopies. With the weight, a clear texel takes neither, and a half-clear one half of each.

### GI

The GI pass bounces whatever lights the frame, so its colour is the colour of what the rays meet: a white wall
beside a red trim takes red, a floor near a fire takes orange. Two frames:

- **Retail** (lightmaps, no relight block). A hit is lit as Classic lights it: its lightmap, or the ambient plus
  the frame lights, plus its self-illumination. Non-lightmapped hits add albedo × the radiance cache. Receivers:
  dynamically lit surfaces, at `remaster.rt_gi_strength` (60 %), and lightmapped ones at the scene light file's
  **`gi_strength`** (default 0.35; 0 turns it off). The lightmap already holds the baked light, so the bounce on top
  of it is a share, enough for the colour bleed without lighting the room twice.
- **Relit** (lane relight, docs/remaster/relight.md). Nothing baked is left to hold the bounce, so it is traced
  from the live light (`GiLightBlock`, `rt_gi.comp` set 3, a copy of the relight frame block made each frame by
  `VulkanBackend::giLightBlock`). A hit's albedo (the texel in linear light; a rough metal reflects it too, as F0,
  so dielectric or metal every surface bounces its albedo) times the light on it:
  - the key light (sun or moon) through one shadow ray toward a point on its disc;
  - the relight lights (the file's own and the area's, `retail_lights`), one picked by what it brings, through
    its shadow ray, weighted by the pick; so a lamp behind a wall lights nothing through it;
  - its cached bounce (the radiance cache: one more bounce each frame, so light keeps bouncing), or before the
    cache holds it, relight's sky hemisphere dimmed by the hit's lightmap;
  - plus what it emits: vertex self-illumination when `--rt-emissive` is off (that pass samples those triangles
    itself), and on **emissive-class** surfaces (the material table: light strips, screens) without vertex
    self-illumination, the texel at `kGiPanelRadiance` (8). Those are lightmapped panels, which the emissive pass
    does not sample, so the GI rays are what lets them light the wall and floor around them. When the emissive
    lane gives them their own emission and puts them in `emissive[]`, `giRelitHit` must stop counting them.
  - A sky dome (class sky) and a miss send the relight sky (from above) or ground colour (from below).
  - One ray's value is clamped to 16 (fireflies).

  Every relit surface receives it, lightmapped or not. `scene_relight.frag` reads the denoised result
  (`VulkanRelight::attachGi`: set 5 bindings 3 and 4, the GI and the G-buffer depth; the fragment takes it only where
  the G-buffer holds its own surface) and uses it **in place of** relight's unoccluded sky hemisphere: the rays see
  the sky where it is open and walls where it is not, so interiors are not lit by a sky they cannot see. It feeds
  the diffuse lobe and, weighted by the Fresnel term, the specular one, both times relight's kept lightmap occlusion
  (relight.md "Lightmap"). The composite then adds no GI (it would add it in the target's 2.2 encoding).

  The radiance cache's later bounces count at half (`kGiRelitCacheBounce`, `rt_gi.comp`): KotOR's texels carry baked
  light, so a white corridor's albedo (0.6 to 0.8) made the bounces sum to 3 to 5 times the first and lit every
  corner alike (the Endar Spire read as a uniformly lit white tube with milky blacks).

With relight and `--rt-shadows` / `--rt-reflections`, the relit batches keep the relight pipelines (their key light
has its own cascades); the batches relight does not touch (unlit, sky, creatures with `"creatures": false`) take the
ray tracing scene pipelines. Relit surfaces therefore get no traced mirror reflections yet.

The radiance cache holds light in the frame's units (linear when relit, the target's encoding otherwise): switching
between the two clears it.

### Radiance cache

`rt_cache.glsl` is a world-space hash grid:

- 2^18 cells. Cell size is 0.25 m × 2^level, where level grows with distance to the eye.
- Each cell is keyed by position, level and the dominant axis of the normal.
- Linear probing, up to 8 probes. A checksum tells colliding cells apart.

The GI pass adds each pixel's incoming light into its cell with fixed-point atomics. `rc_resolve.comp`
then folds the sums into a running mean (weight `max(1/n, 0.05)`, n ≤ 32). It decays cells nothing
touched and evicts them at zero.

The cache sits behind `RemasterRadianceCache`, so FSR Radiance Caching can replace it once AMD ships
it for Vulkan.

## Denoising

**AMD's components, checked 2026-12-03:** FSR SDK 2.4 ("Redstone") ships Upscaling 4.1.2 and Frame
Generation 4.0.2 on DX12 and Vulkan. **Ray Regeneration 1.2.1** and **Radiance Caching 0.9.0
(preview)** are DX12 only. The SDK's known-issues table says: "Vulkan® is currently not supported for
Ray Regeneration and Neural Radiance Caching". (Sources: gpuopen.com/manuals/fsr_sdk/whats-new/, the
FidelityFX-SDK GitHub README, the Khronos news post for FSR 2.4.)

Candidates evaluated:

| Option | Vulkan | Licence | What it denoises | Verdict |
|---|---|---|---|---|
| FSR Ray Regeneration (FSR SDK 2.4) | No (DX12) | MIT (FidelityFX SDK licence) | Everything (ML) | Target once it ships for Vulkan |
| AMD FidelityFX Denoiser (FidelityFX SDK 1.x) | Yes | MIT | Shadows (one light), reflections | Fits RT shadows and reflections; not AO or GI. Candidate for soft shadows |
| NVIDIA NRD | Yes | NVIDIA RTX SDKs licence (proprietary) | All | **Rejected**: not permissive |
| Own SVGF-style (temporal + à-trous) | Yes | Ours | AO, GI | **Used** |

`RemasterDenoiser` is the interface:

- `svgf` (default): `dn_temporal.comp` reprojects the last frame's history through a world-position
  history and the previous view-projection. It rejects samples whose reconstructed position moved
  more than a few centimetres, then accumulates up to 24 frames (AO) or 32 frames (GI). After that,
  `dn_atrous.comp` runs three 5×5 B3 à-trous passes (steps 1, 2, 4) with normal, plane-distance and
  luminance edge stops.
- `none`: passes the noisy signal on (debugging).
- `amd`: logs that Ray Regeneration is DX12-only and uses `svgf`. A Vulkan Ray Regeneration build
  can implement the interface without other changes.

### Recordings (`--record-substeps n`)

A recording (`--record-fps`, `app/Recorder.h`) is offline, so each of its frames can take many renders.
`--record-substeps n` (1 to 64, default 1) renders every recorded frame n times while `record start` runs:

- The game steps once per recorded frame with dt = 1/fps, exactly as without the flag (scripts, waits, the
  campath, animation, the scene clock and the audio are untouched); then the renderer draws that same state
  n - 1 times unrecorded (`IRenderBackend::holdFrameRecording`) and once recorded. Each render traces new rays
  (the R2 sample index advances per render) and takes the next FSR jitter phase, at a camera that has not moved.
- The temporal histories count picture frames, not renders (`IRenderBackend::setRendersPerFrame`,
  `VulkanRemaster::setHistoryScale`): the SVGF caps (AO 24, GI 32, emissive 16) and the rough-reflection cap
  (4 to 32 by roughness) are multiplied by n. They span the same 0.8 to 1 s of the picture as at one render per
  frame, so moving light lags no more, and the n renders lower the noise instead of only refreshing it. Without the
  scale, 16 renders per frame made consecutive recorded frames carry independent noise (an EMA of 32 renders moves
  16 steps between them) and the video flickered as much as before.
- The SVGF history is RGBA16F, and the store's float-to-half conversion truncated: each store lost up to one step of
  the format, so the history settled about `frames` x half a step below the signal. At the live caps that is about
  1 %; with the scaled caps the picture drifted darker over the shot (end_m01ab at 32 renders a frame: mean luma 67
  to 42 instead of 54). `dn_temporal.comp` (`stochasticHalf`) now rounds the value itself, stochastically, onto a
  half-float value, so the store is exact and on average every frame counts in full.
- The sky's cloud drift and star twinkle run on the scene clock (`Scene::clock`), not the wall clock, so a slower
  recording does not move them faster.

Cost: about one remaster frame per extra render. RX 9070 XT, 1920x1080, FSR native, full RT set, `--rt-full-workload`:
end_m01ab 23 ms per recorded frame at n = 1, about 165 ms at n = 8 (tar_m02aa about 150 ms). n = 8 is the
setting used for the blog clips.

Ray-traced shadows are not denoised: one hard ray per light does not need it (soft shadows: 4-bit
visibility per light, 15 levels). Reflections have their own denoiser (see "Reflection denoiser"). Soft shadows (area-light cones) would need the FidelityFX shadow denoiser,
which is MIT and Vulkan. That is an open item.

Motion vectors and jitter belong to lane rm-frame. Until its foundation lands, reprojection uses the
world-position history (static scenes reproject exactly; moving creatures fall back to the
position test). When rm-frame merges, the temporal pass should read its motion vectors instead.

## Shadow maps (raster fallback, S17-01)

The fallback covers the same light Classic's stencil shadows use: the scene's shadow slot,
`pickShadowLight`, used only while the focus is 1.75 below it (00451a50).

- It renders a 1024² R32F distance cube, holding distance / far, with dynamic objects as casters.
  The lightmap already holds static shadows.
- `scene_rt.frag` (`RM_SHADOW_MAP` variant) takes a 4-tap compare with a slope bias and applies it
  the same subtractive way as the ray-traced shadows.
- This is what `--rt-shadows` falls back to without ray queries. `--shadow-maps` asks for it directly.
- Shadow maps cannot run alongside `--rt-reflections`, because one scene shader variant runs per
  session: the log says so, and `--rt-shadows` covers that case.

## Frame order

```
VulkanBackend::recordRemasterFrame (rm-frame)
  frame_.prepareTargets
  -> beginFrame (timestamps, barrier after last frame's remaster passes)
  frame_.beginFrame -> SceneMotion; setRemasterPass
  -> prepare: BLAS builds/refits, TLAS, records, frame UBO (SceneMotion's matrices), shadow cube
  -> G-buffer prepass, shadow and reflection rays (rt_shadows / rt_reflections), AO/GI/emissive rays,
     radiance cache resolve, denoise      (G-buffer with any of --rt-shadows / --rt-reflections /
                                           --rt-ao / --rt-gi / --rt-emissive)
  scene pass into HDR / motion / reactive: solid surfaces (ray tracing scene pipelines, set 5),
     blended surfaces that are not additive, composite, additive surfaces and particles
  -> endScene (timestamp)
  rm-frame post passes, setRemasterPass(nullptr)
  -> endFrame
  frame_.resolve (upscale), UI at output resolution
```

Descriptor sets of the scene variant pipelines: 0-3 the four textures, 4 rm-frame's frame block,
5 the traced scene set (frame UBO, shadow target, reflection target, G-buffer depth; or the frame UBO
and the shadow cube). The scene pipelines hold no acceleration structure and no ray query.
The push block is rm-frame's (previous model rows in place of the view-projection).

Images stay in `GENERAL` layout. Screen targets follow the remaster frame's render extent: resizes
and render-scale changes recreate them and reset the history (`remaster: screen targets WxH` in the
log). A cut in `SceneMotion` also resets the denoiser history. The denoiser reprojects by world
position through the previous view-projection rather than reading rm-frame's motion target, because
that target is written in the scene pass, after denoising.

## Tests

`engine/scripts/check_remaster_rt.py`, registered in ctest, runs hidden-window Vulkan readbacks.
For each feature it compares six runs:

- **off**: Classic;
- **classic**: `--rt-<feature>` without `--remaster`, which must equal off exactly;
- **base**: `--remaster` alone, the reference for the rest;
- **stats**: `--remaster --rt-stats`, which must equal base exactly;
- **on**: the mode is logged, the frame is not blank, and it differs from base;
- **fallback**: `--rt-unsupported`. Shadows fall back to shadow maps; the others must equal base
  exactly.

It adds a resize run with every feature on (`--capture-action resize:960x540@30`). `--validate` turns
on `VK_LAYER_KHRONOS_validation`; the off and base runs' messages (Classic's and the remaster frame's
own) are the baseline, and any other message fails. `--timing` records GPU times (without the
validation layer, at 1920×1080, 400 frames).

### Comparison captures (Classic | remaster | remaster + feature)

Every shot is deterministic: a fixed module and capture camera, `--fixed-dt`, a fixed frame count
and window size, so the same options give the same image. `--side-by-side` writes
`<feature>_compare.bmp` into `--out`; one shot by hand:

```
kotor_engine --vulkan --hidden --install <game> --width 1920 --height 1080 --frames 90 --fixed-dt 0.0166667
             --no-audio --no-movies --module end_m01aa --capture-camera entry
             --remaster --rt-emissive --screenshot emissive.bmp
```

| Feature | Shot | Switches |
|---|---|---|
| shadows | `--module unk_m41aa --third-person` | `--rt-shadows` |
| soft shadows | `--module unk_m41aa --third-person` | `--rt-shadows --rt-soft-shadows` |
| AO | `--module end_m01aa --capture-camera entry` | `--rt-ao` |
| reflections | `--module lev_m40aa --capture-camera entry` | `--rt-reflections` |
| GI | `--module end_m01aa --capture-camera entry` | `--rt-gi` |
| emissive | `--module end_m01aa --capture-camera entry` | `--rt-emissive` |

Leave out `--remaster` and the switches for the Classic image. Captures of game content stay local
and are never committed.

## Culling and ray quality (lane perf)

**View culling** (`render/Culling.h`, on by default, `--remaster-no-culling` / `remaster.culling 0` for A/B timing):
the remaster's raster views test each room batch (per-batch boxes of the area mesh) and each creature, door and
placeable (its mesh box) against the view's four side planes, never near or far, with padding for jitter, wind
sway and the vertex ring's one-frame lag. Applied to the main view and its G-buffer and mirror layers, the haze
depth (which also takes the area's VIS room flags, as the scene pass does), the relight cascades and the sun
shadow map (their own side planes; their depth range keeps the casters toward the light). Classic never culls.

**TLAS culling** (same switch, never with the path tracer): a dynamic instance stays in the TLAS when it is within
24 m of the eye (off-screen shadows and reflections of what stands around the viewer), or inside the view's side
planes grown by 4 m plus three times its height (a low sun's shadow from outside the view). Otherwise it is left
out and its BLAS is not refit; the BLAS is kept 120 frames, so it returns with a refit. Dynamic instances under
0.2 m (hilts, items) go under mask 4: in shadow and reflection rays, not in the AO and GI rays.

**Ray quality** (`--rt-quality base|medium|high|ultra|auto`, `remaster.rt_quality` 0..3, -1 auto):

| level | GI rays | rough-reflection rays | AO rays |
|---|---|---|---|
| base | 1 | 1 | the AO setting (2) |
| medium | 2 | 2 | 4 |
| high | 4 | 4 | 6 |
| ultra | 8 | 8 | 8 |

Auto starts at base and every 30 full-workload frames steps up while the predicted GPU frame stays within 90 % of
`--rt-budget-ms` (default 16.7), down past 105 %. `--fixed-dt` runs stay at base; `--rt-full-workload` (final
stills) takes high. The per-pixel sample start is interleaved gradient noise (fine-grained, which the a-trous
filter removes, instead of white noise it smears into blotches). A camera cut keeps the AO and GI history
(reprojected through the true previous camera, kept only where the world position matches), so shot /
reverse-shot dialogue does not restart from one noisy ray.

The temporal passes (GI/AO/emissive `dn_temporal.comp`, reflections `rt_refl_temporal.comp`) keep a pixel's
history when the reprojected old position lies within the distance tolerance of the surface's plane and within
two pixel footprints along it (eye distance x pixel angle / facing). A fixed 3D distance rejected the history of
grazing floors every frame (camera jitter alone moves their positions metres), which left low-frequency blotches.

`--perf-log [n]` logs each pass's GPU time (averages over n frames, default 120).

Measured 7 Dec, RX 9070 XT shared with up to three other GPU jobs (so absolute numbers carry noise), 1920x1080,
full RT set, FSR native AA, `--gpu-times` GPU frame averages; lane/blog b93509b as "before":

| scene | before | culling (base rays) | culling + high |
|---|---|---|---|
| tar_m02aa opening dialogue | 26.9 ms | 17.4 ms | 26.0 ms |
| end_m01ab corridor + pan | 17.7 ms | 12.4 ms | 23.5 ms |
| danm14aa courtyard + pan | 24.3 ms | 13.6 ms | 16.2 ms |

Noise, tar_m02aa dialogue (5 `--fixed-dt` frames), luma RMSE against an ultra render of the same frames:
before 0.91-1.13, high 0.52-0.64.

### GI ray pooling, parallel poses, frame timing (lane perf, 8 Dec)

**GI ray pooling** (`rt_gi.comp` built with `-DGI_POOL`, module `rt/rt_gi.comp.gi_pool`: a second pipeline, so the
per-pixel one keeps the registers and occupancy it had; with the pooled path in the same module, unpooled GI ran
35-45 % slower): from 4 GI rays a pixel up (high, ultra) each pixel traces a quarter of them and
takes the mean of its 2x2 block's rays that lie on its own plane (normals within ~25 degrees, position within four ray
offsets of the plane). The block's pixels share one sample sequence and take its consecutive samples, so the four rays
are the stratified set one pixel traced before; with independent per-pixel sequences tar_m02aa showed low-frequency
blotches on its ceilings. The blocks shift by a pixel each frame (four alignments; the GI dispatch has one more group
each way), so no 2x2 pattern stays. Base and medium (1, 2 rays) are unchanged. rt-gi at high: kas_m23aa 17.3 -> ~4 ms,
end_m01ab 8.4 -> 2.5 ms.

Pooled, the estimate keeps the sample count, but against an ultra render of the same frames its error is a little
higher where surfaces break into many small planes (tar_m02aa's ceiling panels: luma RMSE 0.73 -> 1.28; kas, end and
korr within 0.05). So it runs only where GI dominates: `--rt-gi-pool auto` (`remaster.rt_gi_pool` -1, the default)
measures the GI pass (two timestamps of its own, `VulkanRemaster::lastGiMs`) against the watchdog's GPU frame every 30
frames at the full workload, pools from 42 % of the frame and stops when the unpooled pass (four times the pooled one)
would take under 38 %. Each scene starts unpooled. `on` and `off` pin it (comparison captures). Of the blog scenes,
at native end_m01ab, kas_m23aa and unk_m41aa pool (GI 42-54 % of the watchdog's frame; korr_m36aa sits at ~35-43 %
and pools in some runs), with FSR Quality end_m01ab and kas_m23aa; tar_m02aa never does. The decision follows GPU timings, so a capture that must repeat pins it.

**Parallel poses** (`GameSession::updateAnimations`): the meshes to pose are collected and posed with
`std::for_each(std::execution::par)` after both clip loops. A pose reads only its own mesh and the immutable models,
and nothing in the loops reads a pose built that frame, so the result is the same as before. An attached item queued
twice is posed once, with the parent's fields of this frame (before, the first pose was thrown away). CPU pose time:
manm26ac 10.3 -> ~3 ms, danm14aa 7 -> 2.5 ms.

`VulkanScene::refreshEntityMeshes` hashes, boxes and keeps the motion positions of a new pose in one pass (was three).

**Recording readback** (`ensureCaptureBuffer`): the per-frame copy of the presented image (`record start`, `--hidden`,
screenshots) is read back from a HOST_CACHED system-memory type; the first HOST_VISIBLE | HOST_COHERENT type is not
cached for the CPU, and the 8 MB memcpy out of it took ~23 ms of every recorded 1080p frame (4x at 4K). tat_m18aa's clip
(the blog recording's flags): recorded frames 39.5 -> 18.5 ms, the whole run 27.5 -> 17.2 s; the video is
bit-identical. This, not the scene, is why the blog runs' `Frames: ... avg ms/frame` hardly changed from 1080p to 4K
with two substeps (that average also counts the pre-roll, at vsync, and any cold pipeline-cache stall).

**Frame timing** (`--perf-log`): input scripts take `perf start` and `perf stop <label>`. The window logs
`perf frame ms` (wall-clock: avg, p50, p99, low1 = the mean of the slowest 1 %, frames with a script shot left out),
`perf cpu ms` (CPU sections: `g-*` inside GameSession::update, then scene work, mesh refresh, command recording,
fence wait, acquire, submit and present) and `perf gpu ms` (the passes, with the GPU frame's percentiles). A GPU frame
half again over the window's average logs `perf spike` with its passes. Run with `--fixed-dt`, the stills of a run are
reproducible to ~0.5 levels of luma RMSE, so before/after stills compare directly.

Measured 8 Dec (RX 9070 XT, exclusive GPU, 1920x1080, full RT set, `--rt-full-workload` so ray quality high, 15.6 s
camera path of each blog clip at `--fixed-dt 1/30`; GPU clocks moved timings by up to 25 % between runs): see the lane
perf report. The camera path of every blog scene holds 30 fps at native, 1 % lows included (slowest: korr_m36aa,
21 ms, 1 % low 25); with FSR Quality every scene averages under 16.7 ms, and the 1 % lows of end_m01ab (17), danm14aa
(18-19: lane/blog's relit day and night, relight cascades and 378 room batches, 16 ms GPU) and korr_m36aa (21:
relight cascades) pass 16.7.

Open (lane perf): with the parallel pose, the GPU's relight cascades and G-buffer take ~1 ms more in the GPU-bound
native scenes (manm26ac 1.4 -> 2.6 ms, korr_m36aa 2.9 -> 3.8; sequential poses measured the same tree back to
baseline). Not the vertex ring's memory (in device memory it was worse), nor the thread count (4 tasks: the same).
Kept, since the CPU-bound FSR Quality frames gain 4 ms (manm26ac 16.9 -> 12.5, tat_m18aa 15.9 -> 11.8).

## Numbers

See "Measured" below (RX 9070 XT, 1920×1080, `--rt-stats`, averages over 60 frames).

## Open items

- FSR Ray Regeneration and Radiance Caching for Vulkan (AMD), behind `RemasterDenoiser` and
  `RemasterRadianceCache`.
- Soft shadows with the FidelityFX shadow denoiser (MIT, Vulkan).
- Use rm-frame's motion target in the denoiser (needs the scene pass split before denoising, or a
  motion prepass) instead of world-position reprojection.
- Changing the `rt_*` settings at runtime (now read at start only).
- Shadow maps together with ray-traced reflections (needs a third scene variant).
- Areas with more textures than the bindless limit: alpha tests past it are skipped.
