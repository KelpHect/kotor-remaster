# Remaster: vegetation (lane nature)

Code: `engine/src/kotor/Nature.{h,cpp}` (the file's block, the dense grass), `VulkanScene` (`setNatureCapable`,
`natureKey`, `writeNatureTextures`, the frame block), shaders `engine/shaders/nature_wind.glsl` (wind, in
`scene_nature.vert`), `nature_shade.glsl` (light terms), `nature_frame.glsl` (the frame block's fields).

## The rule

Remaster only, Vulkan only, and only for a scene light file (atmosphere.md) with a `"nature"` block. Classic never
reads the file; `scene.vert.spv`, `scene.frag.spv`, `scene_rm.*.spv`, `scene_relight.frag.spv` and the traced scene
build are byte-identical (everything is behind `NATURE`, in new modules). With a scene light file or folder given,
the remaster scene pipelines take the `NATURE` builds (`scene_nature.vert`, `scene_rm_nature.frag`,
`scene_relight_nature.frag`, `rt/scene_rt.frag` RM_TRACED + NATURE); a module whose file has no block draws every
batch with nature key 0, which is the same image.

## The file

```json
"nature": {
  "wind": {"azimuth": 45, "strength": 0.8, "gustiness": 0.7, "gust_speed": 6,
           "trunk": 1, "branch": 1, "leaf": 1, "grass": 1},
  "translucency": 0.6, "sheen": 0.25,
  "grass": {"enabled": true, "density": 3, "distance": 60, "height": 1, "ground_blend": 0.5, "root_ao": 0.5},
  "textures": {"lka_tree05": {"sway": "none"}, "lun_palm01": {"sway": "rooted", "flex": 2}}
}
```

| key | default | |
|---|---|---|
| `wind.azimuth` | 45 | degrees on the area's compass (0 = +Y, 90 = +X), where the wind blows to. Retail's grass wind is (1, 1, 0) |
| `wind.strength` | the area's WindPower | 0 calm .. 1 fresh breeze .. 2 gale. Without it: 0.35 + 0.35 x ARE WindPower (0, 1, 2) |
| `wind.gustiness` | 0.6 | 0 a steady push .. 1 strong gusts |
| `wind.gust_speed` | 6 | m/s a gust front travels downwind |
| `wind.trunk`, `branch`, `leaf`, `grass` | 1 | amplitude scales of the four layers |
| `translucency` | 0.6 | sun through back-lit leaves and blades |
| `sheen` | 0.25 | soft specular sheen on leaves (relight path) |
| `grass.enabled` | true | the dense grass (needs the area's own grass, ARE Grass_*) |
| `grass.density` | 3 | blades per retail blade, 1 .. 8 (at most 900 000 blades in all) |
| `grass.distance` | 60 | metres the grass reaches (retail: 30); it thins and shrinks from 55 % of it |
| `grass.height` | 1 | scales the blade height |
| `grass.ground_blend`, `root_ao` | 0.5, 0.5 | the ground colour toward the root (share of the height), occlusion at the root |
| `textures` | | per texture (resref): `sway` rooted, hanging or none; `flex` 0..4 (amplitude: x0.5, x1, x1.6, x2.4) |

The log says what runs: `scene light: nature: wind azimuth .. strength .., grass <n> blades out to <m> m` and
`remaster nature: <n> foliage textures sway: <name>=<class> ...`.

## What sways

A texture sways when the file names it, or when the material table (materials.md) calls it foliage from its name
or the override file (never from the walkmesh: that is the ground under it), and its batch is a cut-out or blended
card (a solid surface with a leafy name is ground or a trunk), and its batch is not shaped like ground: an
automatic pick whose area mostly faces up (normal z > 0.8) and that spreads over 4 m and four times wider than it
rises never moves (danm14aa's grass floor, user report 4 Dec: checked with a frame difference, the ground shows no
motion). Names with vine, ivy, hang, liana, creep, moss hang
from their top; the rest stand on their lowest point. Palm and frond names are supple (x1.6), grass, fern, weed
and flower names x1.6 too.

Swaying foliage that retail blends (canopies, drawn blended with depth writes) draws solid with an alpha cutout at
0.4 instead, so it writes depth and the motion vectors of its sway: a blended surface writes neither, and FSR
would smear it.

## Wind (`nature_wind.glsl`)

The draw's first instance is its nature key (every scene draw is one instance): the class, the batch's lowest z and
height (model space, from `uploadMesh`), and the flex. The vertex moves in world space by:

- **Trunk**: a lean downwind with the gust and a slow swing at the plant's own rate (taller swings slower,
  0.22 + 0.8 / sqrt(h + 1) Hz), 1.2 % of the batch height x strength at the top, weighted by the height fraction
  squared; plants a few metres apart swing out of step. Hanging plants swing from their top, also across the wind.
- **Branch**: a flutter across and along the wind (1 - 1.6 Hz), 3.5 cm x strength, each patch of the plant in its
  own phase, weighted 0.3 + 0.7 x height fraction.
- **Leaf**: a fast jitter (3.5 - 6.5 Hz) along the normal, 1.2 cm x strength x gust.
- **Gust**: waves rolling downwind at `gust_speed` over a patchy field that drifts with the wind.
- **Grass**: the tip leans downwind with the gust plus its own flutter, and drops so the blade keeps its length.

Everything is a function of the scene clock (`Scene::clock`), so a `--record-fps` recording is the same on every
run. The previous position uses the last frame's clock, so the motion vectors hold the sway (FSR Native AA keeps
the leaves sharp); a camera cut gives no sway motion.

## Grass (`kotor::buildNatureGrass`)

Retail's own blades (Material.cpp `addGrass`: CAurTriangleBin, the ARE's Grass_TexName, Grass_Density,
Grass_QuadSize, Grass_Prob_*) stay and each gains `density - 1` neighbours scattered on its ground plane within
about one retail spacing, with its texture quarter and lightmap uv, a random turn and 0.8 - 1.2 x height. The
retail grass batches are emptied and their CPU sway (`stepGrassWind`) has nothing left to move. The new batches
draw solid with an alpha cutout at 0.45 (depth, motion), out to `distance`; past 55 % of it blades thin out by
their random and shrink to their roots, so the field has no edge. A blade carries its height fraction, random and
height in the tint attribute (drawn with no tint).

## Light (`nature_shade.glsl`)

- **Grass**: the ground's colour (the grass texture's mean, darker and greyer) toward the root up to
  `ground_blend` of the height, and occlusion at the root (`root_ao`).
- **Relight path** (hook in `scene.frag` RELIGHT, `natureRelight`): the key light through the leaf, shadowed on
  the side it enters (`relightShadowAt`), some through any lit leaf seen from its dark side and most when looking
  toward the sun; a soft sheen (a wide highlight and a little grazing fuzz) on the lit side of leaves.
- **Classic-style paths** (remaster without relight, the ray traced scene): the same transmission from
  `kotor::sunDirection` and `Scene::diffuse`, scaled by the baked light at the pixel (retail's lightmaps hold the
  sun's shadows).

Hooks for lane gi (owner of `scene_relight.frag`): three `#ifdef NATURE` lines in `scene.frag` (the grass texel
after the alpha test, `natureRelight` added to the relit radiance, `natureTranslucency` in the Classic light), two in
`rt/scene_rt.frag`.

## Ray tracing and shadows

The G-buffer and the traced scene draw the swayed foliage, but the acceleration structures keep the area's static
mesh (one BLAS, `PREFER_FAST_TRACE`): ray-traced shadows and the relight / haze shadow maps of swaying foliage stay
static (centimetres off the moving leaves). See "Open".

## Open

- Refit for animated foliage: the foliage batches would leave the area BLAS for their own (`ALLOW_UPDATE`),
  rewritten each frame by a compute pass running `natureSway`, then refit; and the relight cascades and the haze
  shadow map would take the same vertex shader. Not done.
