# Remaster: relight mode and time of day (lane relight)

Code: `engine/src/kotor/Relight.{h,cpp}` (the solar model, the sky state, the shared sun),
`engine/src/render/VulkanRelight.{h,cpp}` (the shadow cascades and the frame block), shaders `engine/shaders/relight.glsl`
(included by `scene.frag` as `scene_relight.frag`) and `relight_shadow.*`. Built on the scene light file of
[atmosphere.md](atmosphere.md).

## The rule

Remaster only, Vulkan only, and only for a scene light file with a `"relight"` block. Classic never reads the file;
`scene.frag.spv` and `scene_rm.frag.spv` are byte-identical (the relight code is behind `RELIGHT`). Without the block
the remaster frame records nothing new and draws with its own pipelines.

## What it does

Lightmapped and vertex-lit surfaces (rooms, creatures, doors, placeables; not the `_sky` rooms, a scene file's
listed `sky.rooms`, sky-class surfaces, unlit or effect surfaces) take their light live, in linear light, then return to the scene target's 2.2 encoding:

- **Key light**: the sun by day, the moon by night (`kotor::SkyState::keyDirection`). Three cascades (2048², bounding
  spheres of the view's slices, texel-snapped), PCSS: a blocker search, then a 16-tap Poisson filter with hardware
  2x2 compares as wide as the penumbra the blocker distance gives (hard at contact, soft further away).
- **Sky / ground**: a hemisphere, the sky colour from above and the ground bounce from below, with a rough specular
  reflection of it. With `--rt-gi` the ray-traced bounce replaces its diffuse part wherever the GI pass traced the
  fragment's surface: the bounce of the sun, the sky, the lights and the emissive surfaces, with colour bleeding
  and occlusion (docs/remaster/raytracing.md "GI").
- **Lights**: the file's lights and the area's own (not ambient-only, radius up to `retail_light_radius`), the 32
  nearest the eye, a smooth window to the radius, spot cones. Unshadowed for now. The area's own lights are small spheres (source size 0.25 x their
  radius, `lightSpot.w`): a soft near field `d^2 / (d^2 + size^2)` and a GGX lobe widened by `size / 2d` (Karis'
  sphere-light normalisation), in relight.glsl and rt_gi.comp. As points, tar_m02aa's white ceiling lights (radius 4,
  just under metal panels at roughness 0.25) made blown white specular spots. The file's lights stay points.
- **Material**: the texel as albedo, Lambert plus GGX (Smith height-correlated, Schlick). Roughness / metalness come
  from `VulkanScene::relightMaterial`: the material table's record (docs/remaster/materials.md) where it knows the
  surface; for its Default records rough dielectrics: roughness at least 0.8 (the file's `roughness` may only raise it),
  metalness 0, 0.55 where retail gave an environment map, 0.6 for bump specular. Before lane blacks the file's defaults
  applied as they were, and glossy ones (end_m01ab: 0.2, metalness 0.7) shone on every unknown rock, sand and bark.
  Packed into `motion.w` as `-(1 + roughness x 255 + 256 x metalness x 255)`; a value >= 0 is the texture index (the
  batch drawn as the remaster draws it).
- **Lightmap**: kept only as an occlusion / detail term, `mix(1, lightmap luminance x 1.4, lightmap_ao)` on the
  hemisphere and on the ray-traced bounce that replaces it (one denoised GI ray per pixel cannot see a crevice, a
  corner or the space under a ledge; the lightmap baked them at texel scale). Interiors lit by their own lights want
  `lightmap_ao` 1: the baked shadows of retail's lights then shape the bounce, and the dark stretches between the
  lamps stay dark.
- **Env mask**: on a texture retail env-maps (`envmaptexture`, the env map at 1 - texel alpha), the metalness is
  scaled by 1 - texel alpha, and the roughness of the other texels raised to at least 0.7: only the texels retail made
  shiny are bare, smooth metal, not the paint, cloth, skin and decals around them.
- **Entities without a record** (creatures, doors, placeables the material table leaves Default) take roughness at
  least 0.8 and metalness 0, not the file's `roughness` / `metalness` (those are for the area's rooms).
- **Characters** (creatures, doors, placeables: relit batches outside the rooms, push `lightColours[3]` bit 31): the
  relight alone (a dim night hemisphere, falloff points, GI) left faces near black and armour grey, so they also take
  retail's object light (the area ambient and the three object lights, scene.vert's maths per fragment) as a fill:
  `retail x max(1 - lum(relit) / lum(retail), 0)` times the albedo, by luminance (a per-channel `max(retail - relit, 0)`
  took the lamps' red from the relight and the moon's blue-green from Classic: kas_m23aa's Wookiees read teal) (a floor: a figure never falls below Classic's level, and nothing is
  added where the relight reaches it; lane blacks, the old `max(retail - relit x 0.5, retail x 0.6)` lit suits and hair
  twice, grey and silvery); plus a rim, `(1 - n.v)^3 x 0.12` (was 0.45, a sheen on every grazing edge) times
  the surrounding light (the traced bounce, else the hemisphere, plus the retail fill) (`scene.frag`
  `relightObjectFill`). A relit object has no lightmap to tell how much sky it sees, so it takes `kObjectSky` (0.2)
  of the sky hemisphere and of the traced bounce: the whole sky (x3.5 on Kashyyyk at night, or the GI rays seeing it)
  lit figures near white under a canopy whose floor stays dark, and their smooth shading read as a sheen.
  The retail fill is Classic's level on screen, so it is divided by the scene file's exposure (`2^-exposure`, in
  `rl.cascadeTexel.w`): the exposure that lifts the relit rooms doubled it on creatures (kas_m23aa at +1 stop:
  Wookiees twice Classic's brightness, their grey-olive fur under the moon's blue fill read teal).
  The rim's surrounding light takes the same `kObjectSky` share, and a face turned away (a fur or hair card seen from
  behind) is not grazing (`|n.v|`). Relit objects are never thin cards: a Wookiee's fur (`n_wookiem*`, mean alpha
  0.87) is a cutout on a closed body, lit one-sided as retail does. `KOTOR_RELIGHT_DEBUG=relit` shows the relight
  alone on objects, `fill` the object fill alone.
- **Retail env map** on a relit fragment: only on room textures the material table calls metal (weight = the record's
  metalness, at 1 - texel alpha); never on relit objects, whose env-masked texels take the relight's own specular.
  Retail's cube map on top of the relight doubled the specular and made cm_specmap heads, cm_baremetal suits
  (pfbd01) and armour plates plastic or chrome.
- Retail's stencil shadows are not drawn in a relit pass (the key light casts real ones).
- Translucent washes cast no shadow and stop no ray (`kotor::translucentWashTextures`): a texture whose batches are all
  alpha blended, show what is behind them, have no cutout test and lie flat (at most a fifth of the area steeper than
  45 degrees). Retail paints such layers over the ground (unk_m41aa `lun_sand02`, about 11 cm above the beach): as matter
  they shadowed the sand under them and the AO rays outlined their edge in black. The log lists them
  (`Remaster washes (no shadow, no ray): ...`).
- **Thin cards** (leaves, grass blades, fences, grates: an alpha-tested or blended batch whose texture's mean alpha,
  its smallest mip, is below 0.9; not environment mapped; `shaders/thin_card.glsl`): lit from both faces, the light
  on the far face passing through at 0.6 (key light, lights, the hemisphere), with a fifth of the specular. The
  G-buffer gives them no traced AO (`kKindNoAo`, as grass): a bush's cards hide each other's hemisphere. Before, the
  one-sided light and the AO left kas_m23aa's bushes (lka_tree05, lka_leaf03) black at night, and the sky's
  specular on the few cards facing it read as cyan speckles.

## The file

`"relight"` (every key optional):

| key | default | |
|---|---|---|
| `lightmap_ao` | 0.25 | share of the lightmap kept as occlusion, 0..1 |
| `sun_intensity`, `sky_intensity` | 1 | scale the key light, the hemisphere |
| `sky_colour`, `ground_colour` | time of day | replace the hue at the time of day's brightness |
| `sun_colour` | time of day | lane worlds: replaces the sun's hue at its brightness (the moon keeps its own): retail tints sand and stone through a coloured sun |
| `lightmap_tint` | 0 | lane worlds: share of the lightmap's chroma kept on the albedo (atmosphere.md "Worlds") |
| `retail_lights`, `retail_light_radius` | 1, 20 m | the area's own lights: scale, largest radius taken |
| `roughness`, `metalness`, `specular` | 0.8, 0, 1 | material defaults (roughness only raises the 0.8 floor; metalness is not used since lane blacks), GGX scale |
| `shadow_distance` | 80 m | the cascades' reach |
| `shadow_softness` | 1 | scales the key light's size (penumbra width) |
| `creatures` | true | false keeps creatures, doors and placeables as the remaster draws them (Classic light; relit ones get the "Characters" fill) |
| `second_sun` | 0 | lane worlds: the second disc of `sky.suns` (atmosphere.md "Worlds") as a second key light on relit surfaces, this share of the key sun, its hue relative to the first disc's. It has its own shadow map (the shadow array's fourth layer, one 2048² map over the first 90 m of the view, a fixed soft PCF); past it the key light's visibility stands in. By day only (not under a moon key). Tatooine: every figure casts two shadows |
| `sand` | none | lane worlds: `{"textures": [...], "retro": 0..2, "glint": 0..8, "glint_density": 0..4}`: the listed textures are wind-sorted sand. Their diffuse lobe is Oren-Nayar (sigma 0.5, a dusty rather than plastic Lambert falloff) times a back-scatter lobe `1 + retro x max(v.l, 0)^4` (brighter with the sun behind the eye), and sparse quartz-grain glints flash where a grain's random facet (within about 25 degrees of the normal) mirrors a key light into the eye: world-anchored cells never finer than the pixel's footprint (powers of two), close range only (full to 4 m, gone by 10 m: further out a lone glint read as a fleck of paint). The texture is marked by emitter slot 255 in the relit material word (`VulkanScene::kRelightSandSlot`) |

`"time_of_day"`: `hours` (local solar time), `latitude`, `north_azimuth` (where north lies on the area's compass:
0 = +Y, 90 = +X), `day_of_year` (172), `day_hours` (24: the planet's day in standard hours; the game's 24 hours are one
day, so the sun turns 15° a game hour whatever the planet's day, and the drift of a moon with a
`period_days`), `moon_colour`, `moon_intensity`. With it the file may not give
`sun.azimuth` / `elevation`. Solar model: declination from the day, hour angle 15° an hour; the moon follows the sun's
path half a day later. The sun's colour comes from the air mass (gold, then red, near the horizon) and fades out just
below it; the moon (cool, dim) takes over as the key light below -2°. Lights in `lights[]` with `"on_at_night": true`
follow the dusk (`SkyState::night`).

Lane worlds, both optional (a file without them keeps its day look all night):
- `"moon_key": "sky"` takes the moon key light from the brightest (`night`) disc of `sky.moons`, the moon the player
  sees, instead of the lunar path (`"path"`, the default). That disc turns with the time of day (`moonDirectionAt`,
  atmosphere.md "Sky"), so the moonlight comes from wherever the visible moon stands.
- `"night": {...}` is the look at full night, blended in by `SkyState::night`: `exposure` (stops added, 0), `saturation`
  (x the grade's, 1), `temperature` (added to the grade's, 0), `contrast` (x the grade's, 1), `fill` (x the sky / ground
  hemisphere under the moon key, 1), `sky_gain` (cap on the procedural sky's night adaptation gain, 2.5 = none),
  `haze` (x the haze's key light, 1: a low moon in front of the camera otherwise lays a fog band on the view),
  `objects` (true: with `"creatures": false` the creatures, doors and placeables are relit once `SkyState::night` > 0
  instead of keeping Classic's object light, which is the area's daytime level: danm14aa's speeders and people read
  fullbright over a moonlit meadow) and `object_floor` (Classic's object light as the relit objects' floor at full
  night, blended from 1 at dusk, `rl.gi.w`; 0 by default, so at night they take the moon, the fill and the lamps).
  The same factor scales the mesh self illumination of relit surfaces without an emitter slot (only meshes without
  a lightmap carry one): retail's stand-in for daylight kept danm14aa's tree leaves fullbright all night. Lamps,
  windows and screens glow through `emissive_textures` (emitter slots), which this does not touch.
  A relit object's glass (a Glass surface with an env map and its alpha as the env mask, such as the speeders'
  windscreens `plc_spdrwin01`; `VulkanScene::relitGlass`, bit 30 of the relit word) is not shaded as its texture: that
  is a pale painted reflection, and lit by the fill, the lamps and its emitter it read as a milky white slab. It is
  tinted glass instead (`relight.glsl relightGlass`): a Schlick Fresnel reflection of the night sky (brighter toward
  the horizon, the moon's aureole, the ground below), shaped by the painted streaks, a GGX glint of the key light,
  and only a dark tint of the light through it; its emitter adds a faint glow from inside. By day retail's env maths
  stays (it already reads tinted and glossy).

## Lamps

A light in `lights[]` switches with the time of day when it has `on_at` (or the older `on_at_night`). Its own
geometry (the bulb, the light panel, a window) glows with it, in the relit frame and in the ray-traced emissive
list, so a lamp never lights the ground while its bulb stays dark (`kotor::lampLevel`, `lampGlowFor`;
`VulkanScene::updateLampGlow`).

| key | default | |
|---|---|---|
| `on_at` | none | the sun elevation (degrees) below which the lamp is on; it goes off the same way at dawn |
| `on_at_night` | false | without `on_at`: follow `SkyState::night` (a smooth dusk) |
| `spread` | 0 | +- degrees, a fixed random offset per lamp: lamps come on one by one |
| `warmup` | `"ramp"` | how it comes on: `"ramp"` (smooth) or `"flicker"` (a fluorescent tube striking) |
| `warmup_span` | 0.75 | degrees of the sun's travel the warm-up takes |
| `flicker` | 0 | a steady flame flicker (lanterns, torches, braziers): the level wavers by up to +-flicker/2 around full, two slow sways plus a soft ~9 Hz jitter, each lamp out of step. Moves the light, its own glowing geometry and its haze glow together. 0.1-0.3 reads as a lantern; a lamp with `flicker` alone (no `on_at`) is always on |
| `flicker_speed` | 1 | x a candle's rate (0.5 a slow oil lamp, 2 a guttering torch) |
| `emissive_textures` | none | resrefs that glow with this lamp (windows, building interiors: an `intensity` 0 lamp only glows) |
| `emissive_radius` | 2 m | without a list: the material table's emitters (docs/remaster/materials.md "Emission") this near |
| `emissive_strength` | table, else 4 | linear glow at full on |
| `emissive_threshold` | table, else 0.3 | texel luminance where the glow starts |
| `emissive_chroma` | false | only saturated texels glow |

Deterministic: the level is a function of the sun's elevation (the hours) and the lamp's index in the file, never of
frame time; a time-lapse plays it the same every run. The flicker is a function of scene time (`Scene::clock`) and the
lamp's index, so recordings repeat it exactly (`kotor::lampFlicker`; `updateLampFlicker` sets the lamp's
`Scene::lights` colour once a frame for the haze and the binder). A glowing batch takes the brightest of its lamps; KotOR merges
a room's triangles of one texture into one batch, so lamps sharing a texture in one room switch together.

```json
{"lights": [{"position": [10, 20, 3], "colour": [1, 0.8, 0.6], "radius": 8, "relight": true,
             "on_at": 2, "spread": 1.5, "warmup": "flicker", "emissive_textures": ["lda_lamp01"]},
            {"position": [40, 12, 6], "intensity": 0, "on_at": -1, "spread": 3,
             "emissive_textures": ["lda_window02"], "emissive_strength": 3}]}
```

### Lamp sources

A lamp on a model whose texture has no lamp of its own (one hull texture for the whole vehicle) lit the ground from
nowhere: nothing on the model glowed where it sat. `"source"` gives a light a visible source, drawn by the atmosphere
composite (`atmos_composite.frag lampSources`, before the bloom and the tone map) at the lamp's switched level
(`lampLevel`, the same `on_at` / warm-up / flicker), so it comes on with the lamp at dusk and is gone by day:

- the lens: an HDR emitter, a rounded rectangle `size` metres on the plane facing the spot's `direction`, `offset`
  metres in front of the position (out of its housing), depth-tested against the scene; a point light's lens is a disc
  facing the eye. Its radiance is the light's colour x `luminance`, hotter at the centre; the bloom spreads it.
- a glare: a tight core and a wide faint halo around it, `glare_size` degrees across, hidden as the source passes behind
  something (five depth taps around its pixel);
- a streak (`streak` > 0): a thin horizontal anamorphic line a little cooler than the lamp, `streak_length` of the screen
  width either side.

A spot's glare and streak are full looking down the beam and fade past `facing` degrees off it (default: the cone + 25)
to `side` (squared for the glare: a headlight seen from the side barely flares); its lens keeps `side` of its radiance
seen from the side. `"haze"` on any light scales its strength in the haze only, so the beam that starts at the lens
can read in the night air without brightening the pool on the ground. The nearest 16 sources are drawn. A light with
`intensity` 0 no longer takes one of the haze's 16 light slots.

| key | default | |
|---|---|---|
| `source.size` | [0.1, 0.1] | lens width, height (m) |
| `source.luminance` | 20 | the lens's linear radiance at full on, x the light's colour |
| `source.glare` | 1 | the glare's strength (x the lens radiance at its centre) |
| `source.glare_size` | 1 | degrees: the glare's half width at half strength |
| `source.streak` | 0 | the streak's strength (0 = none) |
| `source.streak_length` | 0.2 | its reach either side, a share of the screen width |
| `source.facing` | cone + 25 | degrees off the beam where the glare is gone |
| `source.side` | 0.15 | the level seen from the side |
| `source.offset` | 0.02 | metres along the direction |
| `haze` | 1 | x the light's strength in the haze only |

```json
{"type": "spot", "position": [171.227, 149.166, 2.635], "direction": [0.38, -0.917, -0.119], "cone": 20,
 "colour": [0.88, 0.94, 1], "radius": 26, "intensity": 8, "haze": 1.6, "on_at": -2.6,
 "source": {"size": [0.2, 0.065], "luminance": 60, "glare": 0.7, "glare_size": 0.35, "streak": 0.6, "streak_length": 0.12}}
```

Relit frames glow through the relight block's 128 emitter slots (`motion.w` carries the slot); the remaster frame
without relight keeps the material table's static emission.

## The shared sun

`kotor::setTimeOfDay(scene, hours)` moves the sky and writes `Scene::sunPosition` (the key light's direction at
retail's distance), `Scene::diffuse` (its colour) and `Scene::ambient`, and the lamps' colours in `Scene::lights`.
Every pass reads the sun through `kotor::sunDirection(scene)`; the haze, the objects' binder and the path tracer read
`Scene::diffuse` / `Scene::ambient` already.

## Input script

`time <hours>` sets the time of day; `timelapse <start> <end> <seconds>` sweeps it over that much script time
(end may pass 24), alongside the later steps.

## Debug

`KOTOR_RELIGHT_DEBUG=shadow|cascades|light`, `KOTOR_RELIGHT_SHADOW_SIZE=<texels>`.
