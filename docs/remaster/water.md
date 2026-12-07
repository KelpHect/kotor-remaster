# Remaster: water (lane water)

Code: `engine/src/kotor/Water.{h,cpp}` (the file's block, the hidden textures, the bodies and their masks),
`engine/src/render/VulkanWater.{h,cpp}` (the passes), shader `engine/shaders/water.frag` (four builds), glue in
`VulkanScene` (hiding, hooks), `VulkanAtmosphere` (the haze depth) and `VulkanBackend::prepareWater`.

## The rule

Remaster only, Vulkan only, and only for a scene light file ([atmosphere.md](atmosphere.md)) with a `"water"` block.
Classic never reads the file; no Classic shader or pipeline changes. Without the block the remaster frame records
nothing new (the scene pass is not split, no water pipeline is built).

## What it replaces

Retail draws its sea and lagoons as flat planes with an environment map at `wateralpha` (the material table's Water
class, docs/remaster/materials.md), and its surf as animated additive sprite planes (`lun_waves`, `lun_droplets` on
the Unknown World beach) that turn with the camera. With the block, `VulkanScene` leaves out of every pass (scene,
G-buffer, mirror layer, acceleration structures, the sun and haze depth maps, the emissive light list) the textures
the material table classes as Water and the names the file lists, and the water is drawn instead:

- **Bodies.** The hidden Water-class room triangles that lie flat, grouped by height (within 0.75 m), largest first,
  at most four, plus the file's own bodies (a rectangle, or `"infinite": true` for the open sea to the horizon). Each
  automatic body has a 256x256 top-down mask of its triangles grown by `margin` metres, so the water runs under the
  shore and the scene depth makes the shoreline.
- **Surface.** `water.frag` intersects the view ray with each body's wave field (16 march steps through the wave slab,
  5 bisections): a sum of 8 Gerstner waves around the wind (deep-water dispersion, the shorter ones turned further
  from the wind and faded out once they are a few pixels long), plus two layers of drifting ripple noise for the fine
  normal. Everything moves with the scene clock (`Scene::clock`), so a `--record-fps` fixed-step recording is
  deterministic. Nothing is downloaded.

## The passes

1. **G-buffer and mirror layer** (with `--rt-shadows` or `--rt-reflections`): after the scene's own surfaces, the
   water writes its depth and, in gbuffer.frag RM_TRACED's layout, the wave normal (`gShade`, flags 8 + 4: an
   environment-mapped surface) and the geometric normal with the Water material (`gGeometry.w` = 1 + the material
   record of the hidden Water texture + texel alpha / 2, the layout lane reflmat reads). `gNormal.w` 0.25 and no
   cover keep AO and GI off it. `rt_reflections.comp` then traces the water's mirror ray from compute, against
   the palms, the Ebon Hawk and the sky domes. No graphics stage runs a ray query.
2. **Scene pass**, between the blended and the additive surfaces (`VulkanScene::draw` splits the pass for it):
   the scene so far is copied, the depth turns read-only, and the water is shaded over it:
   - **refraction**: the refracted ray's point 4 m down (or at the floor) projected to the screen, kept where that
     sample is still under the water, else straight through;
   - **absorption** and **turbidity** along that path (`absorption`, per metre: red first, so turquoise shallows and blue depths) and
     the in-scattered light (`shallow_colour` to `deep_colour` with depth, lit by the sun and the sky);
   - **reflection** by Fresnel (Schlick, F0 from the Water material record): the traced mirror ray where it hit,
     else the sky; without ray tracing, screen-space reflection (24 steps over 80 m), else the sky;
   - the **sky**: the atmosphere's sky-view table when the file has a `"sky"` block, else a gradient from the fog
     colour at the horizon to the relight sky colour, with the sun's glow;
   - the **sun glint** (GGX at `roughness`), **subsurface** light through crests toward the sun;
   - **foam**: along the shore and the contact line with walls and pillars, where the water is thinner than
     `shore_foam_width` (bands moving toward the shore,
     broken by noise), and on the sharpest crests (`crest_foam`);
   - a soft edge where the water thins out (by water depth, shifted by `shore_jitter`'s noise, so the waterline is
     organic and the ground the water left reads wet), and retail's fog;
   - thin sheets (the first 40 cm) reflect less: a few centimetres over sand read as wet ground, not a glass pane;
   - **the beach**: where the ground rises just above the rest level (flat ground, inside the body), the swash runs
     up it in slow staggered surges (`swash`) and the sand stays darker up to `wet_sand`.
   Where the ground lies above the rest level the water ends, in every build (a crest never laps over the sand).
   Then the water's depth goes into the scene depth (a depth-only draw), so the haze, AO, depth of field and FSR see
   the surface. Motion vectors: the water point as a still plane (camera motion only); the reactive mask 0.35 on the
   water, so FSR trusts its history less where the waves move on that plane.
3. **Haze depth**: the water is drawn into the atmosphere's own depth too, so the open sea is matter (hazed by its
   distance) and not replaced by the sky.

Everything is before FSR (native AA or upscaling), on the HDR target, in the scene's gamma-encoded space (the water
works in linear light inside the shader).

## Light

The key light is the shared one (`kotor::sunDirection`: the time of day's sun or moon), its colour `Scene::diffuse`
(which the time of day moves) times the relight `sun_intensity`; the sky colour is the relight sky (`SkyState`) with
the file's `sky_colour` hue. A `timelapse` moves the glint, the colours and the sky on the water.

## The path tracer

With `--pt` the water is drawn over the path-traced frame the same way (it refracts and reflects the path-traced
scene in screen space). The path tracer itself does not trace the water as a dielectric: the hidden retail water is
out of the acceleration structure and the analytic surface is not a triangle mesh. Open.

## The file

`"water"` (every key optional):

| key | default | |
|---|---|---|
| `enabled` | true | |
| `hide` | [] | more texture names to hide; a trailing `*` matches a prefix |
| `keep` | [] | names never hidden (a Water-class waterfall) |
| `hide_water_class` | true | hide what the material table classes as Water and mostly lies flat; a Water-class texture whose triangles mostly stand (steeper than 45 degrees: falls, fountain sheets, manm26ac `lma_waterfall`) stays drawn (`standingShare`) |
| `auto_bodies` | true | a body per height of the hidden Water-class surfaces |
| `bodies` | [] | `{"height": z, "min": [x, y], "max": [x, y]}` or `{"height": z, "infinite": true}`; optional `"waves"` 0..1 (default 1) |
| `calm_area` | 5000 m2 | an automatic body smaller than this is sheltered: it keeps area / calm_area of the waves (at least 5 %) and a third of the ripples, so pools and channels stay nearly still while the open sea keeps its swell |
| `shore_jitter` | 0.05 m | the waterline draws back from where the ground crosses the rest level by up to this much water depth (noise, slowly lapping), so it never follows the ground mesh's straight edges; the ground it leaves stays wet |
| `margin` | 4 m | how far an automatic body's mask grows past retail's mesh |
| `shallow_colour`, `deep_colour` | turquoise, deep blue | the in-scattered colour, thin to deep |
| `absorption` | [0.45, 0.09, 0.06] | per metre |
| `scattering`, `refraction`, `reflection`, `subsurface` | 1 | scales |
| `turbidity` | 0.6 /m | how fast the floor fades into the water's colour (on top of `absorption`) |
| `reflection_blur` | 1 | blurs the traced reflection along the ripples (0: a sharp mirror) |
| `roughness` | 0.03 | the sun glint's lobe |
| `wind_direction` | 270 | degrees on the area's compass the waves travel toward (0 = +Y, 90 = +X) |
| `wind_speed` | 5 m/s | narrows the spread of directions |
| `wave_height`, `wavelength` | 0.18 m, 9 m | the largest wave |
| `choppiness` | 0.7 | Gerstner steepness, 0..1 |
| `detail`, `detail_scale` | 1, 1 | ripple strength and size |
| `speed` | 1 | time scale |
| `foam`, `shore_foam_width`, `crest_foam` | 1, 1.2 m, 0.4 | |
| `swash` | 0 m | the run-up: a thin sheet with lace foam surging up the ground above the rest level |
| `wet_sand` | 0 m | the ground reads wet (darker) up to this height above the rest level |

## Debug

`KOTOR_WATER_SCAN=1` logs every room, room part, entity and particle batch with its texture, blend, UV motion and
height range, to find a module's surf and water. The log always says what is hidden (`Remaster water: hides ...`)
and the bodies (`Remaster water body: ...`).

## Scenes

- **unk_m41aa** (the beach): retail's lagoon `lun_water01` (19.50) is under a painted turquoise bed that rises above
  it, its open sea `lun_sea01` (19.70) is a second plane, and the surf is `lun_waves` / `lun_droplets` cards. The
  file hides all four and sets one infinite body at 19.86, so the water covers the painted bed and the sand makes the
  shoreline; swash 0.09 m, wet sand 0.3 m.
- **manm26ac** (Manaan, Ahto): the channels' `lma_water02` and the ocean `lma_ocean` are Water class (two automatic
  bodies); the `lma_waves02` spray cards under the waterfalls are hidden (the contact foam stands in). Deep blue-teal,
  turbidity 1.3 /m so the channel floor is gone within a metre or two.
