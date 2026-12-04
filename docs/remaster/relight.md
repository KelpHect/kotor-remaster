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

Lightmapped and vertex-lit surfaces (rooms, creatures, doors, placeables; not the `_sky` rooms, unlit or effect
surfaces) take their light live, in linear light, then return to the scene target's 2.2 encoding:

- **Key light**: the sun by day, the moon by night (`kotor::SkyState::keyDirection`). Three cascades (2048², bounding
  spheres of the view's slices, texel-snapped), PCSS: a blocker search, then a 16-tap Poisson filter with hardware
  2x2 compares as wide as the penumbra the blocker distance gives (hard at contact, soft further away).
- **Sky / ground**: a hemisphere, the sky colour from above and the ground bounce from below, with a rough specular
  reflection of it. With `--rt-gi` the ray-traced bounce replaces its diffuse part wherever the GI pass traced the
  fragment's surface: the bounce of the sun, the sky, the lights and the emissive surfaces, with colour bleeding
  and occlusion (docs/remaster/raytracing.md "GI").
- **Lights**: the file's lights and the area's own (not ambient-only, radius up to `retail_light_radius`), the 32
  nearest the eye, a smooth window to the radius, spot cones. Unshadowed for now.
- **Material**: the texel as albedo, Lambert plus GGX (Smith height-correlated, Schlick). Roughness / metalness come
  from `VulkanScene::relightMaterial`: the material table's record (docs/remaster/materials.md) where it knows the
  surface; for its Default records the file's defaults, smoother where retail gave an environment map or bump specular.
  Packed into `motion.w` as `-(1 + roughness x 255 + 256 x metalness x 255)`; a value >= 0 is the texture index (the
  batch drawn as the remaster draws it).
- **Lightmap**: kept only as an occlusion / detail term, `mix(1, lightmap luminance x 1.4, lightmap_ao)` on the
  hemisphere.
- Retail's stencil shadows are not drawn in a relit pass (the key light casts real ones).

## The file

`"relight"` (every key optional):

| key | default | |
|---|---|---|
| `lightmap_ao` | 0.25 | share of the lightmap kept as occlusion, 0..1 |
| `sun_intensity`, `sky_intensity` | 1 | scale the key light, the hemisphere |
| `sky_colour`, `ground_colour` | time of day | replace the hue at the time of day's brightness |
| `retail_lights`, `retail_light_radius` | 1, 20 m | the area's own lights: scale, largest radius taken |
| `roughness`, `metalness`, `specular` | 0.8, 0, 1 | material defaults, GGX scale |
| `shadow_distance` | 80 m | the cascades' reach |
| `shadow_softness` | 1 | scales the key light's size (penumbra width) |
| `creatures` | true | false keeps creatures, doors and placeables as the remaster draws them |

`"time_of_day"`: `hours` (local solar time), `latitude`, `north_azimuth` (where north lies on the area's compass:
0 = +Y, 90 = +X), `day_of_year` (172), `moon_colour`, `moon_intensity`. With it the file may not give
`sun.azimuth` / `elevation`. Solar model: declination from the day, hour angle 15° an hour; the moon follows the sun's
path half a day later. The sun's colour comes from the air mass (gold, then red, near the horizon) and fades out just
below it; the moon (cool, dim) takes over as the key light below -2°. Lights in `lights[]` with `"on_at_night": true`
follow the dusk (`SkyState::night`).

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
