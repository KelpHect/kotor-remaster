# Remaster: per-scene lighting and volumetric haze (lane atmos)

Code: `engine/src/kotor/SceneLight.{h,cpp}` (the file and its data-level apply), `engine/src/render/VulkanAtmosphere.{h,cpp}`
(the GPU passes), shaders `engine/shaders/atmos_*`. Example file: [scene-light-example.json](scene-light-example.json).

## The rule

Remaster only. Classic never reads a scene light file and never builds these passes. With no file and no
`--remaster-volumetrics`, the remaster frame records nothing new and looks as before. GL and the null backend
ignore all of it. The files are our own authored data: they live outside the repo and outside the game folder.

## Settings

| settings.ini | command line | meaning |
|---|---|---|
| `remaster.scene_light=FILE` | `--remaster-scene-light FILE` | a scene light file for every module |
| `remaster.scene_light_dir=DIR` | `--remaster-scene-light-dir DIR` | `DIR/<module>.json`, preferred over the file when it exists |
| `remaster.volumetrics=1` | `--remaster-volumetrics` | sun shafts and height haze (a file's `volumetrics.enabled` overrides it per scene) |
| — | env `KOTOR_ATMOS_DEBUG=scatter\|transmittance\|shadow` | tuning: show the scattered light, the transmittance or the sun shadow map at each surface |

The file is applied when the module loads (`GameSession::setSceneHook`), only when the remaster frame runs on
Vulkan. The log says what changed (`Remaster scene light <file> applied to <module>` and one `scene light:` line
per change) and what the frame runs (`Remaster atmosphere for <module>: ...`). A file with a `module` key that
names another module is refused; any syntax error, unknown key or value out of range refuses the whole file.

## The file

Every key is optional. Colours are display-referred like KotOR's own ARE and MDL colours. `//` line comments and
keys starting with `_` are notes.

| key | what it does |
|---|---|
| `sun.azimuth`, `sun.elevation` | degrees; azimuth 0 = +Y (north), 90 = +X (east). Moves the sun light objects are lit by (`Scene::sunPosition`, at retail's distance) and the haze's sun |
| `sun.colour`, `sun.intensity` | the ARE sun diffuse (`Scene::diffuse`) = colour x intensity |
| `ambient.colour`, `ambient.intensity` | the ARE SunAmbient = colour x intensity; the intensity also scales DynAmbient |
| `fog.enabled`, `fog.colour`, `fog.near`, `fog.far`, `fog.density` | the area's linear fog; density > 1 divides near and far |
| `exposure` | stops, in linear light before the haze and the grade |
| `gi_strength` | share of the ray-traced GI bounce laid on lightmapped surfaces in a frame that is not relit (default 0.35, 0..4; 0 = none). raytracing.md "GI" |
| `grade.lift`, `gamma`, `gain` | per channel; gain and gamma in linear light, lift on the display-referred value (as a grading tool's lift): 0.01 puts black at 1 % of the display range. Before lane blacks lift was applied in linear light, where the 2.2 encoding turned 0.01 into 12 % (milky blacks) |
| `grade.temperature`, `tint` | -1..1 white balance, luminance kept |
| `grade.saturation`, `contrast` | contrast around mid grey in log space |
| `lights[]` | `type` point or spot, `position`, `colour`, `radius` (m), `intensity`, `casts_shadow`, `direction`, `cone` (half angle), `softness`, `volumetric` (scatters in the haze, default on), `relight` (screen-space light on surfaces, default off) |
| `volumetrics` | `enabled`, `density` (per m at the base height), `height_falloff` (per m), `base_height` (world z, default the area's entry), `anisotropy` (HG g), `intensity`, `colour`, `max_distance` (m), `ambient`, `sun_shafts`, `clear_distance` (m: no haze nearer, full density from twice it), `sky_veil` (0..1, the share of the haze in front of the sky) |
| `sky` | the procedural sky, below: `enabled` (default on when the block is there), `turbidity`, `brightness`, `stars`, `moon_brightness`, `twilight_haze`, `clouds.coverage`, `clouds.speed`, `clouds.direction`, `rooms` (the area rooms that are sky: the procedural sky replaces them and the haze treats them as infinitely far; without it only rooms named `*_sky` count. The log line "atmosphere sky rooms" lists the fog-free rooms as candidates, but walkable terrain can be fog-free too, so check by eye; `"enabled": false` keeps the list without drawing the procedural sky). The hour comes from lane relight's `time_of_day` |

## Extra lights

Each light is appended to `Scene::lights` (priority 1, type 1, its shadow flag), so it reaches everything that
reads the area's lights: the object binder picks it for creatures, doors and placeables (the raster light loop,
three lights per object), non-lightmapped room parts take it, and rm-rt's `writeLights` puts it in
`rt_lights.glsl`'s list (ray-traced shadows when `casts_shadow`, the path tracer's light list). To those paths
a spot light is a point light; the cone applies in the haze and the relight. Lightmapped rooms take no dynamic
light in Classic, so a light with `relight: true` also lights the visible surfaces in the composite, from the
depth (normal from the depth's derivatives, the surface's own colour at a fixed reflectance as its albedo). That
is an approximation and can add to what an object already gets from the same light; it is off while the path
tracer runs.

## The haze (`--remaster-volumetrics`)

All compute or plain raster; no ray queries.

0. **Haze depth**: the area's matter drawn depth-only from the eye with this frame's (jittered) projection, alpha
   cutouts tested like the shadow map (`kotor::matterAlphaRef`, the rays' test). The scene's own depth holds the whole card of blended foliage (retail
   draws canopies blended with depth writes), which made the haze treat a canopy's gaps as solid; the haze
   integrates against this depth instead, and the leaves keep the haze of the wall behind their gaps.
1. **Sun shadow map**: 2048², D32, orthographic, a box of half size `max_distance` around the eye (texel-snapped)
   and 250 m either side along the sun. Rooms and objects with their alpha cutouts (blended surfaces tested at
   0.5); no glows, effects, water, grass or `_sky` rooms.
2. **March** (`atmos_march.comp`, half resolution): from the eye to the nearest surface of each 2x2 block (or
   `max_distance`), 32 steps, offset per pixel and per frame by interleaved gradient noise. Density
   `density x exp(-falloff x (z - base))` (at most 4x below the base). Light: the sun through the shadow map
   (hardware 2x2 PCF) with a Henyey-Greenstein phase, the ambient (isotropic), and the file's lights
   (windowed inverse square, cone, HG). In an **enclosed** area (no sky room, no fog-free room, no `sky` block; the
   "atmosphere sky rooms" log line says "enclosed") the ambient term is 0: no sky lights the air of a corridor, and a
   flat ambient in-scatter laid a constant veil over every dark corner. Only the lights (and a sun) scatter there. Energy-conserving steps. Output: scattered light (rgb), transmittance (a),
   and the block's distance.
3. **Temporal** (`atmos_temporal.comp`): a depth-aware 3x3 mean of the march, blended (8 %) with last frame's
   result reprojected through the last view-projection, clamped to the neighbourhood, dropped on a distance
   mismatch (disocclusion), a cut, a resize or a scene change.
4. **Composite** (`atmos_composite.frag`, full resolution): depth-aware bilinear upsample (taps on another surface
   weigh nothing: no halo at character edges), `scene x transmittance + scattered`, then the grade. It runs on
   the HDR scene target before rm-post (AO, bloom, tone map) and the upscaler.

**FSR.** The haze is composited into the colour FSR reads, over the surface's own depth and motion. It is
temporally stable after its own accumulation and smooth in space, so it is not marked reactive (marking it would
make FSR trust its history less and show more noise). The frame has no transparency-and-composition mask yet.

**Cost.** Budget: under 1 ms at 1440p on an RX 9070 XT. The march is 1280x720 x 32 steps with one shadow tap
per step; the passes write GPU timestamps (`Remaster atmosphere GPU: ...` every 600 frames and at exit). Not
measured on the real GPU in this lane (software Vulkan only).

## Sky (`"sky"`)

**One sun.** The sun and the moon come from lane relight's time of day (`kotor/Relight.h`: `time_of_day` in the
file, script steps `time <h>` and `timelapse <a> <b> <s>`; `Scene::relight->sky`). `kotor::sharedSunAndMoon(scene)`
(`kotor/AtmosSky.h`) reads it (without a time of day: the file's or retail's sun, the moon opposite), and
`kotor::sunDirection(scene)` gives the key light (the moon at night). The haze's light and the sun shadow map
follow the key light and `Scene::diffuse`; the sky follows the sun and the moon. Nothing here keeps a second clock.

- **Atmosphere**: Hillaire 2020 constants (Rayleigh, Mie, ozone; km), single scattering with a flat
  multiple-scattering term. `computeAtmosSky` integrates it on the CPU for the sun's colour, the horizon colour
  and the eye's adaptation (cached while the sun stands still); `atmos_skyview.comp` fills a 256x128 sky-view
  table each frame (azimuth x elevation, denser at the horizon) lit by the sun and the moon, plus an orange
  twilight band toward a set sun (the light scattered more than once that single scattering misses).
- **Composite**: sky pixels (no matter in the haze depth) take, under what the scene pass drew over the sky (frame.md
  "HDR alpha"; the sky rooms are left out of the scene pass), the table times the adaptation, the sun disc, a moon
  disc shaded by the real sun direction (its phase follows), procedural stars at night (twinkling), and drifting
  procedural clouds lit by the sky and the sun. No textures, nothing downloaded.
- **Sky rooms**: an LYT room named `*_sky`, or one wider than 300 m (danm13's `M13aa_99z` dome, 1247 m), is not
  matter: it stays out of the haze depth and the sun shadow map, so the procedural sky replaces it.
- **Haze**: its ambient is the sky's horizon colour; density x `1 + twilight_haze` at dawn and dusk, x 1.3 at night.
- **Night on lightmapped rooms**: the baked rooms keep their light unless the file also has lane relight's
  `"relight"` block (the world lit live); use both for a time-lapse.

## Water (`"water"`)

Our own water surface in place of retail's water and surf planes: [water.md](water.md). It is drawn into the haze
depth, so the open sea is hazed by its distance and never replaced by the sky.

## Open

- The path tracer keeps retail's sun direction (`VulkanPathTracer.cpp` kSun*): it should read
  `Scene::sunPosition`. Its sun colour and ambient follow the file already (it reads `Scene::diffuse` and
  `Scene::ambient`).
- The haze ignores the extra lights' shadows.
- AO (rm-post) runs after the composite, so it darkens the haze in front of occluded corners a little.
