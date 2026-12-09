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
| `fog.enabled`, `fog.colour`, `fog.near`, `fog.far`, `fog.density` | the area's linear fog; density > 1 divides near and far. Retail's fog is mixed over the final colour, relit or not, in its own flat colour: a retail fog tuned against a dark bake turns relit far geometry into flat silhouettes (korr_m36aa: fog 0-450 m in dark mauve 0x3A3449 over a black-baked shaded side made the 37 m statues uniform purple shapes, in Classic too). In a relit scene with the volumetric haze, prefer `"fog": {"enabled": false}` and let the lit haze be the aerial perspective |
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

With a `relight` block (relight.md) the relight pass already lights the visible surfaces with every light in the
file, with its true albedo, falloff and cone, whatever its `relight` flag. `relight: true` then adds the
composite's approximation on top: the light counts twice, and the fixed-reflectance albedo paints a flat,
saturated patch on dark ground (danm14aa at night: the speeder's flood lamp, colour [1, 0.6, 0.28], made a red
disc on the grass several times brighter than its relit pool). In a relit scene leave `relight` off for new lamps.
The engine still applies the composite term there because the lamps already tuned with it (the door lanterns,
korr_m36aa, manm26ac, tar_m02aa) would change.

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

## Worlds (lane worlds): the horizon, our own sky, ground dust, shaft control

Everything here is opt-in per scene file and Remaster only; a file without these keys records exactly what it
did before. Shaders `atmos_worlds.glsl` (shared), `atmos_measure.comp`, `atmos_resolve.comp`, `atmos_far.comp`,
`atmos_clouds.comp`, `atmos_cloudshadow.comp`; all compute or the existing composite, no ray queries. Everything
that moves moves with the game clock (`Scene::clock`), so recordings repeat exactly, and with the time of day.

| key | what it does |
|---|---|
| `sky.suns[]` | our own sun discs: `azimuth_offset`, `elevation_offset` (degrees from the key sun; the first is the key sun), `colour`, `intensity`, `diameter` (degrees), `limb_darkening` (u of `1 - u (1 - mu)`), `light` (a second sun's share of the key light in the haze, the clouds and the far terrain). Drawn over the procedural or the painted sky, behind the clouds; they replace the procedural sky's own disc. At most 4 |
| `sky.moons[]` | up to 4 moons: `azimuth` (degrees, 0 toward +y, 90 toward +x, as the sun discs), `elevation` (where the moon stands at `at_hours`), `at_hours` (22.5: the local time at which the azimuth and elevation hold, the moon's orbital phase), `period_days` (0: the sidereal orbit in standard days; the moon drifts against the sky by 15 x `day_hours` / (24 x `period_days`) degrees an hour at night (18:00 to 06:00), the day balancing it so each day ends where it began; 0 = no drift), `diameter` (degrees across), `colour`, `day` (the lit side by day, x the sky's brightness behind it: a pale disc, its dark side the sky), `night` (x a full moon's radiance), `texture` (maria contrast), `earthshine` (the dark side, x the lit side). With a time of day each turns about the celestial pole with the sun, at the sun's 15° a game hour less its drift (`moonDirectionAt`, kotor/Relight.h): it rises in the east and sets in the west. Its phase is lit by the time of day's sun, and turning together with the sun keeps the moon's elongation from the sun (so its crescent) nearly fixed through the night; only the drift changes it. Without a time of day it stays at its azimuth and elevation. Each is a sphere lit by the key sun, behind the clouds; drawn over the procedural or the painted sky. Dantooine: docs/remaster/dantooine-sky-lore.md |
| `sky.moon_day_face` | 0..1 (0): by day, the `sky.moons` discs' full face drawn over the finished sky (after the haze's glare), at the sky's own luminance there (x 1.05 at most, maria and limb: never darker than 0.79 x the sky), as retail's painted dome shows its moons whatever the sun does. Only for a moon within 45 degrees of the sun (full within 25): there the phase is new and the glare washes it out; further away the pale phase already reads and an opaque face would look pasted on. Fades out with the night (the night moons are unchanged); clouds and far terrain cover it. Dantooine: 1 (shot-1, 17:54, the moon beside the low sun) |
| `sky.volumetric_clouds` | `type` cumulus (default), stratus, cirrus or haze; `coverage` (0.3: about that share of the sky under some cloud), `bottom` (1500) and `thickness` (1800, m above the ground), `density` (1, x the type's extinction), `scale` (1, x the weather cells and the billows), `speed` (8, m per game second), `direction` (60, compass, toward; give the grass's `nature.wind.azimuth` so they drift together), `shadows` (0.8, 0..1 on the sunlit ground), `colour` (albedo tint), `seed` (another sky, same settings). Lane clouds: `cirrus` (0, 0..1: a thin sheet of streaks above the layer, drawn along the wind), `cirrus_height` (8000 m), `moon_light` (1, x the `sky.moons` light on them by night), `erosion` (1, 0..2: the Worley erosion of the edges, 0 = smooth blobs), `sky_light` (1, x the sky's light on their shadowed sides). Replaces the procedural sky's flat cloud layer. Dantooine: cumulus 0.42, 1600 + 1700 m, cirrus 0.15, direction 45 (the grass wind) |
| `horizon` | `match` (0..1: the painted backdrop's ground moved onto the walkable terrain's measured edge colour), `saturation`, `keep_below` (degrees seen from the backdrop's centre: the painted ground line; with the procedural sky on, the painted backdrop is kept below it and the procedural sky drawn above it, so retail's painted suns go), `softness` (degrees), `measure_from` (m: terrain this far away near the ground is the "edge"), `visibility` (m: the aerial perspective's e-folding distance beyond the haze) |
| `horizon.far_terrain` | procedural dunes past the module edge to the horizon: `height` (world z; default the haze's base), `amplitude`, `wavelength`, `direction` (crests across the wind), `ripples`, `start` (m), `fade_start`, `fade_end` (m, faded into the matched backdrop), `sink` (m below the height) |
| `volumetrics.ground_dust` | a ground-hugging dust layer in the haze march: `density` (per m), `height` (e-folding m above the base height), `colour` (albedo), `scale` (m, wisp size), `contrast` (0 uniform .. 2 sparse wisps), `wind_speed`, `wind_direction`, `reach` (m), `gusts` (0..2, default 0: broad gust fronts race through the layer along the wind at 2.2 x its speed, fronts about 9 x `scale` long; inside one the dust is up to 1 + 2 x `gusts` times thicker and its height 1 + 1.5 x `gusts` times higher, then it settles). Not cleared near the eye |
| `volumetrics.shaft_limit` | the haze's scattered light is scaled by the exposure and soft-limited to this many times the scene's measured mean luminance (0 = off, as before) |
| `volumetrics.light_scatter` | scales the point and spot lights in the haze (default 1, physical; 5-15 gives a lantern a visible halo in night mist). The file's lamps scatter at their switched level (`on_at`: dark by day), and with a `relight` block the area's own lights (those relight lights surfaces with, `retail_lights`) scatter too. Each light is integrated over each march step in closed form (the windowed inverse square along the ray), so a lamp a few metres across never falls between samples; not cleared near the eye. Unshadowed |
| `volumetrics.light_glow_limit` | soft limit of the lights' scattered light, as a share of the brightest light's linear luminance (default 0.3): a halo never blooms into a white blob |
| `volumetrics.shaft_phase_max` | caps the sun's Henyey-Greenstein peak (isotropic = 1), so a low sun in view glows instead of whiting out |
| `volumetrics.forward_distance` | m (default 0, off): the sun's forward peak above isotropic fades in from a quarter of this distance to it, so the glow toward a low sun sits on far terrain and the sky, and a backlit player, stone or grass a few metres away keeps its deep shadows (Dantooine toward the sun) |
| `sky.mode` | `"procedural"` (default: our sky replaces the sky rooms) or `"hybrid"`: the painted dome (retail's, or a pack's with `--override-dir`) stays as the far layer. It is graded by the time of day (dimmed and warmed toward dusk), its highlights lifted into HDR, and above the horizon it crossfades to the procedural night sky (stars, moon) as night falls. Our suns, moons, clouds, far terrain and haze go over it as over the procedural sky; the sky rooms stay out of the rays and the relight |
| `sky.painted_sun` | hybrid: `azimuth`, `elevation` (degrees, as the moons), `radius` (degrees, default 10): the painted sun is masked (soft over the outer 40 %) and filled with the painted sky just outside the mask at the same elevation, left and right of it (the procedural sky at the painted brightness when neither side is on screen), so our key sun is the only sun |
| `sky.highlight_lift` | hybrid: the painted sky's highlights (luminance 0.55 to 1) scaled up to x (1 + this) at white, outside the painted sun's mask (default 0.5) |
| `sky.horizon_blend` | hybrid: degrees above the horizon over which the painted sky meets our aerial blue (default 0, off: on Dantooine 4 degrees drew a pale stripe; the painted ground below the horizon stays), so the haze over the terrain and the sky behind it share one colour |
| `sky.zenith_tint` | rgb: the procedural sky multiplied by it straight up, by none at the horizon (`sqrt` of the elevation's sine between): a painted sky's deep zenith blue. Default 1,1,1 |
| `relight.lightmap_tint` | 0..1 (default 0): the share of the lightmap's chroma (linear, luminance 1) kept on the relit albedo. Retail colours sand, grass and rock through the bake (Tatooine's dunes are a pale texture under a gold lightmap); without it a relit dune turns white |
| `relight.gi_fill` | scales the traced bounce that replaces the sky hemisphere when RT GI is on (default 1): the shadow fill, so sunlit shadows are never black |

**Measurements.** `atmos_measure.comp` reads one pixel in 16 of the scene before the haze into four buckets (the
walkable terrain's far edge, the painted backdrop's ground, every surface, the painted sky just above the
backdrop's horizon); `atmos_resolve.comp` keeps smoothed means (a fifth of each frame; a bucket with nothing in
view keeps its mean). The backdrop's centre is the middle of the sky rooms' bounds (logged: "Remaster
atmosphere backdrop"); a backdrop pixel's elevation is measured from it at the ground height, so `keep_below`
does not move with the eye.

**Far terrain.** For pixels with no matter in the haze depth, a 64-step geometric heightfield march (curved
planet) with a bisection refine; transverse dunes with a gentle windward slope and a steep slip face, bent by
noise, on a long swell; ripple normals that fade by 1.8 km. Lit by the key sun and the second sun with the
dunes' own soft shadows and the cloud shadows, plus the sky; coloured as `edge mean x light(n) / light(flat)`,
so flat far ground has the measured edge colour exactly. Then the aerial perspective toward the horizon sky.
The haze march treats it as ground (full haze in front, not the sky veil).

**Clouds** (lane clouds; Schneider 2015 and 2017, Horizon Zero Dawn / Nubis). `atmos_cloudnoise.comp` builds two
tileable noise volumes once, on the first cloudy frame: 128^3 RGBA8 (r Perlin-Worley, gba Worley fbm at 4, 8, 16
cells) and 32^3 (Worley fbm at 2, 4, 8 cells), 8.5 MB together. `atmos_cloud.glsl` is the cloud model the march and
the shadow map share: a weather map (two slices of the base volume's Worley cells, 48 km and 24 km, domain-warped, moved by the wind;
the coverage threshold is calibrated on the volume so `coverage` is about the share of the sky under cloud, with a soft ramp so the cover
thins out at the edges of large connected fields) gives each
column its cover and its height; a height gradient per type (cumulus: soft base, long rounded fall-off to the column's height);
the Perlin-Worley billows (7 km repeat, rising slowly) cut by the cover (Schneider's remap); the Worley erosion
(0.62 km, sheared by the wind, so near clouds billow at their edges) wispy at the base and billowy at the top.
`atmos_clouds.comp` marches it at half the render resolution (72 steps through the layer on the curved planet,
jittered by interleaved gradient noise each frame). Light: the sun at the cloud's own height (the atmosphere's
transmittance from there, on the sky's scale, so the tops keep a red sun after it has set for the eye and the planet's
shadow climbs the layer, softened by the disc and refraction); the `sky.moons` by night (their tint x `moon_brightness` x their `night` x
`moon_light`, on 18 x the night sky's zenith luminance, with a weaker forward lobe than the sun's so night clouds get no bright silver rim, rising over their first 6 degrees; 0 by day); a second sun; through twilight the horizon glow under the sun as a grazing light from
below (warm undersides, blue-grey tops in the planet's shadow). Per light a march toward it (six growing steps over
0.8 x the layer's thickness and one far step), Beer's law with a powder term (gone toward the light) and three octaves of multiple
scattering, a dual-lobe Henyey-Greenstein phase (0.8 forward, -0.25 back: the silver lining). The sky from the
sky-view table: its zenith on the tops, its horizon under the bases, each hidden by the cloud above (below) the point (two
and one short samples), so bases and folds are darker than the tops and a big cloud keeps its form. Optional cirrus: one textured
sheet above the layer, lit the same way, behind the cumulus. Far clouds take the horizon sky's colour (22 km e-folding) and their density thins out with the distance (gaussian, 30 km), so the layer dissolves into the haze toward the horizon instead of ending in a band; nothing is marched past 75 km. Temporal: last
frame's result for the same direction (15 % new), clamped to this frame's 3x3 neighbourhood (variance box), so a
time-lapse or a cut does not drag. The composite puts the sky, stars, moons and sun discs under the clouds (they dim
and tint them as they pass) only where nothing was drawn (terrain and buildings occlude them), leaf edges included.
The cloud shadow map (256^2, 12 km square around the eye, the base shape only) darkens the sunlit ground in the
composite (normal from the depth, the haze's sun shadow map for what the sun reaches), the far terrain, and the
haze's sun light (shafts through the gaps); by night it follows the moon key.

**Order.** rm-post's AO runs before the atmosphere when both are on: AO darkens the surface only, and the haze in
front softens it with depth like everything else (applied after, it darkened the haze in front of a shadowed spot).
Creatures are not in the haze's sun shadow map (their shadow columns drew dark ghosts over distant people). With
the procedural sky on, the listed sky rooms are also out of the rays' acceleration structure: reflections and GI
miss to the procedural sky. A `horizon` block that keeps the painted ground keeps the dome drawn; otherwise the
scene pass leaves the sky rooms out and the sky goes under what was drawn over it (the HDR alpha).

**Open.** The second sun lights the haze, clouds and far terrain; relit surfaces take it only with relight's `second_sun` (relight.md).
Wind-blown sand off the crests is lane vfx's particle streaks; the dust layer is the volumetric side.

## Water (`"water"`)

Our own water surface in place of retail's water and surf planes: [water.md](water.md). It is drawn into the haze
depth, so the open sea is hazed by its distance and never replaced by the sky.

## Open

- The path tracer keeps retail's sun direction (`VulkanPathTracer.cpp` kSun*): it should read
  `Scene::sunPosition`. Its sun colour and ambient follow the file already (it reads `Scene::diffuse` and
  `Scene::ambient`).
- The haze ignores the extra lights' shadows.
- AO (rm-post) runs after the composite, so it darkens the haze in front of occluded corners a little.
