# Remaster: path tracing and ray-traced caustics on Vulkan

Lane rm-pt. Code: `engine/src/render/VulkanPathTracer.{h,cpp}`, owned by rm-rt's `VulkanRemaster`
(`docs/remaster/raytracing.md`). The mid-scene hook is in `VulkanScene::draw` and
`VulkanBackend.cpp recordRemasterFrame`. Shaders are `engine/shaders/rt/pt_*.comp|glsl|frag`, embedded by
`engine/scripts/shaders.py update`. Settings are in `RayTracingSettings` (`RemasterSettings.h`).

Both features run inside rm-frame's remaster frame and on rm-rt's acceleration structures:

- the same BLAS/TLAS;
- the same geometry records and bindless textures;
- the same frame block (jittered view-projection, eye, extent);
- the same denoiser interface.

Without `--remaster` the options are ignored and Classic runs unchanged. Without ray queries each option
logs why it cannot run and the frame is the remaster frame without it, byte for byte (gate `fallback`
row). Everything is off by default.

## Options

| Flag | settings.ini (`[remaster]`) | What it does |
|---|---|---|
| `--pt` | `pt=1` | Path tracing replaces the raster lighting of the 3D scene |
| `--pt-reference` | `pt_reference=1` | Offline reference: accumulates without limit while the view is still (screenshots) |
| `--rt-caustics` | `rt_caustics=1` | Caustics through and off water and glass, with the hybrid RT modes, with `--pt`, or alone |
| `--pt-bounces n` | `pt_bounces=n` | Indirect bounces with next-event estimation (1..8 run, default 3; see "Caps") |
| `--pt-spp n` | `pt_spp=n` | Indirect paths per pixel per frame (1..4 run, default 1; see "Caps") |
| `--pt-no-restir` | `pt_restir=0` | Plain next-event estimation and paths, no reservoir reuse |
| `--pt-no-sun` | `pt_sun=0` | Leaves the ARE sun out of the light list |
| `--pt-exposure x` | `pt_exposure=x` (percent above 8) | Scales the path-traced radiance (0.05..8, default 1) |
| `--rt-caustic-strength x` | `rt_caustic_strength=x` (percent above 4) | Caustic light scale (0..4, default 1) |
| | `rt_caustic_photons=n` | 2^n photons a frame (14..20, default 18) |
| `--rt-denoiser` | `rt_denoiser` | rm-rt's choice; `svgf` filters the path-traced diffuse light, `none` passes it |
| `--rt-stats` | | Also logs the path tracer's GPU pass times every 60 frames |

`--pt` turns rm-rt's hybrid features off (`--rt-shadows/ao/reflections/gi`, `--shadow-maps`): the path
tracer computes all of their light. It also replaces the stencil shadows. The log names the mode, for
example `remaster: ... pt=on caustics=on denoiser=svgf`. The path tracer then logs its own line:
`remaster path tracer: real time caustics=on bounces=3 spp=1 restir=on sun=on denoiser=svgf photons=2^18`.

### Caps

Every frame is one GPU submission, and Windows resets a GPU that runs one for about 2 seconds (a black
screen, a device loss). So the work of a frame is bounded, whatever the settings say:

- bounces at most 8, paths per pixel at most 4, photons at most 2^20 (VulkanPathTracer.cpp and the same
  constants in pt_common.glsl, which clamps again);
- pixels x (paths + the mirror path) x (bounces + 3) at most 2^26 path segments a frame: past it the
  path tracer runs fewer paths, then fewer bounces, and logs once what it runs;
- a path ends after bounces + 2 vertices (water and pane crossings count), Russian roulette ends most
  sooner; one ray query looks at 64 non-opaque candidate triangles at most;
- the reference mode is the same bounded frame repeated: each frame is its own submission with its own
  fence, so the accumulation advances in small chunks.

Every buffer and texture index the shaders take is clamped to what its buffer or the bindless set
holds (rt_common.glsl `rtRecordValid`, `rtTex`; pt_common.glsl `ptMaterial`, the light counts), and pixel
indices never pass the path tracer's own images (pt_screen.glsl `screenSize`). A record must also be one
of this frame's (the frame block's `tuning2.w`; `counts.w` is the texture count): the records buffer
keeps older frames' entries, which can point at meshes freed since. A hit on any other record is a miss,
and its material is material 0.

## Where it runs in the frame

```
prepare (outside rendering)   rm-rt: BLAS/TLAS, geometry records (+ the path tracer's materials),
                              frame block; path tracer: light list, light CDF, caustic targets, parameters
scene pass, solid surfaces    raster as always (depth, motion, HDR colour)
  -- end rendering --
  path tracer passes          compute, reading depth (read-only layout) and motion (shader-read layout)
  -- resume rendering --
  composite                   full-screen draw onto the HDR colour (attachment 0 only)
scene pass, blended surfaces  water, glass, particles, effects drawn over the result
post, FSR, frame generation   unchanged: the result is in the HDR target with the remaster motion vectors
```

The path-traced colour goes into the HDR target before the blended surfaces. rm-frame's upscaler (FSR
4.1.2 or bilinear), frame generation and HDR output work on it unchanged. Water and glass are still drawn
by the raster on top, with their Classic blend. The path tracer gives them the light behind them, and the
caustics give the light they focus.

### Primary visibility comes from the rasterised depth

Each pixel's surface is the one the scene pass rasterised there. Rasterisation uses the jittered matrix of
the remaster frame. The first pass rebuilds the point from the depth with `invViewProj` and traces a ray
from the eye towards it. The ray skips transmissive surfaces, which the raster draws later. The pixel is
path traced only if the ray meets geometry within 2 % (+0.05) of that distance.

Elsewhere the pixel keeps its raster colour (output alpha 0). That covers:

- the sky dome and other unlit geometry outside the BLAS;
- grass (distance-culled batches);
- additive effects;
- geometry the BLAS leaves out.

So geometry, alpha cutouts, jitter and the motion vectors match the raster exactly, and FSR sees one
consistent image.

## Passes

All of them are compute shaders with ray queries. Set 0 is rm-rt's ray tracing set; set 1 is the path
tracer's 31 bindings (`VulkanPathTracer::create`).

| Pass | Shader | What it does |
|---|---|---|
| primary | `pt_primary.comp` | G-buffer (position, normal, albedo + mirror weight, emission); ReSTIR DI: 8 light candidates by the light CDF, resampled by their unshadowed light, one visibility ray, temporal reuse of the last frame's reservoir through the motion vectors |
| di | `pt_di.comp` | ReSTIR DI spatial reuse (4 neighbours within 20 px, normal and plane tests), the direct light with one shadow ray |
| indirect | `pt_indirect.comp` | `pt_spp` cosine paths (bounces, next-event estimation at every vertex, Russian roulette after the first bounce) as ReSTIR GI candidates; temporal reuse; the mirror lobe of environment-mapped surfaces |
| gi | `pt_gi.comp` | ReSTIR GI spatial reuse (3 neighbours within 24 px, reconnection with the solid-angle Jacobian, a visibility ray when a neighbour's sample wins), the indirect light |
| accumulate | `pt_accumulate.comp` | Temporal accumulation of the diffuse light (direct + indirect, demodulated) and of the mirror lobe, through the motion vectors, up to 16 frames, clamped to the 3x3 neighbourhood. Reference mode: a running mean that restarts when the view moves |
| denoise | rm-rt `SvgfDenoiser` | `RemasterSignal::PathTraced`: the temporal pass only copies (the history is already accumulated), then the three a-trous passes with the path tracer's position and normal |
| photons | `pt_photons.comp` | Caustics, below |
| caustic | `pt_caustic.comp` | Caustics, below |
| output | `pt_output.comp` | `(emission + albedo x (denoised diffuse + caustics) + mirror) x exposure`, display-encoded |
| composite | `pt_composite.frag` | Blend `ONE, ONE_MINUS_SRC_ALPHA` on the HDR colour: alpha 1 replaces, alpha 0 keeps or adds |

The reservoirs are 16 bytes (DI: light id, sample uv, W, M) and 32 bytes (GI: sample point, octahedral
normal, half-float radiance and M, W). Each has two halves, the final and the temporal. The last frame's
final half is the next frame's temporal input. Ping-pong images (position, normal, accumulation, caustics)
follow `VulkanRemaster::frameNumber()` parity, as rm-rt's denoiser does. M is capped at 20 x candidates
(DI) and 30 (GI).

### Denoiser interface

The path tracer asks `createRemasterDenoiser(modes.denoiser)` for its own `RemasterDenoiser` and passes it
the accumulated, demodulated diffuse light as `RemasterSignal::PathTraced`. rm-rt's `positionView` and
`gbufferNormalView` return the path tracer's G-buffer while it runs, so `SvgfDenoiser` filters with the
right edges.

AMD's FSR Ray Regeneration takes the same place once it ships for Vulkan; FSR SDK 2.4 has it for DX12
only. Its inputs exist already:

- the noisy demodulated signal;
- albedo;
- normals;
- the remaster motion vectors;
- depth.

FSR Radiance Caching would sit behind `RemasterRadianceCache` (rm-rt) and replace the path tail after the
first bounce; that is not done here. The reference mode uses no denoiser.

## Lighting reconstruction

KotOR bakes most area light into lightmaps, and many of the lights that shaped them are not in the module at
all (an outdoor area such as unk_m41aa has a dim ARE sun and a bright lightmapped beach). So a lightmapped
surface takes its lightmap as the light that reaches it, direct and indirect, exactly the Classic
`texel x lightmap` (capped at 1, in linear terms): `pt_primary` writes it as the pixel's direct light and flags
the pixel (`gEmission.w = 1`), and `pt_di`, `pt_indirect` and `pt_gi` sample nothing for it (its mirror lobe
is still traced). A path that meets a lightmapped surface takes `albedo x lightmap` as the light leaving it (a
diffuse radiance cache) and ends there, or goes on along its mirror lobe. Light-list sampling on top would
count that light twice.

Everything without a lightmap (creatures, placeables, vertex-lit room parts) is path traced from the sources
below, and its indirect light comes off the lightmapped world.

| Source | Where it comes from | In the path tracer |
|---|---|---|
| Area lights | `Scene::lights`: the MDL lights of the LYT rooms (and the module's), posed by the room scriptloops | Point lights. Skipped: ambient-only lights, black lights, lights with zero radius or multiplier. Colour `toLinear(colour x multiplier)`. Attenuation `(1 / (1 + k d^2))^2.2` with `k = 9 / (2 r^2)` (rm-rt's frame block; retail's quadratic falloff, 004a2a00, in display terms). A window `sat(1 - (d/r)^4)^2` takes it to zero at its radius |
| The sun | Retail's gidy_sun at (4000, 4500, 7000), colour ARE SunDiffuse (`Scene::diffuse`, resolved for IsNight): Material.cpp sampleLights, 00608edd | A directional light towards that point, colour `toLinear(diffuse)`. Inside, its shadow rays end on the roof. Unlit geometry (sky domes) does not shadow it: the closest hit decides (`ptSunVisibility`). `--pt-no-sun` removes it |
| Sky | ARE SunAmbient (`Scene::ambient`) plus DynAmbientColor (`Scene::dynamicAmbient`, retail's GL_LIGHT_MODEL_AMBIENT, 00451674) | The radiance a ray that leaves the area sees: `toLinear(min(ambient + dynamicAmbient, 1))`, so a surface open to the whole sky gets the Classic ambient. unk_m41aa has a black sun and lights its creatures with DynAmbient alone. A mirror ray that leaves instead sees the batch's environment map (the latitude-longitude lookup of `scene.frag`) |
| Emissive surfaces | MDL `selfillumcolor` per vertex (`SceneVertex::selfIllum`) on the static mesh's non-lightmapped batches | Each triangle with mean linear self-illumination above 0.01 joins the light list as an area light (the strongest 65536). Its radiance is `texel x selfIllum`. Paths that hit such a triangle after a diffuse bounce add nothing (next-event estimation counted it); after a mirror bounce they add it |
| Unlit surfaces | `batchShadeMode > 0.5` (unlit parts the BLAS holds) | Emit their texel, reflect nothing |
| Lightmaps | `TextureBatch::lightmap` (rm-rt's `kGeomLightmap` records) | The light of lightmapped surfaces, and what paths see leave them (above) |
| Creature shadow | `pickShadowLight` / `buildShadowFrame`'s fan (00450730) | Lightmapped primaries darken by the fan's alpha where the first hit towards the shadow light is a dynamic mesh (`ptCreatureShadow`) |
| Lamp colour | `WorldLight::colour` without the multiplier (`RtLight.info.w` carries it) | Retail's object binder 004a3f70 lights creatures and placeables with the colour alone; only vertex-lit surfaces take lamp samples |
| Sun-like lamps | Radius above 1000 (retail's threshold, 0073d6fc) | Their shadow rays stop at 100 units and pass unlit shells: the backdrop and sky dome around the area shadow nothing (unk_m41aa's only creature light sits at (-398, 464, 510)) |
| Light sum | `pt_accumulate` `retailSum` | Direct and indirect are added on display values and clamped at 1, as retail's vertex lighting adds ambient and lamps; each keeps its traced visibility. Lightmapped pixels are unchanged |
| Texture mips | Each hit triangle's UV and lightmap-UV density (`ptLod`) | The cone footprint in texels; rt_common's one-repeat-per-unit guess read mips several levels too small |

Light is counted in the Classic shader's own units. A surface lit by D shows `albedo x D`, and in display
terms that is the Classic `texel x light`. KotOR's textures and light colours are display-encoded. The
path tracer works in linear terms (`pow 2.2`) and encodes the result back (`pow 1/2.2`), so an area lit
by one light matches the Classic level, and lights add physically where they overlap.

Light ids stay fixed for ReSTIR: id 0 is the sun, ids 1..n are `Scene::lights` in order, and the emitters
follow. Each frame the CPU rebuilds the light CDF by power and closeness to the eye. Lamps further than
400 units and emitters further than 400 units get no candidates.

### Materials

These are KotOR's own materials only, with no invented PBR:

- **Diffuse.** The albedo is the linear texel times the GL material diffuse (vertex-lit batches only,
  retail 00473b55). Lambertian.
- **Alpha-tested.** rm-rt's alpha test in the ray queries, so cutouts cast cutout shadows and let paths
  through.
- **Environment-mapped.** A mirror lobe of weight `1 - texel alpha`. The diffuse weight is `texel alpha`
  on the vertex-lit route (`scene.frag` mixes) and 1 on the lightmap/bump route (it adds). The mirror is
  traced as a path: the hit is shaded and lit, and a miss sees the environment map.
- **Water** (`envOnlyAlpha >= 0`) is transmissive with reflectance `envOnlyAlpha` (the Classic alpha) and
  transmittance `1 - envOnlyAlpha`. The raster still draws it over the result.
- **Glass and force fields.** An alpha-blended, shows-behind batch with no alpha reference whose texels
  are mostly strictly between clear and solid is a pane (`VulkanRemaster::translucentPane`, an engine
  choice). Foliage and grates stay alpha cutouts. A pane transmits `1 - alpha` straight through, with no
  lens.

While the path tracer or the caustics run, rm-rt adds water and panes to the BLAS with the record flag
`kGeomTransmissive`. rm-rt's own hybrid passes (`candidateSolid`) see through them. The path tracer's
paths meet them, and shadow rays pass `1 - alpha` (blocked instead while caustics carry that light).

### Bump maps

Bump maps are not applied to the shading normal. The mesh tangents the bump route needs are not in the
geometry records. This is an open item.

## Caustics

Caustics come from water (Manaan, Taris pools) and glass (Star Forge, panes), in the hybrid modes, with
the path tracer and with the remaster frame alone. They use a photon splat on the screen, which is cheap
enough for real time and needs no photon map. Each frame:

1. **Targets.** The static mesh's transmissive triangles (water and panes), area-weighted. They are
   rebuilt when the set of transmissive batches changes.
2. **Caustic lights.** The sun, plus the lamps whose radius reaches the targets' bounds (at most 64),
   weighted by their light at the targets.
3. **Photons** (`pt_photons.comp`, 2^18 a frame by default). Each photon:
   - picks a light and a point on a target;
   - checks that the light reaches the point;
   - carries `D x total area / (N x light pick probability)`.

   At the surface it reflects with probability alpha. Otherwise it refracts (water, index 1.33) or goes
   straight on (a pane).

   Water's normal is bent by the slope of its animated texture's luminance, read as a height field
   (engine choice, 0.04 units per unit of luminance). That moving normal is what makes the ripple
   pattern.

   The photon then flies on through up to three more panes (each passes `1 - alpha`). Where it lands, it
   is projected into the screen. It counts only if the G-buffer has that point there, which rejects
   anything hidden from the camera. Its flux over the pixel's surface area is added bilinearly into a
   fixed-point buffer with atomics.
4. **Filter** (`pt_caustic.comp`). A 5x5 bilateral gather (normal and plane stops), then a temporal blend
   through the motion vectors with a short history (8 frames), because water moves.
5. **Output.**
   - With `--pt`, the caustic light joins the diffuse light: `albedo x (diffuse + strength x C)`. Shadow
     rays treat transmissive surfaces as blockers then, so the light that crosses water and glass comes
     only through the caustics, focused.
   - Without `--pt` (hybrid or raster lighting), the HDR colour is copied before the pass, and the output
     adds `toDisplay(toLinear(raster) + albedo x strength x C) - raster` with alpha 0.

## Reference mode

`--pt-reference` runs the same passes without ReSTIR reuse and without the denoiser. The accumulation is
an unbounded running mean that restarts whenever the camera moves or the frame is a cut. Pixels whose
motion vector exceeds a quarter pixel also restart. With rm-frame's jitter on, the mean also antialiases.
Capture with `--frames 600` or more at a still camera.

## Capture points (side-by-side comparisons)

`engine/scripts/remaster_pt_captures.json` lists fixed capture points. Each is a module plus a
`--capture-camera` view; no save is loaded. The file also lists the option sets:

- `classic`;
- `remaster`;
- `hybrid_rt`;
- `hybrid_rt_caustics`;
- `pt`;
- `pt_reference`.

`engine/scripts/capture_remaster_pt.py` runs every point with every set in a hidden Vulkan window at
2560x1440, with `--fixed-dt 0.0166667` and a fixed frame count (240, or 600 for reference). The same
point gives the same frame on every run. Its output goes to a directory outside the repository, because
captures show game assets:

```
python engine/scripts/capture_remaster_pt.py --exe <build>/kotor_engine.exe --install <game> --out <dir>
    [--points manaan_docks,star_forge] [--sets classic,pt]
```

## Tests

`engine/scripts/check_remaster_pt.py` is registered as ctest `kotor_remaster_pt_vulkan` and
`kotor_remaster_pt_vulkan_validation`. It uses hidden Vulkan windows and three shots:

- `end_m01aa` creature:0;
- `lev_m40aa` entry (mirror floors);
- `manm26ad` entry (water).

The runs are the same as rm-rt's gate:

| Run | What it checks |
|---|---|
| off | Classic |
| classic | The options without `--remaster` equal off exactly |
| base | `--remaster` alone |
| stats | Equals base exactly |
| on | The mode is logged; the frame is not blank and differs from base |
| reference | `pt=reference` is logged; the frame differs from base |
| fallback | `--rt-unsupported`: both unavailable lines are logged; the frame equals base exactly |
| resize | `--pt --rt-caustics` resized to 960x540 at frame 30; the path tracer's targets follow |
| validation | Any validation message beyond Classic's and the remaster frame's own fails |
| `--timing` | Frame and pass times at 2560x1440, native and FSR quality |

## Numbers

RX 9070 XT, 2560x1440, `--rt-stats` averages over 60 frames; see the lane report for the measured
values.

## Open items

- **AMD FSR Ray Regeneration and Radiance Caching for Vulkan.** The interfaces are ready (above); FSR SDK
  2.4 ships them for DX12 only.
- **Bump maps at the primary hit.** The geometry records carry no tangents.
- **Emissive entities.** Only the static mesh's self-illuminated triangles are in the light list. Entity
  meshes (creatures, placeables) with self-illumination still emit when a path hits them, but are not
  sampled directly.
- **Water and glass in the path-traced image.** Water and glass stay raster-drawn, with their Classic
  blend. A path-traced refraction view through them (and a path-traced water surface) is not done.
- **Light animation.** Lights follow `Scene::lights` every frame (positions, colours, fades). The CDF
  weights do too, but the reservoirs keep only light ids, so a light that turns off fades out of the
  reuse over a few frames.
- **rm-rt shadows with caustics.** With `--rt-caustics` on, water and panes are no longer opaque to rm-rt's
  hybrid shadow rays (`candidateSolid`). The glass of the Star Forge lets light through, which is the
  intent.
