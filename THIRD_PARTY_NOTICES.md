# Third-party notices

Attribution for code this project builds with, patches, or used as a reference. This file does
not license the project's own code; see `docs/LICENSE_PROPOSAL.md`. Pins and hashes are in
`docs/versions.md`. The licenses of the components built into the engine were checked against the pinned revisions
on 2026-11-21; re-check when a pin changes.

## Built into the engine

| Component | Source | Pinned revision | License | How it is used |
|---|---|---|---|---|
| SDL3 | https://github.com/libsdl-org/SDL | `829a65d769d935c4852f8159e964312c0957260a` | zlib | Fetched at configure time, linked |
| Vulkan-Headers | https://github.com/KhronosGroup/Vulkan-Headers | `6802bb4733b63ed5efd3adb308a6c885ef180ea1` | Apache-2.0 OR MIT | Fetched, headers only |
| volk | https://github.com/zeux/volk | `54fc0d7a72887cbfc5b030d26897b2b40ac53fb8` | MIT | Fetched, compiled in |
| Dear ImGui | https://github.com/ocornut/imgui | `c1aaac65e896a45f81f47a4d68f9959e0f86c859` | MIT | Fetched, compiled in |
| dr_mp3 (dr_libs) | https://github.com/mackron/dr_libs | vendored `engine/third_party/dr_libs/dr_mp3.h` | Public domain (Unlicense) OR MIT-0; text in `engine/third_party/dr_libs/LICENSE` | Vendored single header |
| AMD FidelityFX SDK (FSR) | https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK | `v2.4.0` | MIT; text in `engine/third_party/fidelityfx/LICENSE` | API headers vendored; on Windows the signed runtime DLLs are copied beside the executable (`KOTOR_FSR_RUNTIME`) |

## Built into the Rust engine

| Component | Source | Version | License | How it is used |
|---|---|---|---|---|
| windows (Windows bindings) | https://github.com/microsoft/windows-rs | 0.101.0 | MIT OR Apache-2.0, Copyright (c) Microsoft Corporation; texts in `forks/windows/` | Cut down and rewritten in `forks/windows`, see its `NOTES.md` |
| DirectX 12 Agility SDK | https://www.nuget.org/packages/Microsoft.Direct3D.D3D12 | 1.621.0 | Microsoft's licence, `LICENSE.txt` in the package; it lets programs ship `D3D12Core.dll` | `cargo xtask sdk` fetches it, and the build puts `D3D12Core.dll` into the folder `D3D12` beside the program |
| AMD Anti-Lag 2 SDK | https://github.com/GPUOpen-LibrariesAndSDKs/AntiLag2-SDK | `390aa4a8c8655d0ae6e90079db2c85e103a96da3` | MIT, Copyright (c) 2024 Advanced Micro Devices, Inc. | No code of it. `crates/ke-gpu/src/anti_lag.rs` calls the interface of AMD's driver that its header `ffx_antilag2_dx12.h` describes |

## Built into the Rust launcher

| Component | License | How it is used |
|---|---|---|
| Barlow font | SIL OFL 1.1; text in `launcher/assets/fonts/OFL.txt` | Embedded |
| Rust crates (`launcher/Cargo.toml`, `launcher/Cargo.lock`) | per crate; not reviewed here | Linked |

## Optional, not in the repository

| Component | Source | License | How it is used |
|---|---|---|---|
| FFmpeg (`avcodec`, `avformat`, `avutil`, `swscale`, `swresample`) | https://ffmpeg.org (BtbN Windows builds) | LGPL-2.1-or-later or GPL, depending on the build; the build pinned in `docs/versions.md` is a GPL one | Linked dynamically for Bink 1 decode when `KOTOR_FFMPEG_ROOT` is set; DLLs are copied beside the executable. See `docs/LEGAL_REVIEW.md` F3. |

## Patched, never shipped

| Component | Source | License | How it is used |
|---|---|---|---|
| nwnnsscomp (nwnexplorer) | https://github.com/virusman/nwnexplorer at `ead0f1762f5df9b88d5a0eb2726d68d457e80e48` | BSD-style, Copyright (c) 2002-2003 Edward T. Smith (see upstream file headers) | `tools/compiler/nwnnsscomp-historical.patch` is applied to an upstream checkout to build a local test oracle. The patch context contains upstream lines. |

## References and external oracles

Not copied into this repository and not linked into the engine.

| Component | Source | License | Role |
|---|---|---|---|
| bioware-kaitai-formats | https://github.com/OpenKOTOR/bioware-kaitai-formats | MIT | Format reference |
| PyKotor | https://github.com/OpenKOTOR/PyKotor | LGPL-3.0-or-later | External test oracle |
| xoreos, xoreos-tools | https://github.com/xoreos | GPL-3.0 | External process oracle; type tables consulted |
| KotOR.js | https://github.com/KobaltBlu/KotOR.js | GPL-3.0 | Type tables consulted |
| kotorblender | https://github.com/seedhartha/kotorblender | GPL-3.0 | External authoring tool |
| DeNCS / NCSDecomp | see `tools/README.md` | BSL 1.1 | Offline oracle |
| Ghidra | https://github.com/NationalSecurityAgency/ghidra | Apache-2.0 | Analysis tool; `tools/ghidra/*.java` are project-written scripts against its API |

Star Wars, Knights of the Old Republic and related names are trademarks of their owners. This
project is unofficial and is not affiliated with or endorsed by BioWare, Electronic Arts,
Lucasfilm, Disney or any platform holder.
