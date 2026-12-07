# Remaster: effects (lane vfx) — heat haze and modern particles

Code: `engine/src/kotor/ParticleVfx.{h,cpp}` (settings, emitter classification, per-frame lights / haze volumes / heat
sources, ambient effects), `engine/src/render/VulkanHeatHaze.{h,cpp}` (heat haze pass),
`engine/src/render/VulkanParticleVfx.{h,cpp}` (set 5 of the particle shader), glue in `VulkanScene.cpp`
(`enableParticleVfx`, the particle draw), `VulkanBackend.cpp`, `VulkanRemaster.cpp` (fire lights),
`VulkanAtmosphere.cpp` + `atmos_march.comp` (haze volumes). Shaders: `heat_haze.frag`, `vfx_particle.frag`.

## The rule

Remaster only, opt-in per scene through the scene light file (`--remaster-scene-light`, `atmosphere.md`). Classic
never reads the file, so nothing here runs: no pipeline, image or draw changes. Retail's emitters keep their data,
spawn rules and timing (`Particles.cpp`); only the way the remaster frame draws them changes. The one data change
is in the particle vertices: sprites carry their corner (`normal.xy`) and seed / life (`uv1`), which retail's
unlit sprite draw never reads.

## Scene file keys

```json
"heat_haze": {"strength": 1.6, "height": 3, "distance": 60, "speed": 1, "near": 8,
              "base_height": 33, "fires": true,
              "sources": [{"position": [x, y, z], "radius": 1.5, "height": 3, "strength": 1}]},
"particles": {"soft": 0.6, "lit": 1, "backlight": 1, "sun": 1, "emissive": 1.6, "motion": 1, "spark_blur": 0.033,
              "lights": true, "light_intensity": 1, "light_radius": 4, "volumetric": 1,
              "ambient": [{"type": "streaks", "density": 1, "colour": [r, g, b], "size": 0.09, "radius": 35,
                           "height": [0.05, 1.1], "speed": 1, "opacity": 1, "wind": [x, y, 0], "night": -1,
                           "base_height": 33}]}
```

| key | meaning |
|---|---|
| `heat_haze.strength` | largest shift in pixels at 1080p |
| `heat_haze.height` | metres of hot air above `base_height`; the shimmer fades over it |
| `heat_haze.distance` | metres of low path through the layer for full strength (strongest toward the horizon) |
| `heat_haze.speed`, `near` | how fast the air boils; no shimmer nearer the eye than `near` m |
| `heat_haze.base_height` | ground z; default the volumetrics' base height, else the entry point |
| `heat_haze.fires`, `sources` | fire emitters (with `particles`) and listed points distort the air above them |
| `particles.soft` | metres of depth fade where a sprite meets geometry (0 = retail's hard edge) |
| `particles.lit`, `backlight`, `sun` | smoke and dust shaded by the sun (share; default 1 with a time of day or a file sun, else 0), sky, ambient and the 8 nearest lights; back light through thin edges |
| `particles.emissive` | HDR gain on fire, sparks and glows (into the bloom) |
| `particles.motion` | curl-noise billowing of smoke inside its flipbook cell |
| `particles.spark_blur` | seconds of shutter: camera-facing spark sprites become streaks along their motion across the view, head at the particle (default 1/30; 0 = round sprites as retail) |
| `particles.lights`, `light_intensity`, `light_radius` | fire and spark emitters become short-range flickering lights |
| `particles.volumetric` | large smoke / steam emitters add density to the volumetric haze |
| `particles.ambient[]` | `motes`, `streaks` (blowing sand / floor dust), `embers` (from fire emitters), `fireflies` (night insects, fade in from `night`), `devils` (dust devils), `spores` (see below). None is on unless listed: no scene gets fireflies or spores by default |

### Spores (`"type": "spores"`)

Sparse, soft specks (spores, pollen, dust) drifting slowly on lazy loops in a box around the eye (default radius 14 m,
height 0.3-7 m above the floor, 160 x `density`, 0.035 m), additive and **dark unless lit**: the key light (sun, or
the moon at night) reaches them through the relight shadow cascades (one tap; set 5 binding 2 of the particle shader,
bound on relit frames) and glints forward-scattered, so they show in the light shafts and moonlit gaps and vanish in
shade; the nearest lamps (the particle light list) light them too. Without relight they take the key light unshadowed;
past the shadows' reach they stay dark. Keep it subtle. Under a moon the key light is dim: at `density` 0.5 and
`opacity` 1 they barely show; Kashyyyk at 23:00 (scenes/kas_m23aa) needed about `density` 1-2, `size` 0.05-0.06,
`opacity` 2-3 to read near the lanterns and in the moonlit gaps (gpu-tests/vfx/k2). Example:
`{"type": "spores", "density": 1.5, "size": 0.05, "opacity": 2, "colour": [0.9, 1.0, 0.85], "speed": 0.6}`.

## Heat haze

`VulkanHeatHaze`: after the atmosphere composite, before rm-post (AO, bloom, tone map) and the upscaler. The HDR
scene is copied, then drawn back through an animated two-octave gradient-noise shift. Strength = 1 - exp(-path /
distance), the path being the view ray's length through the exponential hot layer (analytic), faded in past `near`.
The sky is never moved; a sample landing on a nearer surface is refused (no foreground smear). Heat sources add a
faster, finer shimmer near the closest approach of the view ray to each hot column. The pass writes FSR's reactive
mask (blend MAX) so FSR keeps the shimmer.

## Particles

Retail's sprite batches draw on `vfx_particle.frag` pipelines (sets 0-4 as the remaster pipelines, set 5 =
`VulkanParticleVfx`: the scene depth and a frame block). The backend ends the scene pass before them, makes the depth
read-only (attachment and sampled), and resumes after; chunk pieces (solid, depth writing) draw before as before.
Kinds come from the texture name and blend (`particleLook`): smoke (lit, billowing, haze volume), fire (emissive,
light, heat, billowing), spark (emissive, light, motion streak), glow (emissive), other (soft only).

Spark streaks (`stretchSparks`, after `buildParticleMesh`): each camera-facing spark quad is rebuilt along the part of
its velocity across the view, from the particle back over `spark_blur` seconds (at most 12 sprite radii); the alpha
falls by the square root of the length gain. Retail's own `motion_blur` / `aligned_to_particle_dir` quads (already
long along the motion) and slow sparks (streak under a quarter radius) are left alone. The motion vectors keep the
particle's velocity.

Fire lights: `gatherParticleVfx` → `VulkanRemaster::prepare` appends them to the frame lights and `lights[]` like
the saber blades (RT shadows, GI, the path tracer), the particle shader's light list, and the haze's light list.

**FSR masks — one place.** The reactive mask is the frame's `reactive` target (rm-frame, `frame.md`): scene.frag
`writeRemasterTargets` writes it for every blended surface; `vfx_particle.frag` writes the same formula, and the heat
haze adds its own share with MAX. There is still no separate transparency-and-composition mask (lane alpha).

## Open

- Motes are not shadowed (the particle shader has no sun shadow map); they sparkle by the sun's forward phase.
- Sprites that spin (retail `particleRot`) still spin; the billow breaks up the flat rotating card.
- The RT emissive pass (lane emissive) does not see particles; they light through the light list.
- Ambient effects follow the walkable floor under them (a coarse grid of the walkmesh, up to four stacked floors, none above the eye); off the walkmesh or with a fixed `base_height` they use that plane.
