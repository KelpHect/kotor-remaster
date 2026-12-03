# Remaster frame foundation (rm-frame)

Status: foundation landed on `lane/rm-frame`; FSR, HDR display output and S16-02 follow on the same lane.
Owner of the shared pieces below: rm-frame. rm-rt and rm-post merge `lane/rm-frame` instead of writing
their own copy.

## The rule

Classic is the oracle. With the remaster off (the default) the Vulkan frame is recorded by the same code
as before: `VulkanBackend::recordCommandBuffer` keeps its Classic body and only branches to
`recordRemasterFrame` when the remaster frame is active. The Classic pipelines are built from the same
create infos (the pipeline builders were parametrised, the Classic call passes the old values), and
`scene.vert.spv` / `scene.frag.spv` are byte-identical: the remaster code in `scene.vert` / `scene.frag`
sits behind `#ifdef REMASTER` and compiles to the separate `scene_rm.*.spv`. GL and the null backend
ignore every remaster setting.

## Where the settings live

`engine/src/render/RemasterSettings.h` — `struct RemasterSettings`, every field off/neutral by default.

| settings.ini key | command line | meaning |
|---|---|---|
| `remaster.enabled` | `--remaster` | master switch; 0 = Classic |
| `remaster.upscaler` (0 bilinear, 1 fsr, 2 fsr3) | `--remaster-upscaler bilinear\|fsr\|fsr3` | what turns the render-resolution scene into the output image |
| `remaster.quality` (0..5) | `--remaster-quality native\|quality\|balanced\|performance\|ultra\|custom` | FSR presets (1.0/1.5/1.7/2.0/3.0) |
| `remaster.render_scale` (percent) | `--remaster-scale 0.5` | bilinear and custom: render = output x scale |
| `remaster.sharpness` (percent) | `--remaster-sharpness 0.3` | RCAS after the upscale |
| `remaster.jitter` | `--remaster-no-jitter` | sub-pixel jitter (only applied when a temporal upscaler runs) |
| `remaster.motion_vectors` | `--remaster-no-mv` | measurement switch |
| `remaster.frame_generation` | `--remaster-framegen` | FSR frame generation (presentation only) |
| `remaster.present_fps` | `--remaster-fps N` | HFR presentation cap |
| `remaster.cinematic_pillarbox` | `--remaster-pillarbox` | cutscene framing at 4:3 |
| — | `--remaster-debug-view mv\|reactive\|depth` | tests: show a frame input instead of the frame |

Flow: `runApplication` reads the `remaster.*` lines of the settings file (the same file the options screens
write; unknown keys survive their save) before the backend starts, applies `--remaster*` in command-line
order, and passes the result in `Options::remaster` to `IRenderBackend::initialize`. Device-level choices
(the remaster pipelines, later the FSR device features) are made there, so turning the remaster on needs a
restart; while it is on, `IRenderBackend::setRemaster` changes quality, scale, sharpness and the debug view
live. Lanes add their own fields to this struct (one struct, one file, keys `remaster.<name>`).

## Render vs output resolution

`VulkanFrame::configure` sizes everything from the swapchain extent (output) and
`remasterUpscaleRatio(settings)` (render = floor(output / ratio)). Render-resolution: HDR colour, motion,
reactive, the scene depth/stencil (`VulkanScene::resize(renderExtent)`), and the Classic post passes
(`remasterPost_`: speed blur, distortion, video effect run on the HDR target exactly as Classic runs them
on the swapchain). Output-resolution: the swapchain, the UI pass and its own depth (`outputDepth`, for the
3D chargen previews), the upscaler output (`upscaled_`, storage RGBA16F). A swapchain resize re-runs
`configureRemaster`.

## Frame order (remaster on)

1. swapchain image to COLOR_ATTACHMENT; scene depth and the three targets from UNDEFINED.
2. `VulkanFrame::beginFrame`: camera matrices, jitter, cut detection (below).
3. Scene pass, render extent, attachments `[HDR colour, motion, reactive] + depth/stencil`:
   `VulkanScene::setRemasterPass(&motion, frameSlot)` then the Classic `draw` (rooms, stencil shadows, room
   objects, entities, blended far to near, particles) with the remaster pipelines; then blur / distortion /
   video effect on the HDR target in Classic order.
4. `VulkanFrame::resolve`: targets and depth to SHADER_READ_ONLY (the layout FSR expects); the upscaler (FSR)
   or the compose pass (`remaster_compose.frag`: texel copy at ratio 1, bilinear otherwise, debug views)
   writes the whole swapchain image; depth back to an attachment.
5. UI pass at output resolution (previews, ImGui), stencil probe, present.

## HDR scene colour

`VK_FORMAT_R16G16B16A16_SFLOAT` at render resolution (`VulkanFrame::colourImage()/colourView()`). Values are
the Classic shader's output: display-referred, gamma-encoded like the textures (the Classic GL/Vulkan
lighting is done in that space), but no longer clamped at each blend, so additive light can exceed 1.
Nothing tonemaps it yet; the compose clamps to 0..1, which reproduces Classic within 8-bit rounding.
rm-post owns the tonemap; rm-frame's HDR display output (HDR10/scRGB) consumes the same target. FSR is told
the colour is non-linear sRGB (`FFX_UPSCALE_ENABLE_NON_LINEAR_COLORSPACE` + `FLAG_NON_LINEAR_COLOR_SRGB`)
until a linear scene exists.

## Jitter

Halton(2,3), `ceil(8 ratio^2)` phases (FSR's own sequence), in render pixels, only while a temporal
upscaler runs (bilinear would only shake the image). Applied as a clip-space offset to the
view-projection (`SceneMotion::viewProjection`); the scene shaders, the stencil shadows and the distortion
pass all use the jittered matrix. Motion vectors use the unjittered ones. The offset in pixels is
`VulkanFrame::jitterX/Y` (what FSR's `jitterOffset` gets).

## Motion vectors

Target `R16G16_SFLOAT`, render resolution, **previous minus current in UV units** (Y down), so FSR's
`motionVectorScale` is the render size. Written by `scene_rm.frag` from two clip positions the vertex
shader computes: `unjitteredViewProjection * world` and `previousViewProjection * previousWorld`.

`previousWorld` per kind of motion:

| what moves | how the previous position is known |
|---|---|
| camera | `previousViewProjection` (the last frame's unjittered matrix) |
| entity placement (walk, turn, doors on their hinge entity) | per-mesh `drawnModel`: the model matrix the mesh was last drawn with (`previousModelRows` in the push block) |
| skinned meshes, animated nodes, danglymesh (all CPU-posed in entity space) | per-mesh `drawnPositions`: the vertex positions the mesh was last drawn with, copied into a 4-slot host-visible ring and bound as vertex binding 1 |
| static geometry and meshes never re-posed | binding 1 = the mesh's own position stream (no extra memory) |
| particles (emitters) | `ParticleMesh::velocities`: each vertex carries its particle's world velocity; previous = position - velocity x scene seconds since the last frame |
| lightning strips, lens flares | zero object motion (camera motion only); they are reactive (below) |

Blended pipelines mask the motion target (the motion of the surface behind them stays). A **cut** (new
scene, camera moved > 4 units, turned > ~32 degrees, FOV changed > 5 degrees: dialogue shot changes,
teleports, module loads) sets previous = current for the camera and every object and resets the
upscaler's history. Open: grass wind (`refreshSceneVertices`) has no per-vertex history yet.

## Reactive mask

Target `R8_UNORM`. Solid surfaces write 0; alpha-blended surfaces write `0.9 x alpha`, additive ones
`0.9 x max(rgb) x alpha`, combined with blend op MAX. Consumed by FSR 3.1 (FSR 4 accepts it but does not
require it). No separate transparency-and-composition mask yet.

## Depth

The scene depth (`D32_SFLOAT_S8_UINT` where available) gains SAMPLED usage and a depth-only view only in
the remaster frame (`VulkanScene::setDepthSampled`). Standard (not inverted) depth, near 0.1, far 10000
(the retail clip range); FSR gets no `DEPTH_INVERTED` / `DEPTH_INFINITE` flags.

## FSR upscaling (AMD FidelityFX SDK 2.4.0)

`remaster.upscaler = fsr` (or `--remaster-upscaler fsr`) with a quality preset (native AA 1.0, quality 1.5,
balanced 1.7, performance 2.0, ultra performance 3.0, or custom = 1 / `render_scale`). `fsr3` asks the
runtime for its FSR 3.1 provider by name.

- **Runtime**: `render/VulkanFsr.cpp` loads `amd_fidelityfx_loader_vk.dll` beside the exe at run time
  (SDL_LoadObject) and goes through the FSR API (`ffxCreateContext` / `ffxDispatch`). The runtime offers
  every provider the device runs, newest first; on the RX 9070 XT (driver 2.0.416): 4.1.2 (ML), 3.1.6,
  2.3.4. The default is the newest. The API headers are vendored in `engine/third_party/fidelityfx/`; the
  signed DLLs are copied by CMake (`docs/versions.md`).
- **Fallback**: no loader, no provider, or a failed context: logged ("FSR unavailable") and the frame
  uses the bilinear compose at the same render size, without jitter or mip bias.
- **Inputs**: the HDR scene colour (display-referred, `FFX_UPSCALE_ENABLE_NON_LINEAR_COLORSPACE` and
  `FFX_UPSCALE_FLAG_NON_LINEAR_COLOR_SRGB`), the sampled depth (standard, not inverted), motion
  (`motionVectorScale` = render size, UV units), the reactive mask, jitter in pixels, frame time, camera
  near/far/FOV. Every input is in `SHADER_READ_ONLY_OPTIMAL`; the output is the output-size RGBA16F
  `upscaled` image, composed to the swapchain afterwards (same pass as the bilinear path).
- **History reset**: on a cut (see motion vectors), a resize, or an upscaler change.
- **Sharpening**: `remaster.sharpness` (0 = off, up to 1) is FSR's RCAS in the same dispatch.
- **Mip bias**: with FSR active the remaster scene shader samples the base texture with
  `log2(render / output) - 1` (FSR's recommendation; -1.58 at quality). Lightmaps, environment and bump
  maps are not biased. Classic never sees it (separate shader variant).
- **Validation**: the engine side is clean. The FSR 4 runtime's own compute shaders trip the layer at
  `vkCreateShaderModule` (vendor SPIR-V intrinsics, `SPV_NV_cooperative_matrix2` declared on a device
  without it) and at `vkCmdDispatch` (3-component stores to its internal `rw_*` images). Those are in AMD's
  binaries; the test counts them apart.

## Files

- `engine/src/render/RemasterSettings.{h,cpp}` — settings, parsing.
- `engine/src/render/VulkanFrame.{h,cpp}` — targets, jitter, history, resolve/compose.
- `engine/src/render/VulkanScene.{h,cpp}` — remaster pipelines (`enableRemaster`), the pass switch
  (`setRemasterPass`), per-mesh motion history (`bindMeshVertices`), `SceneMotion`.
- `engine/src/render/VulkanBackend.cpp` — `recordRemasterFrame`, `configureRemaster`.
- `engine/shaders/scene.{vert,frag}` (`#ifdef REMASTER`), `scene_rm.*.spv`, `remaster_compose.frag`.
- `engine/src/kotor/Particles.cpp` — `ParticleMesh::velocities`.
- `engine/src/render/VulkanFsr.{h,cpp}`, `engine/third_party/fidelityfx/` — the FSR API.

## HFR

`remaster.present_fps` replaces the Classic default presentation cap (60) when the remaster is on and
`--max-fps` is not given. See the S16-02 section once it lands for the simulation-clock rule.

## Tests

`scripts/check_remaster_frame.py` (ctest `kotor_remaster_frame_vulkan`), hidden Vulkan windows, three
shots (door swing, fire emitter, grass and sky):

- **off**: with the remaster off the frame is byte-identical to a Classic build (`--baseline-exe`).
- **native**: remaster on at scale 1 within the parity tolerance of Classic (mean <= 1, 16x16 block <= 8).
- **scaled**: scale 0.5 differs from Classic but stays close (mean <= 12).
- **fallback**: `KOTOR_REMASTER_FORCE_FALLBACK=1` keeps Classic, byte-identical.
- **motion**: the `mv` debug view shows moving pixels where something moves.
- **gl**: `--opengl --remaster` is byte-identical to `--opengl`.
- **resize**: the window resized mid-run (`resize:960x600@40` capture action) gives a 960x600 frame.
- **fsr** (each shot): FSR reports its version and gives a full frame close to Classic; **fsr3**: the 3.1
  provider; **sharpen**: sharpness 0.8 differs from 0; **fsr-missing**: `KOTOR_FSR_LOADER` at a missing
  file logs the fallback and is byte-identical to the bilinear upscale at the same ratio; **fsr-resize**.
  They skip without the runtime DLLs (fail with `--require-fsr`).
- `--validate`: no validation messages beyond the one the screenshot readback itself causes in Classic
  too (it reads the presented image without acquiring it).
