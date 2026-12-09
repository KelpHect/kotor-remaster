# Remaster image quality (rm-post): textures, MSAA, anisotropy, AO, bloom, tone map

Status: on `lane/rm-post` (S16-01, S16-03, S16-04). It is built on the rm-frame foundation
([frame.md](frame.md)). Evidence: [docs/evidence/s16/](../evidence/s16/README.md).

## The rule

Every option is off by default, and each one is opt-in on its own. With all of them off, the Vulkan
frame is recorded by the Classic code: no extra pipeline, sampler, image or device feature is created.
The gate checks this byte for byte. GL and the null backend ignore every option.

## Settings

The options are fields of `RemasterSettings` (`engine/src/render/RemasterSettings.h`). They are read
from settings.ini (`remaster.*`) and from the command line (`--remaster-*`) by the same code as
rm-frame's. Device-level choices are made when the backend starts.

| settings.ini | command line | needs the remaster frame | meaning |
|---|---|---|---|
| `remaster.hires_textures=DIR` | `--remaster-hires-textures DIR` | no | external high-res texture cache (S16-01) |
| `remaster.msaa=N` | `--remaster-msaa N` | no (Classic frame only) | multisampled world pass (S16-03) |
| `remaster.anisotropy=N` | `--remaster-anisotropy N` | no | anisotropic scene texture filtering (S16-03) |
| `remaster.ao=1` | `--remaster-ao` | yes | ground-truth AO from the scene depth (S16-04) |
| `remaster.ao_radius` / `ao_strength` | `--remaster-ao-radius m` / `--remaster-ao-strength k` | | 1 m / 1.0 |
| `remaster.bloom=1` | `--remaster-bloom` | yes | energy-conserving bloom (S16-04) |
| `remaster.bloom_intensity` / `bloom_knee` | `--remaster-bloom-intensity k` / `--remaster-bloom-knee k` | | 0.2 / 0.8 (share spread / threshold, linear luma; knee 0 = threshold-free) |
| `remaster.tonemap=1` | `--remaster-tonemap` | yes | highlight compression (PBR Neutral curve) for SDR output |
| — | `--remaster-post-fallback a,b` | | tests: act as a device without msaa, anisotropy, ao, bloom or tonemap |

Textures, MSAA and anisotropy change the world pass itself, so they also work in the Classic frame.
AO, bloom and the tone map run on the remaster frame's HDR scene target. If they are requested without
`remaster.enabled`, they do nothing, and the frame stays Classic byte for byte.

## S16-01 high-res texture cache

`kotor::TextureCache` (`engine/src/kotor/TextureCache.{h,cpp}`).

- **Where it applies.** Replacements are taken at the Vulkan texture upload (`VulkanScene::addTexture`).
  The data layer, the GL backend and every CPU-side use of a texture (TXI, alpha decisions, envmap and
  bump lookups) still see the shipped texture.
- **The folder.** It must lie outside the game install. A folder inside the install is refused, and the
  install is never written. The folder is searched recursively by lower-case resref (the file stem). If
  a resref appears in more than one folder, the first in sorted path order wins. If one folder holds
  several formats, the order is tpc, then tga, then png.
- **What is kept.** The shipped TXI, wrap/clamp flags, alpha decision, procedure type and animation
  (cycle) layout all stay.
- **Alpha.** A replacement for an opaque texture is forced opaque. A grey replacement for a converted
  bump map is converted with `heightToNormal`, using `bumpmapscaling` × the size ratio and the shipped
  cycle cells.
- **Orientation.** TGA and TPC follow the shipped file-order rule. PNG (decoded by SDL) is oriented by
  comparing it with the shipped texels.
- **Refusals.** Each refusal is deterministic and logged once. A replacement is refused if:
  - it cannot be decoded;
  - it is larger than 8192 on a side;
  - it is smaller than the shipped texture;
  - its aspect ratio differs from the shipped texture;
  - the shipped texture has alpha and the replacement is opaque;
  - the shipped texture is a procedural `arturo` or `water` texture.

  A refused replacement means the shipped texture is used.
- **Memory.** Decoded replacements stay in a 1 GiB LRU across scene uploads.
- **Summary.** At exit the engine logs `hires textures: replaced N refused M decoded D resident X MiB`.

## S16-03 MSAA and anisotropy

- **MSAA, the pass.** The world pass draws into multisampled colour and depth/stencil. It resolves into
  the swapchain image (average) and into the single-sample scene depth/stencil (sample zero). Every
  later pass then runs single-sample as in Classic: speed blur, distortion, video effect, previews, UI
  and the stencil probe.
- **MSAA, pipelines.** There are MSAA variants of the scene pipelines and the stencil shadow pipelines.
- **MSAA, fallback.** If the device lacks the requested count, the engine uses the largest it has. It
  logs `Remaster MSAA: requested Nx, using Mx`.
- **MSAA and the remaster frame.** With the remaster frame on, MSAA is not used: its anti-aliasing is
  the upscaler (FSR native AA at scale 1).
- **Anisotropy.** The device feature `samplerAnisotropy` is enabled only when anisotropy is requested
  and the device has it. Anisotropy applies to the scene texture samplers only (UI and fonts stay
  Classic), clamped to `maxSamplerAnisotropy`. The engine logs `Remaster anisotropy: requested Nx,
  using Mx`.

## S16-04 AO, bloom, tone map

`VulkanPostFx` (`engine/src/render/VulkanPostFx.{h,cpp}`, shaders `engine/shaders/post_*`; the SPIR-V
is embedded by `scripts/shaders.py update`).

It runs in `VulkanBackend::recordRemasterFrame`:

- after the scene pass and the Classic post passes on the HDR target;
- before `VulkanFrame::resolve`, which is the upscaler or compose and then the output stage;
- at render resolution.

During the pass the scene depth is read in `DEPTH_STENCIL_READ_ONLY_OPTIMAL`.

Under an upscaler (FSR), the effects run at render resolution on the jittered frame, before FSR. For
example, render is 853x480 for a 1280x720 output at the quality preset. FSR then accumulates them like
the rest of the scene. They use no history of their own: AO noise is a fixed pattern of the pixel
position, and the bloom has no temporal filter. So there is nothing to reset on a camera cut, and the
camera-cut fix in rm-frame does not change them.

**Linear light.** The HDR scene target stores the Classic shader output gamma-encoded ("HDR scene
colour" in frame.md). AO, bloom and the tone map work on linear light, using
`linear = stored^2.2` and back (`VulkanPostFx::Settings::sceneGamma`). When rm-frame makes the scene
target linear, `sceneGamma` becomes 0 and nothing else changes.

**AO.** Ground-truth AO in the GTAO formulation: 3 slices per pixel, rotated by interleaved gradient noise of the
pixel position (no frame index, so it is deterministic), each with a horizon search on both sides.

- It is computed from the scene depth into an R8 visibility target.
- A sample occludes only above 10 cm (+0.5 % of its distance) over the tangent plane, so a small step between two
  terrain meshes draws a fainter line (unk_m41aa's beach still shows one with `--remaster-ao`; the traced AO does not).
- A depth-aware 5x5 blur follows.
- The scene is multiplied by `visibility^strength` in linear light. On the encoded target this is a
  multiply by `visibility^(strength/2.2)`.
- AO fades out between 40 and 80 m.

AO only darkens.

**Bloom.** This is not the old thresholded "HDR bloom":

- The chain is a half-resolution RGBA16F mip chain of up to 6 levels.
- The first downsample decodes the scene to linear light and uses a 13-tap filter. Its five groups are
  weighted by a normalised Karis average.
- A threshold (`bloom_knee`, linear luma, default 0.8) with a quadratic soft knee from half to 1.5 times it: only
  light above it (light strips, lamps, specular highlights) enters the chain. Threshold-free (knee 0, the old
  default at intensity 0.04), every lit wall veiled the dark corners: in linear light 4 % of the scene's mean lifted
  black to about 20/255 once encoded (lane blacks measured p1 21 -> 17 on end_m01ab from bloom alone).
- The upsample is a 3x3 tent blended with a constant: `level = mix(level, tent(next), 0.7)`.
- The composite moves the light: with a threshold `linear += intensity x (bloom - linear x share)`, where `share`
  is this pixel's part above the threshold, so the spread light leaves its source (intensity 0.2 by default);
  threshold-free `linear = mix(linear, bloom, intensity)`.

Each step is a convex combination of blurred copies of the scene, so no light is added. The gate checks
that the mean level stays put.

**Tone map.** The highlight compression of Khronos PBR Neutral, in the composite pass, for SDR output
only. It is the identity below 0.76 (linear). Above that, highlights are compressed into 0..1 with slight
desaturation. PBR Neutral's black offset (-0.04, meant for PBR base colours) is left out, so Classic
colours below the knee stay as they are. The HDR output stage (rm-frame, HDR10/scRGB) maps linear light
to the display itself and leaves this off.

**Fallback.** If the effects cannot be built, or if `--remaster-post-fallback` names them, the remaster
frame runs without them. The engine logs `Remaster AO|bloom|tonemap: requested on, using on|off`.

## Sources and licences

The code is written for this project. These published methods were reimplemented from their papers or
specifications; no third-party code was copied:

- **GTAO.** Jimenez et al., "Practical Real-Time Strategies for Accurate Indirect Occlusion", SIGGRAPH
  2016. Intel's XeGTAO, MIT, was used as a reading reference for the formulation.
- **Bloom.** Jimenez, "Next Generation Post Processing in Call of Duty: Advanced Warfare", SIGGRAPH 2014
  (13-tap downsample, tent upsample, Karis average).
- **Tone map.** Khronos PBR Neutral tone mapper (Khronos Group specification; its reference code is
  Apache-2.0).
- **PNG decoding** for texture replacements uses SDL3's `SDL_LoadPNG` (zlib licence), which is already a
  dependency.

## Captures for comparisons

`scripts/capture_remaster_compare.py` makes deterministic Classic vs remaster images. For each shot it
fixes:

- the module (or a save with `--load`);
- the camera (`--capture-camera entry` or `x,y,z,lx,ly,lz,fov`);
- the clock (`--fixed-dt`, `--frames`).

It then runs each option set: classic, msaa4, anisotropy16, hires, remaster, remaster_ao,
remaster_bloom, remaster_tonemap, fsr_quality, all and fsr_quality_all. For each set it writes a PNG, a
side-by-side PNG against Classic (and against the remaster frame for AO, bloom and tone map), and a
`manifest.tsv` with the exact command line of every image.

The same command gives the same bytes; the gate checks this per feature. Images go only under `--out`,
which is refused inside the install, and they are never committed.

## Tests

`scripts/check_remaster_post.py` (ctest `kotor_remaster_post_vulkan`) uses hidden Vulkan windows and
saves the last frame of a fixed clock. See [docs/evidence/s16/](../evidence/s16/README.md) for the
matrix and the numbers. `kotor_formats` holds the texture cache unit tests.

## Open

- AO is applied after the whole scene. Blended and additive surfaces keep their light by the reactive mask
  (frame.md), but the depth AO reads is the nearest surface that writes depth, a blended one included, and AO
  still darkens emissive surfaces. A pre-transparency AO needs a split of the remaster scene pass.
- The texture cache does not read DDS/BCn files. It does not replace UI or font textures (GUI textures
  go through a different upload).
- settings.ini holds the options. The options screens do not show them yet.
- MSAA inside the remaster frame (multisampled HDR, motion and reactive targets) is not done; FSR
  covers anti-aliasing there.

## Capture depth of field (lane/cinema)

Capture tooling for the blog video, not a player option: the input-script line `dof <focus|track> <f-number>`
(`engine/src/app/Cinema.h`) turns it on, and nothing is built until then. `VulkanDof`
(`engine/src/render/VulkanDof.{h,cpp}`, shaders `engine/shaders/dof_*`) runs inside `VulkanPostFx::record`,
after AO and before bloom and the tone map, at render resolution, before FSR (with no other post effect on,
it runs alone at the same point). After FSR there is no depth, and the tone map is already in this chain, so
this is the one place where "before the tone map" holds. Bloom then blooms the defocused image, as a lens does.

- Thin-lens circle of confusion from the scene depth; the focal length follows the vertical field of view on
  a 24 mm sensor, so f-numbers mean what they do on a full-frame camera.
- Half-resolution prefilter (nearest of four depths), a 48-tap golden-angle gather sorted by signed CoC (no
  halo around a sharp subject, near-field blur spreads over what is behind it), and a full-resolution
  composite that leaves in-focus pixels untouched.
