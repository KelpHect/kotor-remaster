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
| `--rt-reflections` | `remaster.rt_reflections=1` | Ray-traced mirror reflections on environment-mapped surfaces (floors, water) | Classic environment map |
| `--rt-gi` | `remaster.rt_gi=1` | One-bounce diffuse GI with a world-space radiance cache | remaster frame without it |
| `--shadow-maps` | `remaster.shadow_maps=1` | Raster dynamic shadows (S17-01): a distance cube for the shadow light | (raster) |
| `--rt-denoiser auto\|svgf\|none\|amd` | `remaster.rt_denoiser=0..3` | Denoiser for AO and GI | `amd` logs that it is DX12-only and uses `svgf` |
| `--rt-ao-rays n` | `remaster.rt_ao_rays=n` | AO rays per pixel (default 2) | |
| | `remaster.rt_gi_strength`, `remaster.rt_shadow_strength` | GI and shadow strength, percent (60, 85) | |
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

- in the scene fragment shader (`scene_rt.frag`: rm-frame's `scene.frag` built with `REMASTER`, plus the
  ray terms) for shadows and reflections. That keeps Classic's
  forward shading as it is and changes only the terms that rays replace;
- in compute (`rt_ao.comp`, `rt_gi.comp`) for AO and GI.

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

## Acceleration structures

KotOR content falls into three kinds:

| Content | BLAS | Updates |
|---|---|---|
| Area rooms (one static mesh per area, `GpuMesh` with `entity == UINT32_MAX`) | One BLAS for the whole area, key `kStaticKey`, `PREFER_FAST_TRACE` | Built once per area; rebuilt only if its batches change |
| Creatures (CPU-skinned every frame by `refreshEntityMeshes`) | One BLAS per mesh and per frame in flight, `ALLOW_UPDATE \| PREFER_FAST_BUILD` | Refit (`MODE_UPDATE`) when the mesh's vertex revision changes. Full rebuild after 64 refits, so quality does not drift |
| Doors and placeables (entity meshes; animated ones are rewritten like creatures) | Same as creatures | Same: a mesh whose vertices never change is never refit |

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
| Alpha-blended (`blend == Alpha`) | Yes, tested at alpha 0.5 | A pane at 30 % alpha still blocks rays |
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

## Lights

Lights come from the area's own list (`Scene::lights`, the module's light nodes), never invented.
Each frame the 32 lights nearest the eye go into the frame UBO (`rt_frame.glsl`):

- position, colour × multiplier, the object binder's quadratic attenuation `9 / (2 r²)`, and the
  light's shadow flag;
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

## Reflections

These cover environment-mapped batches: Taris and Manaan floors, Manaan and Leviathan water, and
`lev_m40aa`.

- The mirror ray from the surface replaces the environment-map sample. It uses `reflect(view, normal)`
  with the bump-mapped normal when there is one.
- The closest hit is shaded as texture × lightmap (or ambient + lights) with fog.
- A miss keeps the Classic cube/sphere environment map, so the sky and anything past the trace
  distance look as before.
- Water batches are not in the BLAS but still trace rays: water reflects the world, not itself.

## AO and GI (screen passes)

1. **G-buffer prepass.** The scene's solid batches are recorded once more, with rm-frame's remaster
   vertex shader (`scene_rm.vert`), pipeline layout and frame block, so the geometry matches the scene
   pass's jittered depth, into a normal target (RGBA16F) and an albedo target (RGBA8) with their own
   D32 depth. `normal.w` holds the surface kind: 1 lightmapped, 0.5 dynamically lit, 0.25 unlit.
2. **Rays.** `rt_ao.comp` traces `aoRays` cosine rays within `aoRadius` (1.2 m) and stores the open
   fraction. `rt_gi.comp` handles only dynamically lit pixels, since lightmaps already hold their
   bounce. It traces one cosine ray, takes the closest hit and shades it. Non-lightmapped hits add
   albedo × the radiance cache's value at the hit, which gives a second bounce. A miss reads the
   sky (fog colour, or ambient).
3. **Denoise** (below).
4. **Composite.** Inside the scene pass, after the solid surfaces and before the blended ones, two
   full-screen triangles on the HDR colour target only: a multiply (`ZERO, SRC_COLOR`: `dst × ao`)
   and an add (`ONE, ONE`: `gi·albedo·strength·ao`). The motion and reactive targets are masked out.
   Two draws replace a dual-source blend, so no extra device feature is needed. Glass, particles and
   water stay un-occluded, as in Classic.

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

Ray-traced shadows and reflections are not denoised: they use one hard ray per light and one mirror
ray, which do not need it. Soft shadows (area-light cones) would need the FidelityFX shadow denoiser,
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
  -> G-buffer prepass, AO/GI rays, radiance cache resolve, denoise   (only with --rt-ao / --rt-gi)
  scene pass into HDR / motion / reactive: solid surfaces (ray tracing scene pipelines, set 5),
     composite, blended surfaces
  -> endScene (timestamp)
  rm-frame post passes, setRemasterPass(nullptr)
  -> endFrame
  frame_.resolve (upscale), UI at output resolution
```

Descriptor sets of the scene variant pipelines: 0-3 the four textures, 4 rm-frame's frame block,
5 the ray tracing set (TLAS, frame UBO, geometry records, bindless textures; or the shadow cube).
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
own) are the baseline, and any other message fails. `--timing` records GPU times.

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
