# Remaster surface materials

Lane `materials`. What each scene texture is (metal, water, glass, polished floor, stone, wood, fabric,
skin, foliage, emissive, sky) and the values a physically based lobe needs (roughness, metalness, F0),
without changing any texture image. The remaster frame only: Classic never reads the table, and the Classic
shaders (`scene.frag.spv`) are byte-identical.

Code: `engine/src/kotor/SurfaceMaterial.{h,cpp}` (classifier, overrides), `engine/shaders/surface_material.glsl`
(GPU record), `VulkanScene::createSurfaceTable / writeSurfaceTable` (upload), `VulkanRemaster` (`GeomRecord`).

## Retail sources

In order; the first that decides wins (`SurfaceSource` in the log).

| Source | What it gives | Where |
|---|---|---|
| TXI `envmaptexture` / `bumpyshinytexture` | The surface reflects. Retail 0046ff70 with combiner setup 0x13 of 0042e600: texture x light + env map x (1 - texture alpha); the output alpha is the vertex's (`Material.cpp makeMaterialBatch`, `scene.frag`). So the **env strength is 1 - texel alpha**, per texel (`kSurfEnvMasked`). The map's name: `CM_baremetal`, `gunmetal` = metal; `window` = glass | 338 shipped TPC TXIs name an env map, 210 of them `CM_baremetal` |
| TXI `wateralpha`, `proceduretype water` | Water. Retail 00470860: a bump-mapped surface under wateralpha draws only the env map, blended at wateralpha (`kSurfEnvOnly`, `envWeight` = wateralpha) | `lma_water03`: `wateralpha 0.3`, `bumpyshinytexture CM_MRPOOL`; `lun_noiseb`, `plc_water01b`: `proceduretype water` bump maps |
| TXI `blending additive` | Light added to the frame (0047af70: SRC_ALPHA / ONE): emissive | 119 shipped TXIs |
| MDL self-illumination | A trimesh's self-illumination at 0.5 or more (mean of the strongest channel) marks a light only together with a light's name (`lhr_lit01`, `lma_light06`, `lma_msign01`): KotOR sets white self-illumination on many meshes that just draw full bright (`lhr_wall07`, droids, swords). Always recorded as flag 64 (`kSurfSelfLit`) | `SceneVertex::selfIllum` |
| MDL header fog flag | Area geometry drawn without fog: KotOR's sky domes | `MdlNodeMaterial::noFog` |
| Walkmesh surfacemat.2da | The surfacemat row of the walkmesh (WOK / AABB) face right under each upward render triangle (within 0.3 m), area-weighted; the class with half or more of the votes | `CollisionFacet::surface`; rows: 1 Dirt, 4 Stone, 13 Mud = stone; 3 Grass, 14 Leaves, 19 NonWalkGrass = foliage; 5 Wood; 6 Water, 11 Puddles, 12 Swamp, 17 DeepWater = water; 9 Carpet = fabric; 10 Metal; 15 Lava = emissive. 0, 2, 7, 8, 16, 18, 30 name no surface |

Render trimesh faces carry a material field too (face +0x10), but on shipped rooms it holds 3ds Max
material ids, not surfacemat rows: in m13aa the sky domes read Wood, Stone, Water, Grass and Dirt, one per
dome, and `lda_rock06` reads Dirt everywhere. The classifier ignores it.

An env-mapped texture is metal when its map says so or the walkmesh under it is Metal; over a wood, grass or carpet walkmesh it keeps that class (rough); polished over any other walkmesh (stone floors). With no other evidence (no metal or glass in its map's name or its own, no walkmesh) it is rough: roughness 0.7, no metal (speeder paint `plc_spdra01` and `plc_spdrb01` under `mycube`, wreck hulls `lun_hamhed` and `lun_engin01` under `cm_unw*`, Tatooine plaster `v_dshanty01` under `cm_tat`, Sith armour `plc_ssldcrps`); a `win0` name under an env map is a windscreen, glass (`plc_spdrwin01`).
A retail-reflective surface keeps at most roughness 0.25 (metal) or 0.15 (others); skin, cloth and wood keep their class's.

## Defaults: rough unless identified

Only identified surfaces are glossy: retail env-mapped metal (masked per texel), glass, polished floors (env-mapped
over a stone walkmesh, marble), water and emissive screens. Everything else is rough: unknown 0.8 / 0 / 0.04, and in
relight a Default record takes at least roughness 0.8, metalness 0 whatever the scene file says (relight.md). The
`--texture-dump` table lists `roughness`, `metalness` and `reflects_env` per texture.

## Engine inference (not retail)

Used only when the retail data says nothing, marked `name` or `area` in the log:

- **Name tokens** after the set prefix (`lda_`, `lhr_`, ...): water/ocean/pool, sky/stars/nebula/planet,
  glass/window, leaf/grass/ivy/tree/..., wood/bark/plank, cloth/rug/carpet/bed/..., metal/pipe/grate/panel/
  tech/hull/vent/fighter/hawk/..., rock/stone/brick/marble/dirt/sand/....
- **Area class**: a room texture still unknown takes the area's dominant walkmesh class when that is metal,
  stone or wood (the Endar Spire's walls are metal, Dantooine's courtyard walls stone). Entities never do.
- **Painted metal**: a room, placeable or door (an entity metal by its name, `lhr_dor01`; never a droid) texture that is metal only by inference (the walkmesh, the area class, the
  name) and that retail gave no environment map is not bare metal: retail never drew it shiny. Most of them are
  painted panels (the Endar Spire's white and red walls, trims, pipes, consoles: metal by the walkmesh under their
  trim tops, the area or their name): metalness 0, roughness 0.5, F0 0.04 (evidence "painted (no retail env map)").
  A floor (half or more of its room area over a metal walkmesh, `SurfaceEvidence::roomArea`) stays metal as a worn
  deck plate, roughness at least 0.55 ("worn deck"), so Manaan's sunlit decks keep their metal but take no mirror
  highlights. Real metal is what retail env-mapped (`CM_baremetal`, `gunmetal`, `lhr_flr01` under `cm_endar`);
  creatures keep their class (droids).
- **Rough ground under an env map** (a stone-named texture that is not marble: Unknown World's beach `lun_sand04`
  under `cm_unwbeach`) stays stone, rough; before, it was polished at roughness 0.15 and the sand shone.
- **Wood under an env map** (Kashyyyk's walkway planks `lka_wall01`, `cm_kashyyyk` over a wood walkmesh) stays
  wood (before: polished, roughness 0.15, which made the walkways and rails read as lacquer).
- **Skin and cloth under an env map** (`CM_specmap` heads, armour bodies) keep their class's roughness; the
  retail-reflective cap (0.25 metal, 0.15 others) made hair, skin and bodysuits read as plastic. Skin is 0.75 (the
  head texture carries the hair). A character body under a metal env map (`pfbd01`, `pfbe*`, Sith armour) is metal
  only on its env-masked plates (relight.md "Env mask"), and those at roughness 0.5: worn, lightly metallic.
- **Entity names** (KotOR's model naming): `P[MF]H*` and `N_/P_<name>H[nn]` heads = skin, `P[MF]B*`,
  `N_COMM*`, `COMM_*` and other `N_` / `P_` bodies = fabric, `twilek_*` = skin, `C_DRD*` / `N_ASTRO*` = metal,
  other `C_*` creatures = skin. A head with a `CM_specmap` env map stays skin (with its sheen).
- Placeables (`plc_*`) with no other evidence take the area class too.
- A name that says what the thing is beats the walkmesh under it (tree bark stands on grass).

Class values (`surfaceDefaults`): metal 0.35 / 1 / albedo; water 0.05 / 0 / 0.02; glass 0.05 / 0 / 0.04;
polished 0.2 / 0 / 0.05; stone 0.85 / 0 / 0.04; wood 0.85 / 0 / 0.04; fabric 0.95 / 0 / 0.03; skin 0.75 / 0 /
0.028; foliage 0.9 / 0 / 0.03; emissive 0.5 / 0 / 0.04; sky 1 / 0 / 0; unknown 0.8 / 0 / 0.04
(roughness / metalness / F0).

## Checked by eye (lavapipe, 960x540, 4 Dec)

Debug shots of danm13 (courtyard), end_m01aa (Endar Spire) and manm26aa (Ahto West, the pool `lma_water03`
from 5,-10,61.5 towards 5,-1.5,58): the plaza and walls read stone, tree trunks wood, leaves and grass
foliage, sky domes sky, the Endar Spire metal with its light panels emissive, the Manaan pool water and the
station metal. Fixed on the way, in the classifier: bark and rock took the grass walkmesh under them (name
first now); white self-illumination made walls, droids and swords emissive (light names only now);
creatures were unknown (entity name rules); Manaan's `lma_wall16` (`CM_UPMAN`) read polished (an env-mapped
room texture in a metal area is metal); `lmi_bed01` read fabric ("bed" dropped); `plc_backpack` read metal.
Left to the override file (not game data, outside the repository): `plc_reptab2` metal, `plc_ssldcrps` metal,
`lmi_bed01` stone, `lma_seat01` fabric.

## Emission

Lights, signs and screens glow in the remaster: their bright texels add light above SDR white in the HDR
target (so bloom glows around them, the tone map keeps them bright and FSR sees them as solid surfaces), and
their triangles join rm-rt's `emissive[]` list, which `rt_emissive.comp` and the path tracer sample. Classic
never reads it (`scene.frag.spv` and `scene_relight.frag.spv` are byte-identical).

Why the Endar Spire's tube panels and monitors did not glow: the table had an `emissive` class but nothing
drew emission from it, and the RT list takes only triangles whose vertices carry self-illumination. Room
meshes with a lightmap carry none: retail 00473af6 zeroes the emission on the lightmapped path
(`Material.cpp meshEmission`), so `lhr_lit01`'s MDL colour (1, 1, 1) never reached the vertices. The
monitors (`lhr_panl02`, `lhr_panl03`) had self-illumination 1 too, but their name read metal.

Evidence, in order (`classifySurface`):

1. The MDL self-illumination colour as authored, lightmapped meshes included (`TextureBatch::selfIllumColour`):
   at least 0.5 on the strongest channel. KotOR sets white on many meshes that only draw full bright
   (`lhr_wall07`, droids, doors), so alone it decides nothing.
2. TXI: an additive texture adds its light already and gets no extra emission; a sky dome (no fog) never
   emits, and the emitter list keeps leaving sky batches out.
3. The name, with (1): lights `lit*`, `lite`, `light`, `lamp`, `glow`, `neon`, `bulb` (`lhr_lit01`,
   `lts_lite08`, `lmi_lite05`, `lma_light06`); signs `sign` (`lma_msign01`); screens `screen`, `scrn`,
   `monitor`, `display`, `panl`, `pnl`, `comp`, `kiosk`, `console`, `terminal` (`lhr_panl02`, `plc_kiosk3`).

| Emitter | Strength | Threshold | Mask |
|---|---|---|---|
| light | 6 | 0.72 | luminance |
| sign | 4 | 0.3 | luminance |
| screen | 4 | 0.2 | luminance x saturation (the face, not the grey housing) |

Emission (linear) = texel_linear x strength x mask; the mask is `smoothstep(threshold, threshold + 0.15,
luminance)` of the display-encoded texel, times `smoothstep(0.35, 0.6, saturation)` for screens. So a tube
panel's tubes glow and its grey frame does not. Raster: `scene_rm.frag` and `scene_rt.frag` add it to the
colour in linear light before fog (opaque and alpha batches, not additive ones, not relight). RT:
`writeLights` puts every triangle of an emitter into `emissive[]` with flag 8 (masked, threshold in
`radiance.w`) and 16 (saturation), radiance strength^(1/2.2) (the emissive pass reads it display encoded,
the path tracer linearises it). The path tracer's `ptShade` adds the same emission at a hit.

Checked: end_m01aa / end_m01ab (`lhr_lit01`, `lhr_lit02`, `lhr_panl01-03`), tar_m02aa (`lts_lite08`,
`lmi_lite05`, `plc_kiosk1/3`), manm26aa (`lma_light03/06`, `lma_msign01/02`). The headless
`--texture-dump <dir>` writes `materials.tsv` with each texture's class, evidence, self-illumination and
emission.

Overrides: `"emissive_strength"` (0 turns it off), `"emissive_threshold"` (0..1), `"emissive_chroma"` (bool).
A texture made `"class": "emissive"` without a strength glows like a sign.

## Overrides

`--remaster-materials <file>` or `remaster.materials=<file>` in settings.ini: a JSON file outside the
install and the repository (example: `docs/remaster/materials.example.json`).

```json
{"textures": {"lhr_wall01": {"class": "metal", "roughness": 0.4, "metalness": 1, "f0": 0.04, "reflects_env": true},
               "lts_nums": {"class": "emissive", "emissive_strength": 3, "emissive_threshold": 0.3}}}
```

Every field is optional; a class resets roughness, metalness and F0 to its defaults first. Keys starting
with `_` are notes. A bad file is logged and ignored.

## GPU layout

One record per scene texture, in `Scene::textures` order, so the index is `TextureBatch::texture`, which is
also `GeomRecord.texture` and the bindless `textures[]` index of the ray tracing set.

```glsl
// shaders/surface_material.glsl (std430; kotor::GpuSurfaceMaterial, 32 bytes)
struct SurfaceMaterial { uint kind; uint flags; float roughness; float metalness; float f0; float envWeight;
                         uint source; uint pad; }; // pad: emission, two halves (strength, threshold)
// buffer: uvec4 surfaceHeader (x records, y 1 = debug view); SurfaceMaterial surfaceRecords[];
```

- **Raster** (`scene_rm.frag`, and `rt/scene_rt.frag` on the same pipeline layout): set 4 binding 1,
  `readonly buffer SurfaceMaterials { SURFACE_TABLE_BODY; }` (in `shaders/interface.json`). This draw's
  record is `pc.motion.w` (the batch's texture index; the push block's last free float). An index at or
  past `surfaceHeader.x` reads record 0. A relit draw (`scene_relight.frag`, docs/remaster/relight.md) pushes a
  negative value there instead (its packed relight material); the materials debug view turns relight off.
- **Ray / path tracing** (set `RT_SET`, rm-rt / rm-pt shaders): no new binding (binding 5 of the ray
  tracing set is variable-count and must stay last). `GeomRecord`'s last eight bytes (`pad0`, `pad1` in
  `rt_common.glsl`) hold the table's device address, 0 without one. With `GL_EXT_buffer_reference` and
  `GL_EXT_buffer_reference_uvec2`, `#define SURFACE_TABLE_REFERENCE` before including
  `surface_material.glsl`, then `SurfaceTable(uvec2(r.pad0, r.pad1)).surfaceRecords[r.texture]` (address not
  0, index below `surfaceHeader.x`).

The table is host-visible (16384 records), written only where the device is idle (scene upload,
`syncMeshes` when textures arrive). `flags`: 1 env masked (weight 1 - texel alpha), 2 env only (weight
`envWeight`), 4 water procedure, 8 additive, 16 bump map, 32 override, 64 self-lit, 128 emission needs a
saturated texel.

## Debug view

`--remaster-debug-materials` (or `remaster.debug_materials=1`) with `--remaster`: the scene shows each
surface's class colour, shaded by its facing, and the log lists every texture with its class, source and
evidence (`remaster materials: <index> <name> <class> [<source>: <evidence>]`). Raster only: with the ray
traced scene pipeline (`scene_rt.frag`) the frame is the normal one.

| Class | Colour |
|---|---|
| unknown | red |
| metal | grey-blue |
| water | blue |
| glass | cyan |
| polished | magenta |
| stone | brown |
| wood | orange |
| fabric | purple |
| skin | peach |
| foliage | green |
| emissive | yellow |
| sky | light blue |
