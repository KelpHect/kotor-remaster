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
| `remaster.upscaler` (1 fsr = default, 0 off) | `--remaster-upscaler fsr\|off` | FSR 4 ML, or off: the render scale with a plain resample (texel copy at scale 1) |
| `remaster.quality` (0..5) | `--remaster-quality native\|quality\|balanced\|performance\|ultra\|custom` | FSR presets (1.0/1.5/1.7/2.0/3.0) |
| `remaster.render_scale` (percent) | `--remaster-scale 0.5` | bilinear and custom: render = output x scale |
| `remaster.sharpness` (percent) | `--remaster-sharpness 0.3` | RCAS after the upscale |
| `remaster.jitter` | `--remaster-no-jitter` | sub-pixel jitter (only applied when a temporal upscaler runs) |
| `remaster.motion_vectors` | `--remaster-no-mv` | measurement switch |
| `remaster.frame_generation` | `--remaster-framegen` | FSR frame generation (presentation only) |
| `remaster.present_fps` | `--remaster-fps N` | HFR presentation cap |
| `remaster.cinematic_pillarbox` | `--remaster-pillarbox` | cutscene framing at 4:3 |
| `remaster.hdr` (0 off, 1 hdr10, 2 scrgb) | `--remaster-hdr off\|hdr10\|scrgb` | HDR display output (start-up choice) |
| `remaster.hdr_paper_white` (nits) | `--remaster-hdr-paper-white 200` | UI, HUD, movies and SDR white |
| `remaster.hdr_peak` (nits, 0 = display) | `--remaster-hdr-peak 1000` | highlight roll-off target |
| `remaster.hdr_black` (nits) | `--remaster-hdr-black 0` | black floor |
| `remaster.hdr_wide_gamut` | `--remaster-hdr-wide-gamut` | Rec.709 values unmapped in Rec.2020 |
| — | `--remaster-hdr-calibrate` | the calibration pattern and panel |
| — | `--remaster-options` (F10) | the remaster options panel open at start |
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

Blended pipelines blend the motion target by the shader's motion w: 1 on a solid texel (output alpha 0.99 and up:
retail blends most walls and characters at alpha 1, so they carry their own motion), 0 on a see-through or additive
one (the motion of the surface behind it stays). A **cut** (new
scene, camera moved > 4 units, turned > ~32 degrees, FOV changed > 5 degrees: dialogue shot changes,
teleports, module loads) sets previous = current for the camera and every object and resets the
upscaler's history. Open: grass wind (`refreshSceneVertices`) has no per-vertex history yet.

## Reactive mask

Target `R8_UNORM`. Solid surfaces write 0, and so does a solid texel of a blended batch (output alpha 0.99 and up:
before, every retail wall drawn in the default blend state wrote 0.9, so the whole frame was reactive). See-through
alpha-blended texels write `0.9 x alpha`, additive ones `0.9 x max(rgb) x alpha`, combined with blend op MAX.
Consumed by FSR 3.1 and by rm-post's AO (no AO on what was blended or added over a surface). FSR 4.1.2 lists
neither the reactive nor the transparency-and-composition mask among its inputs (its resource query: required
0xF, optional 0), so no separate transparency-and-composition mask is made.

## HDR alpha

While the scene light file's procedural sky replaces the sky rooms (`VulkanAtmosphere::replacesSky`), the scene pass
leaves the sky rooms out, clears the HDR target to 0 and its alpha holds the cover of what is drawn: alpha blends
`ONE, ONE_MINUS_SRC_ALPHA`, additive `ZERO, ONE`, the effects (`VulkanPost` keepAlpha) leave it alone.
`atmos_composite.frag` lays the sky under that cover, so glows, smoke, sparks and leaf fringes over the sky stay.
Opaque batches write cover 1 (their texel alpha is an env mask or a cutout, not cover) and the stencil shadow fan
leaves the alpha alone, so the cover is below 1 only where something was blended over the sky alone. The composite
lays the sky under every such pixel, also where the haze depth holds matter: a leaf card's edge texel above the
cutout (cover 0.5 to 1) otherwise kept black for its uncovered part, a dark outline round leaves against the sky.

## Depth

The scene depth (`D32_SFLOAT_S8_UINT` where available) gains SAMPLED usage and a depth-only view only in
the remaster frame (`VulkanScene::setDepthSampled`). Standard (not inverted) depth, near 0.1, far 10000
(the retail clip range); FSR gets no `DEPTH_INVERTED` / `DEPTH_INFINITE` flags.

## FSR upscaling (AMD FidelityFX SDK 2.4.0)

FSR 4 ML is the upscaler, on by default with the remaster (`remaster.upscaler = 1`, `--remaster-upscaler
fsr`), with a quality preset (native AA 1.0, quality 1.5 (default), balanced 1.7, performance 2.0, ultra
performance 3.0, or custom = 1 / `render_scale`). `off` keeps the render scale with a plain resample. The
setting is one "FSR upscaling" choice with ML preferred; there is no FSR 3 option.

**Fallback, never silent.** Where FSR 4 ML cannot run, the runtime's FSR 3.1 (3.1.6 in SDK 2.4.0) takes over;
where no FSR runs at all, the plain resample. The active upscaler is always visible:

| Where | What |
|---|---|
| remaster options panel (F10, `--remaster-options`), beside "FSR upscaling" | `FSR 4 (ML)`, `FSR 3.1.6 (fallback: <reason>)`, `off`, or `off (FSR unavailable: <reason>)` |
| one-time on-screen notice (bottom centre, 480 frames) | `Upscaler: <the above>` when a fallback engages, at start or when the setting changes |
| `remasterStatus()`, the developer and slice panels (FPS line) | `remaster upscaler <the above> render WxH output WxH` |
| log | `Remaster upscaler: <the above>` (a warning for a fallback), `Remaster notice shown: ...` |

Reasons: `GPU doesn't support FSR 4 ML` (the runtime offers no 4.x provider: not AMD, or AMD before RDNA 4),
`driver too old for FSR 4 ML` (AMD without `VK_EXT_shader_float8` / `VK_KHR_cooperative_matrix`),
`FSR 4 ML failed to start (code n)`, `FSR runtime DLL missing (amd_fidelityfx_loader_vk.dll)` or
`(amd_fidelityfx_upscaler_vk.dll)`, and for tests `forced by KOTOR_FSR_FORCE_FALLBACK`.

- **Runtime**: `render/VulkanFsr.cpp` loads `amd_fidelityfx_loader_vk.dll` beside the exe at run time
  (SDL_LoadObject) and goes through the FSR API (`ffxCreateContext` / `ffxDispatch`). The runtime offers
  every provider the device runs, newest first; on the RX 9070 XT (driver 2.0.416): 4.1.2 (ML), 3.1.6,
  2.3.4; the engine asks for 4.x by name. The API headers are vendored in `engine/third_party/fidelityfx/`; the
  signed DLLs are copied by CMake (`docs/versions.md`).
- **No FSR at all** (no loader, no provider, failed contexts): `off (FSR unavailable: <reason>)` and the
  plain resample at the same render size, without jitter or mip bias.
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

## HDR display output

Opt-in (`remaster.hdr` / `--remaster-hdr hdr10|scrgb`), Vulkan remaster frame only, Windows HDR on for the
monitor. Classic and the SDR remaster frame never ask for the colour-space extension.

- **Swapchain**: `VK_EXT_swapchain_colorspace` (instance) and `VK_EXT_hdr_metadata` (device) are enabled only
  when the remaster HDR setting is on at start. HDR10 = `A2B10G10R10_UNORM_PACK32` +
  `HDR10_ST2084_EXT`; scRGB = `R16G16B16A16_SFLOAT` + `EXTENDED_SRGB_LINEAR_EXT`. When the surface offers
  neither, or the remaster frame cannot start, the swapchain stays SDR (logged).
- **Display luminance**: `render/DisplayHdr.cpp` reads `IDXGIOutput6::GetDesc1` for the monitor the window
  is on (Min/Max/MaxFullFrame luminance, whether its colour space is HDR10). The peak is that MaxLuminance
  unless `remaster.hdr_peak` overrides it (1000 when the display reports nothing).
- **Levels** (settings, live in the calibration panel): paper white `remaster.hdr_paper_white` (default 200
  nits), peak `remaster.hdr_peak` (0 = reported), black floor `remaster.hdr_black` (default 0),
  `remaster.hdr_wide_gamut` (default off: Rec.709 values are mapped into the Rec.2020 container, so colours
  look as in SDR).
- **Scene curve** (`shaders/remaster_hdr.frag`): the scene target holds Classic display-referred values, 1.0 =
  SDR white. Decode with the sRGB EOTF (continued as a power curve above 1), multiply by paper white, then a
  max-RGB roll-off: identity up to the knee (min(paper white, 0.6 x peak)), above it an exponential
  shoulder that only reaches the peak at infinity. All three channels scale by one factor, so hue and
  saturation hold and no channel clips; Rec.709 to Rec.2020 is a convex mix, so the peak holds there too.
  Black floor: a linear lift (black + x (1 - black / peak)). Then PQ (HDR10) or nits / 80 (scRGB).
- **UI, HUD, movies**: with HDR output the UI pass (ImGui, the GUI painter, chargen previews, Bink frames)
  draws into an SDR layer (`B8G8R8A8_UNORM`, output size, cleared to transparent). The output pass
  linearises it, puts it at paper white and blends it over the scene in linear light. UI is never above
  paper white; the only full-screen high-nit content would be the scene itself.
- **Metadata**: `vkSetHdrMetadataEXT` with the content primaries (Rec.709, or Rec.2020 with wide gamut),
  D65, max luminance = peak, min = black floor, MaxCLL = peak, MaxFALL = the display's full-frame luminance.
- **Calibration**: `--remaster-hdr-calibrate` replaces the scene with a pattern (black-floor steps; a small
  10000-nit box with an inner square at the set peak; UI white next to scene white; six hue ramps from 0 to
  8x SDR white in linear light, through the real roll-off) and opens the "HDR calibration" panel at the top
  right (peak, paper white, black floor, wide gamut; Save writes `remaster.hdr_*` to settings.ini). The UI
  layer still composites over the pattern. On the AOC Q27G3XMN DXGI reports min 0.0007, peak 1068.1,
  full frame 240 nits.
- **FSR / frame generation**: FSR runs before the output pass on the display-referred scene (sRGB flag), so
  the HDR curve is applied once, after the upscale. Frame generation presents through FSR's swapchain,
  created from the same `VkSwapchainCreateInfoKHR` (format and colour space) and given the same HDR metadata.
- **Captures**: `--capture-camera` runs drop the developer ImGui panels but keep the remaster windows
  (options, HDR calibration, upscaler notice), so a fixed module + camera + `--fixed-dt` + `--frames` +
  `--screenshot` with a given option set reproduces any remaster screen.
- **Readback**: in HDR mode `--screenshot x.bmp` also writes `x.bmp.hdr.raw` (header `KHDR`, width, height,
  mode, then the swapchain words); the BMP is a paper-white-normalised sRGB preview.
- **With rm-post (AO, bloom, tone map)**: the scene target stays gamma-encoded with HDR output too (the
  world blends in the same space as Classic), so `VulkanPostFx::Settings::sceneGamma` stays 2.2: AO and
  bloom decode, work in linear light and re-encode, and the output pass decodes the result
  (`sceneNits`). With AO and bloom neutral the output pass sees the same values. The PBR Neutral tone map
  squeezes into 0..1 for SDR; with HDR output it stays off (logged "Remaster tonemap: off with HDR
  output"), because the output pass maps the scene to the display itself.
- **Tests**: `scripts/check_remaster_hdr.py` (PQ and scRGB decoded to nits: black floor, paper white, hue
  ramp chromaticity, highlight max <= peak on a fire scene, `--remaster-tonemap` bit-identical under HDR,
  AO + bloom change the HDR frame and stay <= peak, SDR path without a dump).

## Files

- `engine/src/render/RemasterSettings.{h,cpp}` — settings, parsing.
- `engine/src/render/VulkanFrame.{h,cpp}` — targets, jitter, history, resolve/compose.
- `engine/src/render/VulkanScene.{h,cpp}` — remaster pipelines (`enableRemaster`), the pass switch
  (`setRemasterPass`), per-mesh motion history (`bindMeshVertices`), `SceneMotion`.
- `engine/src/render/VulkanBackend.cpp` — `recordRemasterFrame`, `configureRemaster`.
- `engine/shaders/scene.{vert,frag}` (`#ifdef REMASTER`), `scene_rm.*.spv`, `remaster_compose.frag`.
- `engine/src/kotor/Particles.cpp` — `ParticleMesh::velocities`.
- `engine/src/render/VulkanFsr.{h,cpp}`, `engine/third_party/fidelityfx/` — the FSR API.
- `engine/src/render/DisplayHdr.{h,cpp}`, `engine/shaders/remaster_hdr.frag` — HDR output; `scripts/check_remaster_hdr.py`.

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
- **fsr** (each shot): `FSR 4 (ML)`, version 4.x, a full frame close to Classic; **sharpen**: sharpness 0.8 differs from 0; **fsr-missing**: `KOTOR_FSR_LOADER` at a missing
  file names the missing DLL, shows the notice and is byte-identical to the plain resample at the same ratio;
  **fsr-resize**.
  **fsr-fallback**: `KOTOR_FSR_FORCE_FALLBACK=1` gives `FSR 3.1.x (fallback: forced ...)` and the notice;
  **fsr-ui**: the options panel and the notice are on screen. The fsr checks require `FSR 4 (ML)`.
  They skip without the runtime DLLs (fail with `--require-fsr`).
- `--validate`: no validation messages beyond the one the screenshot readback itself causes in Classic
  too (it reads the presented image without acquiring it).
