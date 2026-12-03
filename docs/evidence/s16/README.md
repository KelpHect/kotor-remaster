# Sprint 16 evidence: rm-post (S16-01, S16-03, S16-04, S16-05)

**Lane:** `lane/rm-post`, built on rm-frame `4bfb721`.
**Design:** [docs/remaster/post.md](../../remaster/post.md).
**Run:** 2026-12-03 on Windows 11, AMD Radeon RX 9070 XT, Vulkan.
**Install:** a read-only KotOR install.

**Files in this folder (text only; no game screenshots):**

| file | content |
|---|---|
| `rm-post-gate.log` | every check line of `scripts/check_remaster_post.py` (ctest `kotor_remaster_post_vulkan`) |
| `rm-post-budget.tsv` | GPU time per frame for each option set at 2560x1440 (`--budget`) |
| `rm-post-ctest.log` | the Classic parity set and `kotor_remaster_frame_vulkan`: 7/7 passed |

## Option matrix

All options are off by default. "Classic bytes" means a hidden-window readback that is byte-identical
to a run without the option.

| option | settings.ini / CLI | needs remaster frame | off | on | forced fallback | GL |
|---|---|---|---|---|---|---|
| high-res textures | `remaster.hires_textures` / `--remaster-hires-textures` | no | Classic bytes | replacements reach the frame | cache inside the install refused: Classic bytes | Classic bytes |
| MSAA | `remaster.msaa` / `--remaster-msaa` | no (Classic frame only) | Classic bytes | differs, deterministic | Classic bytes, logs `using 1x` | Classic bytes |
| anisotropy | `remaster.anisotropy` / `--remaster-anisotropy` | no | Classic bytes | differs, deterministic | Classic bytes, logs `using 1x` | Classic bytes |
| AO | `remaster.ao` / `--remaster-ao` | yes | remaster-frame bytes | differs, deterministic, only darkens | remaster-frame bytes, logs `using off` | Classic bytes |
| bloom | `remaster.bloom` / `--remaster-bloom` | yes | remaster-frame bytes | differs, deterministic, mean level kept | remaster-frame bytes, logs `using off` | Classic bytes |
| tone map | `remaster.tonemap` / `--remaster-tonemap` | yes | remaster-frame bytes | identity below the knee, deterministic | remaster-frame bytes, logs `using off` | Classic bytes |

**Without the remaster frame.** AO, bloom and the tone map requested without the remaster frame leave
Classic bytes.

**Under FSR (quality preset).** The post effects run at render resolution (853x480 for a 720p output).
They change the frame, log `using on`, and add no engine validation messages. Two runs of the same
command gave byte-identical frames.

## Gate results

The run had 94 checks, 0 failures, and two shots:

- `grass_sky`: `danm13`, entry camera;
- `env_map`: `lev_m40aa`, entry camera.

Both shots use 90 frames at a fixed dt of 1/60, 1280x720, on a hidden window.

| check | grass_sky | env_map |
|---|---|---|
| MSAA 4x vs Classic (mean abs diff, share of pixels) | 0.286, 3.6% | 0.220, 3.6% |
| anisotropy 16x vs Classic | 1.920, 52.1% | 0.554, 26.3% |
| textures replaced (2x copies of the shipped texels) | 180 / 180 | 120 / 121 |
| 2x copies vs Classic (resampling only) | 0.749 | 1.311 |
| tinted copies vs Classic (they reach the frame) | 56.1 | 116.2 |
| AO vs remaster frame; mean level | 0.607; 81.86 -> 81.25 | 1.796; 44.76 -> 42.97 |
| bloom vs remaster frame; mean level | 0.426; 81.86 -> 82.04 | 0.667; 44.76 -> 45.30 |
| tone map vs remaster frame | 0.033 (9.5% px, rounding) | 0.325 (7.9% px) |
| AO + bloom + tone map under FSR vs FSR alone | 0.845 | 2.677 |
| resize to 960x540 mid-run, every option on | ok | ok |
| validation messages: Classic / every Classic-frame option | 1 / 1 | 1 / 1 |
| validation messages: remaster / remaster + AO, bloom, tone map | 1 / 1 | 1 / 1 |
| engine validation messages: FSR / FSR + post | 0 / 0 | 0 / 0 |

The one validation message is the screenshot readback; Classic reports it too.

The checked bloom energy budget is that the mean frame level moves by less than 2 of 255. The measured
moves are +0.18 and +0.54.

## Frame-time budget

GPU time per frame from timestamps around the whole command buffer (`--gpu-times`):

- 2560x1440, uncapped, vsync off;
- 600 frames with a static camera, the first 60 skipped;
- milliseconds, median (p95).

| option set | grass_sky | env_map |
|---|---|---|
| Classic | 1.35 (1.71) | 1.68 (2.75) |
| MSAA 2x | 1.36 (1.51) | 1.61 (1.93) |
| MSAA 4x | 1.49 (1.67) | 1.63 (2.01) |
| MSAA 8x | 2.06 (2.24) | 2.13 (2.64) |
| anisotropy 16x | 1.37 (1.70) | 1.60 (1.94) |
| high-res 2x textures | 1.47 (2.04) | 1.52 (2.02) |
| MSAA 4x + aniso 16x + high-res | 1.46 (1.60) | 1.70 (2.37) |
| remaster frame (scale 1) | 1.37 (1.60) | 1.93 (2.73) |
| + AO | 2.44 (2.72) | 3.51 (4.37) |
| + bloom | 1.97 (2.49) | 2.33 (3.21) |
| + tone map | 1.53 (1.81) | 2.07 (2.73) |
| + AO + bloom + tone map + aniso 16x + high-res | 2.68 (2.88) | 3.80 (5.04) |
| FSR quality (render 1706x960) | 2.25 (2.51) | 3.34 (5.01) |
| FSR quality + AO + bloom + tone map | 2.79 (3.01) | 3.35 (4.03) |

**Reading the table**

- **Costs at 1440p.** Roughly, the costs over their baselines are:
  - AO: +1.1 to 1.6 ms;
  - bloom: +0.4 to 0.6 ms;
  - tone map: +0.15 ms (one copy and one full-screen pass);
  - MSAA 8x: +0.45 to 0.7 ms.
- **Anisotropy and high-res textures** are within the run-to-run noise.
- **Cost under FSR.** The post effects cost less under FSR because they run at render resolution.
- **Most expensive set.** Everything on, at native resolution, stays under 4 ms median on this GPU.

**Caveats**

- **Concurrent GPU load.** Other lanes ran GPU tests on the same machine during the measurements, so
  differences below about 0.2 ms are noise. Some rows are faster than Classic for that reason.
- **The env_map MSAA 8x row** comes from a rerun. The run inside the budget hit `VK_ERROR_DEVICE_LOST`
  at the end. That failure coincided with a system-wide GPU watchdog reset (Windows LiveKernelEvent 141)
  while another lane's GPU test was running. The same configuration passed twice in isolation.
- **An earlier gate run** had one device loss, in `env_map` FSR + post. It also coincided with an
  LiveKernelEvent 141, and it passed in 5 isolated reruns and in the full gate rerun recorded here.

## Classic parity

**Classic parity tests.** These stayed unchanged and pass: `kotor_formats` (with the texture cache and
settings unit tests), `kotor_backend_parity_vulkan`, `kotor_texture_wrap_gl`, `kotor_texture_wrap_vulkan`,
`kotor_chargen_preview_vulkan`, `kotor_new_game_flow_vulkan`, and rm-frame's
`kotor_remaster_frame_vulkan`.

**Install.** The install is only read. The texture cache refuses a folder inside it, and the gate
checks that refusal.

## Reproducible captures for comparisons

`scripts/capture_remaster_compare.py` writes Classic vs remaster PNGs for each option set, with
side-by-side images and a manifest of the exact command lines. Each shot fixes the module or save, the
camera and the clock. Each image is deterministic: the gate's "deterministic" checks run the same
command twice and compare bytes.

Example:

```
python engine/scripts/capture_remaster_compare.py --exe <build>/kotor_engine.exe --install <game> \
    --out <folder outside the repo> --width 2560 --height 1440 [--hires <pack>] \
    [--shot "name=--module danm13 --capture-camera x,y,z,lx,ly,lz,fov --frames 120"]
```

Captures are not committed.

## Open items

- **AO placement.** AO is applied after blended and emissive surfaces. A split remaster scene pass
  would fix this.
- **Texture coverage.** There is no DDS/BCn input, and UI and font textures are not replaced.
- **MSAA inside the remaster frame.** It is not done; the upscaler is the anti-aliasing there.
- **Options screens.** They do not show the rm-post options yet. settings.ini and the command line do.
- **Gate S16 item 3** reads "GL and Vulkan". The lane brief makes the remaster Vulkan-only, so GL stays
  Classic and the gate checks that.
- **HDR output.** The HDR10/scRGB output stage belongs to rm-frame; it should leave the SDR tone map
  off. The post code assumes a gamma 2.2 scene target until rm-frame makes it linear
  (`VulkanPostFx::Settings::sceneGamma`).
