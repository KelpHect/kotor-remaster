#!/usr/bin/env python3
"""The shader toolchain: every shader the engine ships, built, checked and gated like compiled code.

One table (MODULES) names every shipped SPIR-V module: its GLSL source, defines and where it goes (a .spv
file the runtime loads from shaders/, or an array in a generated header). Every step fails on any finding.

    shaders.py generate --out DIR    compile every module (glslc, Vulkan 1.4 / SPIR-V 1.6, -Werror) into DIR,
                                     with the headers, the SHA-256 manifest and the interface header
    shaders.py check --out DIR       generate, then fail unless the committed outputs are byte-identical
                                     (the committed .spv and headers are a lockfile: reproducible from source)
    shaders.py update                generate and write the outputs into the tree (after editing a shader)
    shaders.py validate --out DIR    spirv-val (the validation layer's flags) and spirv-opt --validate-after-all
    shaders.py reflect --out DIR     every module's descriptor sets, bindings, types, counts, block sizes,
                                     strides and push constants against shaders/interface.json
                                     (reflect --write records a reviewed change)
    shaders.py lint                  the GLSL rules (see LINT below)
    shaders.py format [--fix]        clang-format check of the GLSL sources (shaders/.clang-format)
    shaders.py rga --out DIR         Radeon GPU Analyzer offline compile for gfx1201/gfx1100/gfx1030, with a
                                     register / scratch / spill report and gate

Tools: the Vulkan SDK (glslc, spirv-val, spirv-opt, spirv-cross) from VULKAN_SDK or PATH, clang-format from
PATH or LLVM, rga from KOTOR_RGA or C:/dev-overflow/tools/rga. The committed outputs were made with the SDK
named in shaders/shader_manifest.json; another SDK version makes `check` fail with that message.
"""
from __future__ import annotations

import argparse
import concurrent.futures
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ENGINE = Path(__file__).resolve().parent.parent
SHADERS = ENGINE / "shaders"
RENDER = ENGINE / "src" / "render"
MANIFEST = SHADERS / "shader_manifest.json"
INTERFACE = SHADERS / "interface.json"

# The compile target: the engine requires a Vulkan 1.3+ device (VulkanBackend), so SPIR-V 1.6.
TARGET = ["--target-env=vulkan1.4", "--target-spv=spv1.6"]
# The Classic renderer's modules stay at SPIR-V 1.5: from 1.6 glslang turns `discard` into
# OpDemoteToHelperInvocation (a capability, a device feature, and execution that continues as a helper),
# where Classic's retail-faithful path needs OpKill and nothing beyond core Vulkan 1.0 capabilities.
CLASSIC = {"scene.vert", "scene.frag", "effect.vert", "effect.frag", "shadow.vert", "shadow.frag", "ui.vert",
           "ui.frag"}
CLASSIC_TARGET = ["--target-env=vulkan1.4", "--target-spv=spv1.5"]
# The remaster's fragment shaders that discard (scene_rt.frag, gbuffer.frag) stay at SPIR-V 1.6: discard is a
# demote, and the helper runs on so its quad's derivatives stay defined. No fragment or vertex shader may
# declare RayQueryKHR (check_capabilities): rays run only from compute (lane rm-audit, 4 Dec: any frame drawn
# with a ray query in scene_rt.frag hung the RX 9070 XT, even with no query executed).


def target_of(name: str) -> list[str]:
    return CLASSIC_TARGET if name in CLASSIC else TARGET
# What the validation layer passes to spirv-val (VK_LAYER_KHRONOS_validation, Vulkan 1.4 device).
VAL_FLAGS = ["--relax-block-layout", "--uniform-buffer-standard-layout", "--scalar-block-layout",
             "--allow-localsizeid", "--target-env", "vulkan1.4"]

# (module, source under shaders/, defines, sink). Sink: ("file", name) -> shaders/<name>, loaded at run time;
# ("header", Header.h, symbol) -> src/render/<Header.h>.
MODULES: list[tuple[str, str, list[str], tuple]] = [
    ("scene.vert", "scene.vert", [], ("file", "scene.vert.spv")),
    ("scene.frag", "scene.frag", [], ("file", "scene.frag.spv")),
    ("scene_rm.vert", "scene.vert", ["REMASTER"], ("file", "scene_rm.vert.spv")),
    ("scene_rm.frag", "scene.frag", ["REMASTER"], ("file", "scene_rm.frag.spv")),
    ("scene_relight.frag", "scene.frag", ["REMASTER", "RELIGHT"], ("file", "scene_relight.frag.spv")),
    ("scene_nature.vert", "scene.vert", ["REMASTER", "NATURE"], ("file", "scene_nature.vert.spv")),
    ("scene_rm_nature.frag", "scene.frag", ["REMASTER", "NATURE"], ("file", "scene_rm_nature.frag.spv")),
    ("scene_relight_nature.frag", "scene.frag", ["REMASTER", "RELIGHT", "NATURE"], ("file", "scene_relight_nature.frag.spv")),
    ("effect.vert", "effect.vert", [], ("file", "effect.vert.spv")),
    ("effect.frag", "effect.frag", [], ("file", "effect.frag.spv")),
    ("remaster_compose.frag", "remaster_compose.frag", [], ("file", "remaster_compose.frag.spv")),
    ("remaster_hdr.frag", "remaster_hdr.frag", [], ("file", "remaster_hdr.frag.spv")),
    # Lane holo (docs/remaster/scifi.md): the sci-fi energy surfaces (saber blades, holograms, force fields, screens).
    ("energy.vert", "energy.vert", [], ("file", "energy.vert.spv")),
    ("energy.frag", "energy.frag", [], ("file", "energy.frag.spv")),
    ("energy_overlay.frag", "energy.frag", ["ENERGY_OVERLAY"], ("file", "energy_overlay.frag.spv")),
    ("shadow.vert", "shadow.vert", [], ("header", "VulkanShadowShaders.h", "kShadowVertSpv")),
    ("shadow.frag", "shadow.frag", [], ("header", "VulkanShadowShaders.h", "kShadowFragSpv")),
    ("ui.vert", "ui.vert", [], ("header", "VulkanUiShaders.h", "kUiVertSpv")),
    ("ui.frag", "ui.frag", [], ("header", "VulkanUiShaders.h", "kUiFragSpv")),
    ("post_fullscreen.vert", "post_fullscreen.vert", [], ("header", "VulkanPostFxShaders.h", "kPostFullscreenVertSpv")),
    ("post_gtao.frag", "post_gtao.frag", [], ("header", "VulkanPostFxShaders.h", "kPostGtaoFragSpv")),
    ("post_gtao_apply.frag", "post_gtao_apply.frag", [], ("header", "VulkanPostFxShaders.h", "kPostGtaoApplyFragSpv")),
    ("post_bloom_down.frag", "post_bloom_down.frag", [], ("header", "VulkanPostFxShaders.h", "kPostBloomDownFragSpv")),
    ("post_bloom_up.frag", "post_bloom_up.frag", [], ("header", "VulkanPostFxShaders.h", "kPostBloomUpFragSpv")),
    ("post_composite.frag", "post_composite.frag", [], ("header", "VulkanPostFxShaders.h", "kPostCompositeFragSpv")),
    ("dof_prefilter.frag", "dof_prefilter.frag", [], ("header", "VulkanDofShaders.h", "kDofPrefilterFragSpv")),
    ("dof_gather.frag", "dof_gather.frag", [], ("header", "VulkanDofShaders.h", "kDofGatherFragSpv")),
    ("dof_composite.frag", "dof_composite.frag", [], ("header", "VulkanDofShaders.h", "kDofCompositeFragSpv")),
]
_RT = [
    ("kRmSceneTracedFragSpv", "scene_rt.frag", ["RM_TRACED"]),
    ("kRmSceneShadowMapFragSpv", "scene_rt.frag", ["RM_SHADOW_MAP"]),
    ("kRmGBufferFragSpv", "gbuffer.frag", []),
    ("kRmGBufferTracedFragSpv", "gbuffer.frag", ["RM_TRACED"]),
    ("kRmGBufferMirrorFragSpv", "gbuffer.frag", ["RM_MIRROR"]),
    ("kRmShadowsCompSpv", "rt_shadows.comp", []),
    ("kRmReflectionsCompSpv", "rt_reflections.comp", []),
    ("kRmReflTemporalCompSpv", "rt_refl_temporal.comp", []),
    ("kRmReflAtrousCompSpv", "rt_refl_atrous.comp", []),
    ("kRmAoCompSpv", "rt_ao.comp", []),
    ("kRmGiCompSpv", "rt_gi.comp", []),
    ("kRmGiPoolCompSpv", "rt_gi.comp", ["GI_POOL"]),
    ("kRmEmissiveCompSpv", "rt_emissive.comp", []),
    ("kRmCacheResolveCompSpv", "rc_resolve.comp", []),
    ("kRmDenoiseTemporalCompSpv", "dn_temporal.comp", []),
    ("kRmDenoiseAtrousCompSpv", "dn_atrous.comp", []),
    ("kRmCompositeVertSpv", "composite.vert", []),
    ("kRmCompositeFragSpv", "composite.frag", []),
    ("kRmShadowMapVertSpv", "shadowmap.vert", []),
    ("kRmShadowMapFragSpv", "shadowmap.frag", []),
    ("kPtPrimaryCompSpv", "pt_primary.comp", []),
    ("kPtDiCompSpv", "pt_di.comp", []),
    ("kPtIndirectCompSpv", "pt_indirect.comp", []),
    ("kPtGiCompSpv", "pt_gi.comp", []),
    ("kPtAccumulateCompSpv", "pt_accumulate.comp", []),
    ("kPtPhotonsCompSpv", "pt_photons.comp", []),
    ("kPtCausticCompSpv", "pt_caustic.comp", []),
    ("kPtOutputCompSpv", "pt_output.comp", []),
    ("kPtCompositeFragSpv", "pt_composite.frag", []),
]
for _symbol, _source, _defines in _RT:
    _name = "rt/" + _source + ("." + _defines[0].lower() if _defines else "")
    MODULES.append((_name, "rt/" + _source, _defines, ("header", "VulkanRemasterShaders.h", _symbol)))
# Lane nature (docs/remaster/nature.md): the traced scene build with the grass and foliage light terms.
MODULES.append(("rt/scene_rt.frag.rm_traced_nature", "rt/scene_rt.frag", ["RM_TRACED", "NATURE"],
                ("header", "VulkanRemasterShaders.h", "kRmSceneTracedNatureFragSpv")))
# The remaster atmosphere (lane atmos, docs/remaster/atmosphere.md): the sun shadow map, the volumetric haze and
# the per-scene lighting composite.
MODULES += [
    ("atmos_shadow.vert", "atmos_shadow.vert", [], ("header", "VulkanAtmosShaders.h", "kAtmosShadowVertSpv")),
    ("atmos_shadow.frag", "atmos_shadow.frag", [], ("header", "VulkanAtmosShaders.h", "kAtmosShadowFragSpv")),
    ("atmos_march.comp", "atmos_march.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosMarchCompSpv")),
    ("atmos_temporal.comp", "atmos_temporal.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosTemporalCompSpv")),
    ("atmos_skyview.comp", "atmos_skyview.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosSkyviewCompSpv")),
    ("atmos_composite.frag", "atmos_composite.frag", [], ("header", "VulkanAtmosShaders.h", "kAtmosCompositeFragSpv")),
    # Lane worlds (docs/remaster/atmosphere.md "Worlds"): the colour-match measurements, the far terrain, the
    # volumetric clouds and their shadow map.
    ("atmos_measure.comp", "atmos_measure.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosMeasureCompSpv")),
    ("atmos_resolve.comp", "atmos_resolve.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosResolveCompSpv")),
    ("atmos_far.comp", "atmos_far.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosFarCompSpv")),
    ("atmos_clouds.comp", "atmos_clouds.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosCloudsCompSpv")),
    ("atmos_cloudshadow.comp", "atmos_cloudshadow.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosCloudshadowCompSpv")),
    # Lane clouds: the tileable Perlin-Worley and Worley noise volumes the clouds sample (built once).
    ("atmos_cloudnoise.comp", "atmos_cloudnoise.comp", [], ("header", "VulkanAtmosShaders.h", "kAtmosCloudnoiseCompSpv")),
]
# Remaster relight mode (lane relight, docs/remaster/relight.md): the key light's cascaded shadow map. The lit scene
# itself is scene_relight.frag above.
MODULES += [
    ("relight_shadow.vert", "relight_shadow.vert", [], ("header", "VulkanRelightShaders.h", "kRelightShadowVertSpv")),
    ("relight_shadow.frag", "relight_shadow.frag", [], ("header", "VulkanRelightShaders.h", "kRelightShadowFragSpv")),
]

# Remaster effects (lane vfx, docs/remaster/vfx.md): the heat haze pass and the particle fragment shader the scene
# pipelines take for retail's emitters (soft, lit, billowing, emissive).
MODULES += [
    ("heat_haze.frag", "heat_haze.frag", [], ("header", "VulkanVfxShaders.h", "kHeatHazeFragSpv")),
    ("vfx_particle.frag", "vfx_particle.frag", [], ("header", "VulkanVfxShaders.h", "kVfxParticleFragSpv")),
]

# Remaster water (lane water, docs/remaster/water.md): the shaded surface, its depth, and its ray tracing G-buffer and
# mirror layer records. The vertex stage is post_fullscreen.vert.
MODULES += [
    ("water.frag", "water.frag", [], ("header", "VulkanWaterShaders.h", "kWaterFragSpv")),
    ("water.frag.water_depth", "water.frag", ["WATER_DEPTH"], ("header", "VulkanWaterShaders.h", "kWaterDepthFragSpv")),
    ("water.frag.water_gbuffer", "water.frag", ["WATER_GBUFFER"], ("header", "VulkanWaterShaders.h", "kWaterGbufferFragSpv")),
    ("water.frag.water_mirror", "water.frag", ["WATER_MIRROR"], ("header", "VulkanWaterShaders.h", "kWaterMirrorFragSpv")),
]

HEADER_NOTES = {
    "VulkanShadowShaders.h": "the stencil shadow pipelines",
    "VulkanUiShaders.h": "the additive UI pipeline",
    "VulkanPostFxShaders.h": "the remaster post passes (AO, bloom, tone map)",
    "VulkanDofShaders.h": "the capture depth of field passes (app/Cinema.h `dof`)",
    "VulkanRemasterShaders.h": "the remaster ray tracing and path tracing pipelines",
    "VulkanAtmosShaders.h": "the remaster atmosphere (sun shadow map, volumetric haze, scene light composite)",
    "VulkanRelightShaders.h": "the remaster relight mode (the key light's cascaded shadow map)",
    "VulkanVfxShaders.h": "the remaster effects (heat haze, particles)",
    "VulkanWaterShaders.h": "the remaster water surface (lane water)",
}


# ---------------------------------------------------------------------------------------------------- tools
def tool(name: str) -> str:
    chosen = os.environ.get("KOTOR_TOOL_" + name.upper().replace("-", "_"))
    if chosen and Path(chosen).exists():
        return chosen
    sdk = os.environ.get("VULKAN_SDK")
    candidates = []
    if sdk:
        candidates += [Path(sdk) / "Bin" / (name + ".exe"), Path(sdk) / "bin" / name]
    for c in candidates:
        if c.exists():
            return str(c)
    found = shutil.which(name)
    if found:
        return found
    for extra in [Path("C:/Program Files/LLVM/bin") / (name + ".exe")]:
        if extra.exists():
            return str(extra)
    sys.exit(f"shaders.py: {name} not found (Vulkan SDK / LLVM)")


def run(cmd: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, capture_output=True, text=True, check=False)


# Every per-module tool run is its own process, so the gate runs them side by side (threads only wait on the
# processes). Same jobs as the C++ build (build-low.bat's KOTOR_BUILD_JOBS); results keep the module order.
JOBS = max(1, int(os.environ.get("KOTOR_BUILD_JOBS", "0") or 0) or (os.cpu_count() or 2) // 2)


def pmap(fn, items) -> list:
    items = list(items)
    if JOBS == 1 or len(items) < 2:
        return [fn(item) for item in items]
    with concurrent.futures.ThreadPoolExecutor(max_workers=JOBS) as pool:
        return list(pool.map(fn, items))


def glslc_version() -> str:
    out = run([tool("glslc"), "--version"]).stdout.splitlines()
    return out[0].strip() if out else "unknown"


def module_file(name: str) -> str:
    return name.replace("/", "__") + ".spv"


# ---------------------------------------------------------------------------------------------------- build
def compile_all(out: Path) -> dict[str, bytes]:
    glslc = tool("glslc")
    spv_dir = out / "spv"
    spv_dir.mkdir(parents=True, exist_ok=True)
    blobs: dict[str, bytes] = {}
    failed = False

    def build(module):
        name, source, defines, _sink = module
        target = spv_dir / module_file(name)
        cmd = [glslc, *target_of(name), "-Werror", f"-I{SHADERS}", f"-I{SHADERS / 'rt'}"]
        cmd += [f"-D{d}" for d in defines]
        cmd += [str(SHADERS / source), "-o", str(target)]
        return name, target, run(cmd)

    for name, target, result in pmap(build, MODULES):
        if result.returncode != 0 or result.stderr.strip():
            print(f"FAIL compile {name}:\n{result.stdout}{result.stderr}")
            failed = True
            continue
        blobs[name] = target.read_bytes()
    if failed:
        sys.exit(1)
    return blobs


def header_text(header: str, entries: list[tuple[str, str, list[str], bytes]], version: str) -> str:
    lines = ["#pragma once", "", "#include <cstdint>", "",
             f"// Generated by engine/scripts/shaders.py ({version}, glslc {' '.join(TARGET)} -Werror, unoptimised: the driver optimises).",
             f"// SPIR-V embedded for {HEADER_NOTES[header]}. Do not edit: edit the shader, then",
             "// `python engine/scripts/shaders.py update`. The build checks this file against its sources.",
             "", "namespace ke {", ""]
    for symbol, source, defines, data in entries:
        words = struct.unpack(f"<{len(data) // 4}I", data)
        lines.append(f"// {source}" + (f" -D{' -D'.join(defines)}" if defines else "")
                     + f" sha256 {hashlib.sha256(data).hexdigest()}")
        lines.append(f"inline constexpr std::uint32_t {symbol}[] = {{")
        for i in range(0, len(words), 8):
            lines.append("    " + ", ".join(f"0x{w:08x}" for w in words[i:i + 8]) + ",")
        lines.append("};")
        lines.append("")
    lines.append("} // namespace ke")
    lines.append("")
    return "\n".join(lines)


def manifest_header(manifest: dict) -> str:
    lines = ["#pragma once", "", "#include <cstddef>", "",
             "// Generated by engine/scripts/shaders.py: the SHA-256 of every shipped SPIR-V module, for the",
             "// runtime to verify a module before vkCreateShaderModule (a file under shaders/ or an embedded array).",
             "", "namespace ke::shader_manifest {", "",
             "struct Entry {", "    const char* module;   // shaders.py module name",
             "    const char* sink;     // the .spv file name under shaders/, or the embedded array's symbol",
             "    const char* sha256;   // lower-case hex of the module's bytes", "    std::size_t bytes;", "};", "",
             "inline constexpr Entry kEntries[] = {"]
    for m in manifest["modules"]:
        lines.append(f'    {{"{m["module"]}", "{m["sink"]}", "{m["sha256"]}", {m["bytes"]}u}},')
    lines += ["};", "", "} // namespace ke::shader_manifest", ""]
    return "\n".join(lines)


def generate(out: Path) -> dict[str, bytes]:
    """Compiles everything into out/ and writes out/tree/<the committed paths>."""
    if out.exists():
        shutil.rmtree(out)
    blobs = compile_all(out)
    version = glslc_version()
    tree = out / "tree"
    headers: dict[str, list] = {}
    manifest = {"compiler": version, "target": TARGET, "modules": []}
    for name, source, defines, sink in MODULES:
        data = blobs[name]
        if sink[0] == "file":
            path = tree / "shaders" / sink[1]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            sink_name = sink[1]
        else:
            headers.setdefault(sink[1], []).append((sink[2], source, defines, data))
            sink_name = sink[2]
        manifest["modules"].append({"module": name, "source": source, "defines": defines,
                                    "target": target_of(name)[1].split("=")[1], "sink": sink_name,
                                    "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)})
    for header, entries in headers.items():
        path = tree / "src" / "render" / header
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(header_text(header, entries, version), encoding="utf-8", newline="\n")
    (tree / "shaders").mkdir(parents=True, exist_ok=True)
    (tree / "shaders" / "shader_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8",
                                                          newline="\n")
    (tree / "src" / "render" / "ShaderManifest.h").write_text(manifest_header(manifest), encoding="utf-8",
                                                               newline="\n")
    iface = interface_of(out)
    (tree / "src" / "render" / "ShaderInterface.h").write_text(interface_header(iface), encoding="utf-8",
                                                                newline="\n")
    return blobs


def generated_files(out: Path) -> list[Path]:
    tree = out / "tree"
    return sorted(p.relative_to(tree) for p in tree.rglob("*") if p.is_file())


def cmd_check(args) -> int:
    out = Path(args.out)
    committed = json.loads(MANIFEST.read_text(encoding="utf-8")) if MANIFEST.exists() else {}
    generate(out)
    version = glslc_version()
    if committed.get("compiler") and committed["compiler"] != version:
        print(f"FAIL check: the committed shaders were built with '{committed['compiler']}', this SDK has "
              f"'{version}'. Use that Vulkan SDK, or update the outputs (shaders.py update) in a reviewed commit.")
        return 1
    bad = 0
    for rel in generated_files(out):
        fresh = (out / "tree" / rel).read_bytes()
        mine = ENGINE / rel
        if not mine.exists():
            print(f"FAIL check: {rel} is generated but not committed (shaders.py update)")
            bad += 1
        elif mine.read_bytes().replace(b"\r\n", b"\n") != fresh.replace(b"\r\n", b"\n"):
            print(f"FAIL check: {rel} does not match its sources (shaders.py update, then review the diff)")
            bad += 1
    # A committed .spv that no module produces is a stale binary nobody can rebuild.
    sinks = {s[1] for _, _, _, s in MODULES if s[0] == "file"}
    for spv in SHADERS.glob("*.spv"):
        if spv.name not in sinks:
            print(f"FAIL check: shaders/{spv.name} has no source module in shaders.py")
            bad += 1
    # Every .spv the C++ loads and every embedded module it names must be one of ours (so in the manifest the
    # runtime shader guard checks).
    symbols = {s[2] for _, _, _, s in MODULES if s[0] == "header"}
    for src in sorted((ENGINE / "src").rglob("*.cpp")):
        text = src.read_text(encoding="utf-8", errors="replace")
        for name in set(re.findall(r'"(\w+\.(?:vert|frag|comp)\.spv)"', text)) - sinks:
            print(f"FAIL check: {src.relative_to(ENGINE).as_posix()} loads {name}, which no module builds")
            bad += 1
        for name in set(re.findall(r"\b(k\w+Spv)\b", text)) - symbols:
            print(f"FAIL check: {src.relative_to(ENGINE).as_posix()} uses {name}, which no module builds")
            bad += 1
    print(f"check: {len(MODULES)} modules, {len(generated_files(out))} generated files, {bad} mismatches")
    return 1 if bad else 0


def cmd_update(args) -> int:
    with tempfile.TemporaryDirectory() as temp:
        out = Path(temp) / "gen"
        generate(out)
        for rel in generated_files(out):
            target = ENGINE / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(out / "tree" / rel, target)
            print(f"wrote {rel}")
    return 0


def cmd_generate(args) -> int:
    generate(Path(args.out))
    print(f"generated {len(MODULES)} modules into {args.out}")
    return 0


# ---------------------------------------------------------------------------------------------------- validate
def extra_blobs() -> dict[str, bytes]:
    """SPIR-V we ship but do not compile: Dear ImGui's Vulkan backend arrays (fetched into the build tree)."""
    found: dict[str, bytes] = {}
    for root in [ENGINE / "build"]:
        for src in root.glob("*/_deps/imgui-src/backends/imgui_impl_vulkan.cpp"):
            text = src.read_text(encoding="utf-8", errors="replace")
            for m in re.finditer(r"static uint32_t (__glsl_shader_\w+_spv)\[\]\s*=\s*\{([^}]*)\}", text):
                words = [int(x, 16) for x in re.findall(r"0x[0-9a-fA-F]+", m.group(2))]
                found[f"imgui/{m.group(1)}"] = struct.pack(f"<{len(words)}I", *words)
            break
    return found


def cmd_validate(args) -> int:
    out = Path(args.out)
    spv_dir = out / "spv"
    val, opt = tool("spirv-val"), tool("spirv-opt")
    modules = {name: (spv_dir / module_file(name)).read_bytes() for name, *_ in MODULES}
    third = extra_blobs()
    bad = 0
    rows = []
    with tempfile.TemporaryDirectory() as temp:
        def check(item):
            name, data = item
            path = Path(temp) / module_file(name)
            path.write_bytes(data)
            v = run([val, *VAL_FLAGS, str(path)])
            # spirv-opt takes the layout relaxations it knows (the layer's other flags are validator-only).
            o = run([opt, "--validate-after-all", "-O", "--relax-block-layout", "--scalar-block-layout",
                     "--target-env=vulkan1.4", str(path), "-o", str(path) + ".opt"])
            return name, v, o

        for name, v, o in pmap(check, list(modules.items()) + list(third.items())):
            verdict_v = "ok" if v.returncode == 0 and not v.stderr.strip() and not v.stdout.strip() else "ERROR"
            verdict_o = "ok" if o.returncode == 0 and not o.stderr.strip() else "ERROR"
            third_party = name in third
            rows.append((name, verdict_v, verdict_o, "third party" if third_party else ""))
            if verdict_v != "ok" or verdict_o != "ok":
                print(f"{'NOTE' if third_party else 'FAIL'} validate {name}:\n{v.stdout}{v.stderr}{o.stderr}")
                bad += 0 if third_party else 1
    width = max(len(r[0]) for r in rows)
    print(f"{'module'.ljust(width)}  spirv-val  spirv-opt")
    for r in rows:
        print(f"{r[0].ljust(width)}  {r[1].ljust(9)}  {r[2]} {r[3]}")
    print(f"validate: {len(rows)} modules, {bad} failing")
    return 1 if bad else 0


# ---------------------------------------------------------------------------------------------------- reflect
SCALAR = {"float": 4, "int": 4, "uint": 4, "bool": 4, "double": 8, "int64_t": 8, "uint64_t": 8}


def type_size(types: dict, tname: str, member: dict | None = None) -> int:
    if member is not None and member.get("array"):
        dims = member["array"]
        count = 1
        for d in dims:
            count *= max(d, 1)
        stride = member.get("array_stride", 0)
        return stride * count if stride else count * type_size(types, tname)
    if tname in types:
        size = 0
        for m in types[tname]["members"]:
            size = max(size, m.get("offset", 0) + type_size(types, m["type"], m))
        return size
    m = re.fullmatch(r"(i|u|b|d)?vec([234])", tname)
    if m:
        base = {"i": 4, "u": 4, "b": 4, "d": 8, None: 4}[m.group(1)]
        return base * int(m.group(2))
    m = re.fullmatch(r"(d)?mat([234])(?:x([234]))?", tname)
    if m:
        cols = int(m.group(2))
        stride = (member or {}).get("matrix_stride", 16)
        return cols * stride
    return SCALAR.get(tname, 4)


def reflect_module(path: Path) -> dict:
    result = run([tool("spirv-cross"), str(path), "--reflect"])
    if result.returncode != 0:
        sys.exit(f"spirv-cross failed on {path}: {result.stderr}")
    d = json.loads(result.stdout)
    types = d.get("types", {})
    bindings = []

    def add(kind: str, entry: dict, extra: dict | None = None):
        arr = entry.get("array")
        item = {"set": entry.get("set", 0), "binding": entry.get("binding", 0), "kind": kind, "name": entry["name"],
                "count": (arr[0] if arr else 1)}
        if extra:
            item.update(extra)
        bindings.append(item)

    for e in d.get("textures", []):
        add("combined_image_sampler", e, {"dim": e["type"]})
    for e in d.get("separate_images", []):
        add("sampled_image", e, {"dim": e["type"]})
    for e in d.get("separate_samplers", []):
        add("sampler", e)
    for e in d.get("images", []):
        add("storage_image", e, {"dim": e["type"], "format": e.get("format", "")})
    for e in d.get("acceleration_structures", []):
        add("acceleration_structure", e)
    for e in d.get("ubos", []):
        add("uniform_buffer", e, {"block_size": e["block_size"], "block": types[e["type"]]["name"]})
    for e in d.get("ssbos", []):
        t = types[e["type"]]
        last = t["members"][-1] if t["members"] else None
        stride = last.get("array_stride", 0) if last and last.get("array") == [0] else 0
        add("storage_buffer", e, {"block_size": e["block_size"], "element_stride": stride, "block": t["name"],
                                  "readonly": bool(e.get("readonly", False))})
    push = 0
    for e in d.get("push_constants", []):
        push = max(push, type_size(types, e["type"]))
    bindings.sort(key=lambda b: (b["set"], b["binding"]))
    return {"stage": d["entryPoints"][0]["mode"], "bindings": bindings, "push_constant_bytes": push}


def interface_of(out: Path) -> dict:
    names = [name for name, *_ in MODULES]
    return dict(zip(names, pmap(lambda name: reflect_module(out / "spv" / module_file(name)), names)))


def cpp_ident(name: str) -> str:
    return "k" + "".join(part.capitalize() for part in re.split(r"[^A-Za-z0-9]+", name) if part)


def interface_header(iface: dict) -> str:
    lines = ["#pragma once", "", "#include <cstdint>", "",
             "// Generated by engine/scripts/shaders.py from the SPIR-V reflection of every shipped module: what each",
             "// shader declares. The C++ static_asserts its mirrored structs and layouts against these constants, so a",
             "// mismatch fails the build instead of faulting the GPU.", "",
             "namespace ke::shader_interface {", ""]
    for name, info in iface.items():
        ident = cpp_ident(name)
        lines.append(f"// {name} ({info['stage']})")
        lines.append(f"inline constexpr std::uint32_t {ident}PushConstantBytes = {info['push_constant_bytes']}u;")
        for b in info["bindings"]:
            base = f"{ident}Set{b['set']}Binding{b['binding']}"
            lines.append(f"inline constexpr std::uint32_t {base}Count = {b['count']}u; // {b['kind']} {b['name']}")
            if "block_size" in b:
                lines.append(f"inline constexpr std::uint32_t {base}BlockBytes = {b['block_size']}u;")
            if b.get("element_stride"):
                lines.append(f"inline constexpr std::uint32_t {base}ElementStride = {b['element_stride']}u;")
        lines.append("")
    lines += ["} // namespace ke::shader_interface", ""]
    return "\n".join(lines)


# SPIR-V capabilities a module may declare, and the device feature that makes each legal. Classic modules
# may declare only core Vulkan 1.0 ones; the remaster's also DemoteToHelperInvocation (Vulkan 1.3 core,
# enabled by both device paths); the ray tracing modules the features VulkanRemaster's queryRemasterCaps
# requires before it turns ray tracing on. Each feature must be named in the C++ that enables or requires it.
CAPABILITY_NAMES = {0: "Matrix", 1: "Shader", 50: "ImageQuery", 4472: "RayQueryKHR", 5301: "ShaderNonUniform",
                    5302: "RuntimeDescriptorArray", 5307: "SampledImageArrayNonUniformIndexing",
                    5347: "PhysicalStorageBufferAddresses", 5379: "DemoteToHelperInvocation"}
CAPABILITY_FEATURE = {"Matrix": None, "Shader": None, "ImageQuery": None,
                      "DemoteToHelperInvocation": "shaderDemoteToHelperInvocation",
                      "RayQueryKHR": "rayQuery", "ShaderNonUniform": "shaderSampledImageArrayNonUniformIndexing",
                      "RuntimeDescriptorArray": "runtimeDescriptorArray",
                      "SampledImageArrayNonUniformIndexing": "shaderSampledImageArrayNonUniformIndexing",
                      "PhysicalStorageBufferAddresses": "bufferDeviceAddress"}
CLASSIC_CAPABILITIES = {"Matrix", "Shader"}
REMASTER_CAPABILITIES = CLASSIC_CAPABILITIES | {"ImageQuery", "DemoteToHelperInvocation"}
RT_CAPABILITIES = set(CAPABILITY_FEATURE)


def capabilities(data: bytes) -> list[str]:
    words = struct.unpack(f"<{len(data) // 4}I", data)
    out, i = [], 5
    while i < len(words):
        count, opcode = words[i] >> 16, words[i] & 0xFFFF
        if count == 0:
            break
        if opcode == 17:  # OpCapability
            out.append(CAPABILITY_NAMES.get(words[i + 1], f"#{words[i + 1]}"))
        i += count
    return out


def check_capabilities(out: Path) -> int:
    cpp = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in RENDER.glob("Vulkan*.cpp"))
    bad = 0
    for name, source, *_ in MODULES:
        allowed = (CLASSIC_CAPABILITIES if name in CLASSIC
                   else RT_CAPABILITIES if name.startswith("rt/") else REMASTER_CAPABILITIES)
        for cap in capabilities((out / "spv" / module_file(name)).read_bytes()):
            if cap not in allowed:
                print(f"FAIL reflect {name}: declares capability {cap}, not allowed for this module's device path")
                bad += 1
                continue
            if cap == "RayQueryKHR" and not source.endswith(".comp"):  # the source: a define variant's name has a suffix
                print(f"FAIL reflect {name}: a ray query outside a compute shader (rays run only from compute: "
                      "docs/remaster/raytracing.md \"Rays from compute\")")
                bad += 1
                continue
            feature = CAPABILITY_FEATURE.get(cap)
            if feature and not re.search(r"\b" + feature + r"\b", cpp):
                print(f"FAIL reflect {name}: capability {cap} needs the device feature {feature}, which no "
                      "src/render/Vulkan*.cpp enables or requires")
                bad += 1
    return bad


def cmd_reflect(args) -> int:
    iface = interface_of(Path(args.out))
    if args.write:
        INTERFACE.write_text(json.dumps(iface, indent=1) + "\n", encoding="utf-8", newline="\n")
        print(f"wrote {INTERFACE}")
        return 0
    expected = json.loads(INTERFACE.read_text(encoding="utf-8"))
    bad = 0
    for name, info in iface.items():
        want = expected.get(name)
        if want is None:
            print(f"FAIL reflect {name}: not in shaders/interface.json")
            bad += 1
            continue
        if want["push_constant_bytes"] != info["push_constant_bytes"]:
            print(f"FAIL reflect {name}: push constants {info['push_constant_bytes']} bytes, interface says "
                  f"{want['push_constant_bytes']}")
            bad += 1
        # Variable names are not interface (the optimiser drops some); everything else is.
        have = {(b["set"], b["binding"]): {k: v for k, v in b.items() if k != "name"} for b in info["bindings"]}
        need = {(b["set"], b["binding"]): {k: v for k, v in b.items() if k != "name"} for b in want["bindings"]}
        for key in sorted(set(have) | set(need)):
            if have.get(key) != need.get(key):
                print(f"FAIL reflect {name} set {key[0]} binding {key[1]}: shader {have.get(key)} interface "
                      f"{need.get(key)}")
                bad += 1
    for name in expected:
        if name not in iface:
            print(f"FAIL reflect: interface.json names {name}, which no module builds")
            bad += 1
    bad += check_capabilities(Path(args.out))
    print(f"reflect: {len(iface)} modules, {bad} mismatches (interface and capabilities)")
    return 1 if bad else 0


# ---------------------------------------------------------------------------------------------------- lint
OPAQUE = r"(?:sampler\w*|texture\w*|image\w*|uimage\w*|iimage\w*|usampler\w*|isampler\w*|accelerationStructureEXT)"
LINT_ALLOW = re.compile(r"//\s*lint:\s*(\w+)\(([^)]+)\)")


def glsl_sources() -> list[Path]:
    return sorted(p for p in SHADERS.rglob("*") if p.suffix in {".vert", ".frag", ".comp", ".glsl"})


def strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", lambda m: "\n" * m.group(0).count("\n"), text, flags=re.S)
    return re.sub(r"//[^\n]*", "", text)


def bounded_condition(cond: str, context: str) -> bool:
    """True when one &&-conjunct of a loop condition is `x < B` / `x <= B` with B a constant, a k-constant
    expression, an array length, a min/clamp, or a variable last assigned from one of those."""
    for part in cond.split("&&"):
        m = re.search(r"<=?\s*(.+?)\s*$", part.strip())
        if not m:
            continue
        bound = m.group(1).strip()
        if re.fullmatch(r"(?:[0-9]+u?|k[A-Z]\w*|[A-Z_][A-Z0-9_]*)(?:\s*[-+*]\s*(?:[0-9]+u?|k[A-Z]\w*))*", bound):
            return True
        if re.fullmatch(r"(?:uint\()?\w+\.length\(\)\)?", bound) or re.search(r"\b(min|clamp)\s*\(", bound):
            return True
        if re.fullmatch(r"\w+", bound):
            decls = re.findall(r"\b" + re.escape(bound) + r"\s*=(?!=)\s*([^;]+);", context)
            if decls and re.search(r"\b(min|clamp|rt\w*Count|pt\w*Count|lightTotal)\s*\(", decls[-1]):
                return True
    return False


# The lint's own test: each rule must fire on its bad snippet and stay quiet on the good one.
LINT_SELFTEST = {
    "opaque": ("vec4 f(sampler2D s, vec2 uv)\n{\n    return texture(s, uv);\n}\n",
               "vec4 f(uint i, vec2 uv)\n{\n    return texture(textures[nonuniformEXT(i)], uv);\n}\n"),
    "loop": ("void f(uint n)\n{\n    for (uint i = 0u; i < n; ++i) {\n    }\n}\n",
             "void f(uint n)\n{\n    for (uint i = 0u; i < min(n, 8u); ++i) {\n    }\n}\n"),
    "bindless": ("vec4 f(uint i, vec2 uv)\n{\n    return texture(textures[i], uv);\n}\n",
                 "vec4 f(uint i, vec2 uv)\n{\n    return texture(textures[nonuniformEXT(i)], uv);\n}\n"),
    "buffer": ("float f(uint i)\n{\n    return values[i];\n}\n", "float f(uint i)\n{\n    return AT(values, i);\n}\n"),
}
LINT_SELFTEST_HEADER = ("layout(set = 0, binding = 0) uniform sampler2D textures[];\n"
                        "layout(set = 0, binding = 1, std430) buffer Values { float values[]; };\n")


def lint_texts(sources: dict[Path, str]) -> list[tuple]:
    findings = []
    runtime_arrays: set[str] = set()
    bindless: set[str] = set()
    for text in sources.values():
        code = strip_comments(text)
        for m in re.finditer(r"buffer\s+\w+\s*\{[^}]*?\b(\w+)\s*\[\s*\]\s*;\s*\}", code, flags=re.S):
            runtime_arrays.add(m.group(1))
        for m in re.finditer(r"uniform\s+" + OPAQUE + r"\s+(\w+)\s*\[\s*\]", code):
            bindless.add(m.group(1))
    accessors = re.compile(r"^\s*\w[\w<>]*\s+(rt\w+|pt\w+)\s*\(")
    for path, text in sources.items():
        rel = path.relative_to(SHADERS)
        raw_lines = text.splitlines()
        code_lines = strip_comments(text).splitlines()
        current_fn = ""
        for i, line in enumerate(code_lines):
            allow = LINT_ALLOW.search(raw_lines[i]) or (i > 0 and LINT_ALLOW.search(raw_lines[i - 1]))
            allowed = allow.group(1) if allow else ""
            fn = re.match(r"^\s*(?:\w+\s+)+(\w+)\s*\(([^;]*)$", line)
            if fn and not line.strip().startswith(("if", "for", "while", "return", "else")) and "=" not in line.split("(")[0]:
                current_fn = fn.group(1)
                # 1. opaque handles by value (parameters): invalid SPIR-V store (VUID-StandaloneSpirv-OpTypeImage-06924)
                params = fn.group(2)
                if re.search(r"(?:^|,|\()\s*(?:in\s+|const\s+)?" + OPAQUE + r"\s+\w+", params):
                    findings.append((rel, i + 1, "opaque", "image/sampler/AS parameter (pass the index, use the global)"))
            # 1b. opaque locals
            if re.match(r"^\s*(?:const\s+)?" + OPAQUE + r"\s+\w+\s*(=|;)", line) and not re.match(r"^\s*layout|^\s*uniform", line):
                findings.append((rel, i + 1, "opaque", "image/sampler/AS local copy"))
            # 2. loops: one conjunct of the condition must compare against a bound that cannot run away
            context = "\n".join(code_lines[max(0, i - 40):i])
            loop = re.search(r"\bfor\s*\(([^;]*);([^;]*);", line)
            if loop and allowed != "bounded" and not bounded_condition(loop.group(2), context):
                findings.append((rel, i + 1, "loop", f"for-loop condition '{loop.group(2).strip()}' has no constant "
                                 "or clamped bound"))
            loop = re.search(r"\bwhile\s*\((.*)\)\s*\{?\s*$", line)
            if loop and allowed != "bounded" and not bounded_condition(loop.group(1), context):
                findings.append((rel, i + 1, "loop", f"while-loop condition '{loop.group(1).strip()}' has no constant "
                                 "or clamped bound"))
            if re.search(r"\bdo\s*\{", line) and allowed != "bounded":
                findings.append((rel, i + 1, "loop", "do-while loop (use a capped for/while)"))
            # 3. bindless arrays: nonuniformEXT
            for name in bindless:
                for m in re.finditer(r"\b" + name + r"\s*\[(?!\s*\])", line):
                    rest = line[m.end():]
                    if not rest.lstrip().startswith("nonuniformEXT(") and allowed != "uniform":
                        findings.append((rel, i + 1, "bindless", f"{name}[] indexed without nonuniformEXT"))
            # 4. runtime-sized buffer arrays only through a clamping accessor (or a checked index)
            for name in runtime_arrays:
                for m in re.finditer(r"(?<![\w.])" + name + r"\s*\[", line):
                    if re.search(r"\b" + name + r"\s*\[\s*\]", line):
                        continue
                    idx = line[m.end():]
                    clamped = re.match(r"\s*(min|clamp)\s*\(", idx) or re.match(r"\s*(?:\w+|\w+\([^()]*\))\s*\?", idx)
                    in_accessor = bool(re.match(r"(rt|pt)[A-Z]\w*$", current_fn))
                    if not clamped and not in_accessor and allowed != "checked":
                        findings.append((rel, i + 1, "buffer", f"{name}[] indexed outside a clamping accessor "
                                         "(use rt*/pt* accessors, min/clamp, or `// lint: checked(<why>)`)"))
    return sorted(set(findings), key=lambda f: (str(f[0]), f[1], f[2], f[3]))


def cmd_lint(args) -> int:
    if args.selftest:
        bad = 0
        for rule, (wrong, right) in LINT_SELFTEST.items():
            for text, expect in ((wrong, True), (right, False)):
                found = any(f[2] == rule for f in lint_texts({SHADERS / "selftest.glsl": LINT_SELFTEST_HEADER + text}))
                if found != expect:
                    print(f"FAIL lint selftest {rule}: {'missed' if expect else 'false positive on'}:\n{text}")
                    bad += 1
        print(f"lint selftest: {len(LINT_SELFTEST)} rules, {bad} failing")
        return 1 if bad else 0
    sources = {p: p.read_text(encoding="utf-8") for p in glsl_sources()}
    findings = lint_texts(sources)
    for rel, line, rule, msg in findings:
        text = sources[SHADERS / rel].splitlines()[line - 1].strip()
        print(f"{rel.as_posix()}:{line}: [{rule}] {msg}\n    {text}")
    print(f"lint: {len(sources)} files, {len(findings)} findings")
    return 1 if findings else 0


# ---------------------------------------------------------------------------------------------------- format
# clang-format reads GLSL as C++; an interface block (`layout(...) uniform Name { ... } name;`) parses as a
# function and its instance name would be split off. The check hides each block opening behind a struct
# (which C++ formats the same way) and puts it back after formatting.
BLOCK_OPEN = re.compile(r"^(\s*)((?:layout\s*\([^)]*\)\s*)?(?:(?:readonly|writeonly|restrict|coherent|volatile|"
                        r"uniform|buffer|in|out|shared)\s+)+)(\w+)(\s*\{)")


def formatted(clang_format: str, path: Path) -> str:
    original = path.read_text(encoding="utf-8").replace("\r\n", "\n")
    hidden: dict[str, str] = {}

    def hide(m: re.Match) -> str:
        key = f"KeBlock{len(hidden)}_{m.group(3)}"
        hidden[key] = m.group(2) + m.group(3)
        return f"{m.group(1)}struct {key}{m.group(4)}"

    masked = "\n".join(BLOCK_OPEN.sub(hide, line) for line in original.split("\n"))
    result = subprocess.run([clang_format, f"--style=file:{SHADERS / '.clang-format'}", "--assume-filename=x.cpp"],
                            input=masked, capture_output=True, text=True, encoding="utf-8", check=False)
    if result.returncode != 0:
        sys.exit(f"clang-format failed on {path}: {result.stderr}")
    out = result.stdout
    for key, text in hidden.items():
        out = out.replace(f"struct {key}", text)
    return out


def cmd_format(args) -> int:
    clang_format = tool("clang-format")
    bad = 0
    for path in glsl_sources():
        want = formatted(clang_format, path)
        have = path.read_text(encoding="utf-8").replace("\r\n", "\n")
        if want == have:
            continue
        if args.fix:
            path.write_text(want, encoding="utf-8", newline="\n")
            continue
        a, b = have.split("\n"), want.split("\n")
        line = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]), min(len(a), len(b)))
        print(f"FAIL format {path.relative_to(SHADERS).as_posix()}:{line + 1}: "
              f"'{a[line].strip() if line < len(a) else ''}' -> '{b[line].strip() if line < len(b) else ''}'")
        bad += 1
    print(f"format: {len(glsl_sources())} files, {bad} not formatted" + (" (fixed)" if args.fix else ""))
    return 1 if bad and not args.fix else 0


# ---------------------------------------------------------------------------------------------------- rga
# Passes that run every frame for every pixel: a scratch spill there is a stall (and on the scene pass, the
# kind of thing that turns a heavy frame into a watchdog reset). VGPR budget: 128 keeps 8 waves per SIMD on RDNA.
HOT = {"rt/scene_rt.frag.rm_traced", "rt/rt_shadows.comp", "rt/rt_reflections.comp", "rt/rt_ao.comp", "rt/rt_gi.comp", "rt/rt_gi.comp.gi_pool",
       "rt/rt_emissive.comp", "rt/dn_temporal.comp", "rt/dn_atrous.comp", "scene_rm.frag", "scene_relight.frag", "scene.frag",
       "post_gtao.frag",
       "atmos_march.comp", "atmos_temporal.comp", "atmos_composite.frag", "atmos_skyview.comp",
       "atmos_far.comp", "atmos_clouds.comp", "atmos_measure.comp", "atmos_cloudshadow.comp",
       "rt/rt_refl_temporal.comp", "rt/rt_refl_atrous.comp"}
ASICS = ["gfx1201", "gfx1100", "gfx1030"]


def rga_paths() -> dict[str, str]:
    """The rga binary per target. RGA 2.14+ dropped RDNA2 from vk-offline, so gfx1030 uses 2.13
    (KOTOR_RGA_RDNA2); the others use the newest (KOTOR_RGA)."""
    def find(env: str, default: str) -> str:
        for c in [os.environ.get(env), default, shutil.which("rga")]:
            if c and Path(c).exists():
                return c
        sys.exit(f"shaders.py rga: rga not found ({env}, or {default})")
    newest = find("KOTOR_RGA", "C:/dev-overflow/tools/rga/x/rga.exe")
    rdna2 = find("KOTOR_RGA_RDNA2", "C:/dev-overflow/tools/rga-2.13/x/rga.exe")
    return {"gfx1201": newest, "gfx1100": newest, "gfx1030": rdna2}


def cmd_rga(args) -> int:
    tools = rga_paths()
    out = Path(args.out)
    report_dir = out / "rga"
    if report_dir.exists():
        shutil.rmtree(report_dir)
    report_dir.mkdir(parents=True)
    rows = []
    bad = 0

    # RGA is the slow step (seconds per module and target); its statistics depend only on the module's bytes,
    # the target and the tool, so a build re-analyses only the modules that changed. KOTOR_RGA_CACHE shares one cache
    # across worktrees (build-low.bat sets it); else --out/rga-cache.
    cache_root = Path(os.environ.get("KOTOR_RGA_CACHE") or out / "rga-cache")

    def analyse(job):
        (name, source, _defines, _sink), asic = job
        stage = {"vert": "--vert", "frag": "--frag", "comp": "--comp"}[Path(source).suffix[1:]]
        spv = out / "spv" / module_file(name)
        stem = report_dir / module_file(name)[:-4]
        tool_path = Path(tools[asic])
        key = hashlib.sha256(spv.read_bytes() + f"|{asic}|{stage}|{tool_path}|{tool_path.stat().st_mtime_ns}".encode())
        cache = cache_root / key.hexdigest()
        pattern = f"{asic}_{stem.name}_*.csv"
        if (cache / "ok").exists():
            for csv in cache.glob(pattern):
                shutil.copyfile(csv, report_dir / csv.name)
            return subprocess.CompletedProcess([], 0, "succeeded (cached)", "")
        result = run([tools[asic], "-s", "vk-offline", "-c", asic, "-a", str(stem) + ".csv", stage, str(spv)])
        produced = list(report_dir.glob(pattern))
        if result.returncode == 0 and "succeeded" in result.stdout and produced:
            cache.mkdir(parents=True, exist_ok=True)
            for csv in produced:
                shutil.copyfile(csv, cache / csv.name)
            (cache / "ok").write_text("", encoding="utf-8")
        return result

    jobs = [(module, asic) for module in MODULES for asic in ASICS]
    analysed = dict(zip([(module[0], asic) for module, asic in jobs], pmap(analyse, jobs)))
    for name, source, _defines, _sink in MODULES:
        stem = report_dir / module_file(name)[:-4]
        ok = True
        for asic in ASICS:
            result = analysed[(name, asic)]
            if result.returncode != 0 or "succeeded" not in result.stdout:
                print(f"FAIL rga {name} {asic}:\n{result.stdout}{result.stderr}")
                bad += 1
                ok = False
        if not ok:
            continue
        seen = set()
        for csv in sorted(report_dir.glob(f"*{stem.name}*.csv")):
            lines = csv.read_text().splitlines()
            head = lines[0].split(",")
            for line in lines[1:]:
                v = dict(zip(head, line.split(",")))
                row = (name, v["DEVICE"], int(v["USED_VGPRs"]), int(v["USED_SGPRs"]), int(v["SCRATCH_MEM"]),
                       int(v["VGPR_SPILLS"]), int(v["SGPR_SPILLS"]), int(v["USED_LDS_BYTES"]), int(v["ISA_SIZE"]))
                rows.append(row)
                seen.add(row[1])
                problems = []
                if row[5] or row[6]:
                    problems.append("register spills")
                if name in HOT and row[4]:
                    problems.append("scratch memory in a hot pass")
                if name in HOT and row[2] > 128:
                    problems.append("more than 128 VGPRs in a hot pass")
                if row[2] >= 256:
                    problems.append("all 256 VGPRs")
                if problems:
                    print(f"FAIL rga {name} {row[1]}: {', '.join(problems)}")
                    bad += 1
        for asic in ASICS:
            if asic not in seen:
                print(f"FAIL rga {name} {asic}: compiled but no statistics")
                bad += 1
    report = ["module,device,vgpr,sgpr,scratch_bytes,vgpr_spills,sgpr_spills,lds_bytes,isa_bytes"]
    report += [",".join(str(x) for x in r) for r in rows]
    (out / "rga_report.csv").write_text("\n".join(report) + "\n", encoding="utf-8")
    width = max(len(r[0]) for r in rows) if rows else 10
    print(f"{'module'.ljust(width)} device   vgpr sgpr scratch spills lds   isa")
    for r in rows:
        print(f"{r[0].ljust(width)} {r[1]:<8} {r[2]:>4} {r[3]:>4} {r[4]:>7} {r[5] + r[6]:>6} {r[7]:>5} {r[8]:>5}")
    print(f"rga: {len(MODULES)} modules x {len(ASICS)} targets, {bad} failing; report {out / 'rga_report.csv'}")
    return 1 if bad else 0


# ---------------------------------------------------------------------------------------------------- main
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    for name in ("generate", "check", "validate", "reflect", "rga"):
        p = sub.add_parser(name)
        p.add_argument("--out", required=True)
        if name == "reflect":
            p.add_argument("--write", action="store_true")
    sub.add_parser("update")
    p = sub.add_parser("lint")
    p.add_argument("--selftest", action="store_true")
    p = sub.add_parser("format")
    p.add_argument("--fix", action="store_true")
    args = parser.parse_args()
    return {"generate": cmd_generate, "check": cmd_check, "update": cmd_update, "validate": cmd_validate,
            "reflect": cmd_reflect, "lint": cmd_lint, "format": cmd_format, "rga": cmd_rga}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
