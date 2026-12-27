# fsr-sys

The narrow bridge to AMD's upscaler FSR for Direct3D 12. `ke-gpu` puts a safe interface over it (`Upscaler`), and the
Remaster's stage `remaster/fsr.rs` uses that.

## Getting the libraries

    cargo xtask fsr

This fetches two files of the FidelityFX SDK 2.4.0 from AMD's repository
(`GPUOpen-LibrariesAndSDKs/FidelityFX-SDK`, tag `v2.4.0`, commit `7539ae8b6568ad29ed78a753404351daf3b5cca7`, folder
`Kits/FidelityFX`) into `.cache/fsr` and refuses them with another hash:

| File | SHA-256 |
|---|---|
| `amd_fidelityfx_loader_dx12.dll` | `e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb` |
| `amd_fidelityfx_upscaler_dx12.dll` | `aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace` |
| `license.md` | `32357259b965d6a8001e9e508ba60eda6034027c5923a7d226ffbaff813c2bfb` |

They are signed by AMD, which FSR 4 needs. Nothing is linked: the program loads them when somebody chooses FSR, and does
without when they are missing. Then our own filter takes over, and the log says so.

## Licence

The headers are under the MIT licence; `src/raw.rs` describes the types that we use in Rust, no line of them is copied. The
libraries may be passed on in binary form, free of charge, if `license.md` goes with them. Taking them apart is forbidden. So
a release that has the two libraries beside the program also has `license.md`.

## Versions

The library says which versions run on a card, and we take the newest: FSR 4 on cards that can run it, or else FSR 3.1. The
software adapter runs 3.1.
