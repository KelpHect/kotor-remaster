# Shader toolchain and third-party evaluation

Build input pins and hashes are in [`docs/versions.md`](../../docs/versions.md). Presets are in `CMakePresets.json`.

## Shader toolchain

Every shipped module goes through `scripts/shaders.py`, gated in the build by `cmake/Shaders.cmake` (`ctest -L shaders`): glslc, spirv-val, spirv-opt and spirv-cross from the Vulkan SDK 1.4.363.0 (Apache-2.0), target Vulkan 1.4 / SPIR-V 1.6 with -Werror; clang-format 23 (LLVM, Apache-2.0 with LLVM exception); Radeon GPU Analyzer 2.15 (gfx1201, gfx1100) and 2.13 (gfx1030, the last with RDNA2) (MIT), external tools in `C:/dev-overflow/tools/rga*`. The outputs (shaders/*.spv, src/render/Vulkan*Shaders.h, ShaderManifest.h, ShaderInterface.h) are committed and must match a fresh build byte for byte.

## Ray tracing: third-party evaluation

No third-party code is vendored for ray tracing. The denoiser (SVGF-style temporal + a-trous) and the radiance cache (hash grid) are the engine's own, behind interfaces (`RemasterDenoiser`, `RemasterRadianceCache` in `src/render/VulkanRemaster.h`) that AMD's components can implement once they run on Vulkan. Details: [`docs/remaster/raytracing.md`](../../docs/remaster/raytracing.md).

| Component | Version | Licence | Vulkan | Decision |
|---|---|---|---|---|
| AMD FSR SDK: Ray Regeneration | 1.2.1 (FSR SDK 2.4) | MIT | No (DX12 only) | Target for `RemasterDenoiser` once on Vulkan |
| AMD FSR SDK: Radiance Caching | 0.9.0 preview (FSR SDK 2.4) | MIT | No (DX12 only) | Target for `RemasterRadianceCache` once on Vulkan |
| AMD FidelityFX Denoiser (shadows, reflections) | FidelityFX SDK 1.x | MIT | Yes | Not used; candidate for soft shadows |
| NVIDIA NRD | 4.x | NVIDIA RTX SDKs licence (proprietary) | Yes | Rejected: not permissive |
