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
  "translucency": 0.6, "sheen": 0.05,
  "grass": {"enabled": true, "density": 3, "distance": 250, "near": 25, "height": 1, "ground_blend": 0.5,
            "root_ao": 0.3},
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
| `sheen` | 0.05 | soft specular sheen on leaves (relight path); grass blades have none |
| `grass.enabled` | true | the dense grass (needs the area's own grass, ARE Grass_*) |
| `grass.density` | 3 | blades per retail blade, 1 .. 8 (at most 900 000 blades in all) |
| `grass.distance` | 250 | metres the grass reaches, 10 .. 400 (retail: 30); every blade shrinks over the last 15 % |
| `grass.near` | 25 | metres of full density; past it the distance LOD keeps fewer, wider blades (below) |
| `grass.height` | 1 | scales the blade height |
| `grass.ground_blend`, `root_ao` | 0.5, 0.3 | the ground colour toward the root (share of the height), occlusion at the root |
| `grass.cover`, `cover_height` | 0, 0.3 | short ground-cover blades per retail blade (0 .. 6; the 900 000 cap takes them last), spread up to 1.8 retail spacings (2.2 m), at that share of the blade height; a 7 m / 2.5 m value noise sets the tall blades' height and thins their extra copies, so the meadow is one carpet with no clump rhythm (danm14aa: density 2, cover 5, cover_height 0.75) |
| `grass.flowers`, `flower_hue` | 0, 270 | share of blades (0 .. 0.5) whose top third carries floret spikes in that hue (270: lavender, Dantooine); the texture's own pink-purple florets take the hue too. Near blades whose texture is magnified get a smoothed cutout (`natureGrassAlpha`). |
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
about one retail spacing, with its texture quarter and lightmap uv, a turn from its random and 0.8 - 1.2 x height.
So the grass grows only where retail's does: the area's faces with a grass surface material, never paths, stone or
floors. The retail grass batches are emptied and their CPU sway (`stepGrassWind`) has nothing left to move. The new
batches (one per retail bin, 2.6 m) draw solid with an alpha cutout at 0.3 (depth, motion; low, so a magnified thin blade stays one stem), out to `distance`.

- **Distance LOD**: out to `near` every blade; past it only the share `near / d` of them, each widened by `d / near`
  (at most 3.5 times), so the far meadow stays covered with about the blade count of a 25 m disc times the log of
  the reach. A bin's blades are sorted by their random, so the CPU draws only the prefix its nearest point keeps
  (`VulkanScene::natureGrassIndices`) and skips bins outside the view frustum; the vertex shader
  (`natureGrassShape`) grows a blade from its root as it crosses its threshold and shrinks every blade over the
  last 15 % of `distance`: no ring, no edge.
- **Grounding**: a blade carries the ground normal (its normal's xy; z holds the corner's signed half width) and is
  drawn both ways round with back faces culled, so its normal never flips: it takes the ground's sun, shade and
  lightmap. Grass cards take no traced AO (lane alpha, `kKindNoAo`) and are not in the BLAS (no self shadows).
- A blade carries its height fraction, random and height in the tint attribute (drawn with no tint).

## Light (`nature_shade.glsl`)

- **Matte** (hook 3): a grass blade is fully rough with no specular at all (relight: `natureRough` and
  `gNatureSpecular` in relight.glsl under NATURE; the traced scene: no material reflection), since its ground normal
  seen at a grazing angle would shine; other foliage is at least roughness 0.9 (the material table's foliage class).
  The terrain under the grass takes the foliage class from its grass-named texture (roughness 0.9, lane blog).
- **Grass**: the ground's colour (the grass texture's mean, a little darker and greyer) toward the root up to
  `ground_blend` of the height, and a soft occlusion at the root (`root_ao`).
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
