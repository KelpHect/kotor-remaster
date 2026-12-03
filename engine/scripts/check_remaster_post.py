#!/usr/bin/env python3
"""Remaster rm-post gate (docs/SPRINT16.md S16-01, S16-03, S16-04): hidden-window Vulkan readback per feature.

For each shot the engine renders a fixed clock and saves the last frame. Checks:
  classic      every remaster option at its off value is bit-identical to no option at all;
  feature on   differs from classic, and twice the same run gives the same bytes (deterministic);
  fallback     --remaster-post-fallback <feature> is bit-identical to classic (as on a device without it);
  textures     2x copies of the shipped texels (from --texture-dump) stay close to classic; tinted copies
               change the frame; GL with every option keeps Classic;
  resize       a run resized mid-way with every option on ends at the new size with a drawn frame;
  validation   a --validate run with every option on reports no more validation messages than Classic.
  post         AO, bloom and tonemap on the remaster frame (--remaster): each changes the remaster frame,
               is deterministic, and its forced fallback is bit-identical to the remaster frame without it;
               AO only darkens, bloom keeps the mean brightness (energy-conserving), and without the
               remaster frame the options leave Classic bit-identical; resize and validation as above.
Frame times (avg ms/frame from the engine's exit line, vsync off, uncapped) go to --report as TSV.
Every engine run writes only below --out; the install is only read.
"""
from __future__ import annotations

import argparse
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path

SHOTS = [
    ("grass_sky", ["--module", "danm13", "--capture-camera", "entry"], 90),
    ("env_map", ["--module", "lev_m40aa", "--capture-camera", "entry"], 90),
]
ALL_ON = ["--remaster-msaa", "4", "--remaster-anisotropy", "16"]
POST_ON = ["--remaster", "--remaster-ao", "--remaster-bloom", "--remaster-tonemap"]


def mean_level(path: Path) -> float:
    """Mean RGB level (0..255) of a frame."""
    width, height, step, data = read_bmp(path)
    stride = (width * step + 3) & ~3
    total = 0
    for y in range(height):
        row = data[y * stride:y * stride + width * step]
        total += sum(row[0::step]) + sum(row[1::step]) + sum(row[2::step])
    return total / (3 * width * height)


def read_bmp(path: Path) -> tuple[int, int, int, bytes]:
    data = path.read_bytes()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bits = struct.unpack_from("<H", data, 28)[0]
    return width, abs(height), bits // 8, data[offset:]


def difference(a_path: Path, b_path: Path) -> tuple[float, float]:
    """Mean absolute RGB difference and the share of pixels that differ."""
    wa, ha, sa, a = read_bmp(a_path)
    wb, hb, sb, b = read_bmp(b_path)
    if (wa, ha, sa) != (wb, hb, sb):
        return 255.0, 1.0
    if a == b:
        return 0.0, 0.0
    stride = (wa * sa + 3) & ~3
    total = 0
    changed = 0
    for y in range(ha):
        ra, rb = a[y * stride:y * stride + wa * sa], b[y * stride:y * stride + wa * sa]
        if ra == rb:
            continue
        for i in range(0, wa * sa, sa):
            d = abs(ra[i] - rb[i]) + abs(ra[i + 1] - rb[i + 1]) + abs(ra[i + 2] - rb[i + 2])
            if d:
                total += d
                changed += 1
    return total / (3 * wa * ha), changed / (wa * ha)


def colours(path: Path) -> int:
    width, height, step, data = read_bmp(path)
    stride = (width * step + 3) & ~3
    seen = set()
    for y in range(0, height, 8):
        row = data[y * stride:y * stride + width * step]
        seen.update(row[x:x + 3] for x in range(0, len(row), step * 8))
    return len(seen)


class Runner:
    def __init__(self, args):
        self.args = args
        self.out = Path(args.out)
        self.failures: list[str] = []
        self.times: list[tuple[str, str, float]] = []

    def run(self, shot, extra: list[str], tag: str, backend: str = "vulkan", validate: bool = False,
            size: tuple[int, int] = (1280, 720)):
        name, shot_args, frames = shot
        bmp = self.out / f"{name}_{tag}.bmp"
        log = self.out / f"{name}_{tag}.log"
        cmd = [self.args.exe, f"--{backend}", "--no-fallback", "--hidden", "--install", self.args.install,
               "--width", str(size[0]), "--height", str(size[1]), "--frames", str(frames), "--fixed-dt", "0.0166667",
               "--no-audio", "--no-movies", "--no-vsync", "--max-fps", "0", "--screenshot", str(bmp),
               "--saves-dir", str(self.out / "saves"), "--settings-file", str(self.out / "settings.ini")]
        cmd += shot_args + extra + (["--validate"] if validate else [])
        result = subprocess.run(cmd, capture_output=True, text=True, errors="replace", timeout=300, check=False)
        text = result.stdout + result.stderr
        log.write_text(text, encoding="utf-8")
        if result.returncode != 0 or not bmp.exists():
            self.fail(f"{name}/{tag}: exit {result.returncode}, see {log}")
            return None, text
        match = re.search(r"avg ([0-9.]+) ms/frame", text)
        if match:
            self.times.append((name, tag, float(match.group(1))))
        return bmp, text

    def fail(self, message: str):
        print(f"FAIL {message}")
        self.failures.append(message)

    def ok(self, message: str):
        print(f"ok   {message}")


def make_cache(dump: Path, cache: Path, tint: bool) -> int:
    """2x nearest copies of every dumped texture (top-down 32-bit TGA); tinted copies invert RGB."""
    if cache.exists():
        shutil.rmtree(cache)
    cache.mkdir(parents=True)
    made = 0
    for line in (dump / "list.tsv").read_text(encoding="utf-8").splitlines():
        parts = line.split("\t")
        if len(parts) < 6:
            continue
        name, width, height = parts[0], int(parts[1]), int(parts[2])
        source = dump / f"{name}.tga"
        if not source.exists() or width * height > 1024 * 1024:
            continue
        data = source.read_bytes()[18:]
        rows = []
        for y in range(height):
            row = bytearray()
            for x in range(width):
                b, g, r, a = data[(y * width + x) * 4:(y * width + x) * 4 + 4]
                if tint:
                    b, g, r = 255 - b, 255 - g, 255 - r
                texel = bytes((b, g, r, a))
                row += texel + texel
            rows.append(bytes(row))
        header = bytearray(18)
        header[2] = 2
        struct.pack_into("<HH", header, 12, width * 2, height * 2)
        header[16] = 32
        header[17] = 0x28
        with open(cache / f"{name}.tga", "wb") as handle:
            handle.write(header)
            for row in rows:
                handle.write(row)
                handle.write(row)
        made += 1
    return made


def below_normal() -> None:
    """Engine runs inherit a below-normal priority class (the lanes' CPU rule)."""
    if sys.platform == "win32":
        import ctypes
        kernel32 = ctypes.windll.kernel32
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), 0x4000)


BUDGET = [
    ("classic", []),
    ("msaa2", ["--remaster-msaa", "2"]),
    ("msaa4", ["--remaster-msaa", "4"]),
    ("msaa8", ["--remaster-msaa", "8"]),
    ("anisotropy16", ["--remaster-anisotropy", "16"]),
    ("hires2x", ["--remaster-hires-textures", "{cache}"]),
    ("all", ["--remaster-msaa", "4", "--remaster-anisotropy", "16", "--remaster-hires-textures", "{cache}"]),
    ("remaster", ["--remaster"]),
    ("remaster_ao", ["--remaster", "--remaster-ao"]),
    ("remaster_bloom", ["--remaster", "--remaster-bloom"]),
    ("remaster_tonemap", ["--remaster", "--remaster-tonemap"]),
    ("remaster_post_all", POST_ON + ["--remaster-anisotropy", "16", "--remaster-hires-textures", "{cache}"]),
    ("remaster_fsr_quality", ["--remaster", "--remaster-upscaler", "fsr", "--remaster-quality", "quality"]),
    ("remaster_fsr_quality_post", POST_ON + ["--remaster-upscaler", "fsr", "--remaster-quality", "quality"]),
]


def budget(run: Runner, shots, report: str) -> int:
    """GPU time per frame (timestamps around the whole frame) for each option: 2560x1440, static camera, 600 frames."""
    rows = []
    for shot in shots:
        name, shot_args, _ = shot
        cache = run.out / f"{name}_hires_same"
        if not cache.exists():
            dump = run.out / f"{name}_dump"
            subprocess.run([run.args.exe, "--null", "--headless", "--install", run.args.install, "--module",
                            shot_args[1], "--texture-dump", str(dump), "--no-audio", "--saves-dir",
                            str(run.out / "saves"), "--settings-file", str(run.out / "settings.ini")],
                           capture_output=True, timeout=300, check=False)
            make_cache(dump, cache, False)
        for tag, extra in BUDGET:
            extra = [str(cache) if a == "{cache}" else a for a in extra]
            _, text = run.run((name, shot_args, 600), extra + ["--gpu-times"], "budget_" + tag, size=(2560, 1440))
            match = re.search(r"GPU frame: avg ([0-9.e+-]+) ms, median ([0-9.e+-]+) ms, p95 ([0-9.e+-]+) ms", text)
            if match is None:
                run.fail(f"{name}/{tag}: no GPU frame time")
                continue
            rows.append((name, tag, float(match.group(1)), float(match.group(2)), float(match.group(3))))
            print(f"{name}\t{tag}\tavg {float(match.group(1)):.3f} ms\tmedian {float(match.group(2)):.3f}\tp95 {float(match.group(3)):.3f}")
    if report:
        with open(report, "w", encoding="utf-8") as handle:
            handle.write("shot\tconfig\tgpu_avg_ms\tgpu_median_ms\tgpu_p95_ms\n")
            for row in rows:
                handle.write(f"{row[0]}\t{row[1]}\t{row[2]:.3f}\t{row[3]:.3f}\t{row[4]:.3f}\n")
    return 1 if run.failures else 0


def own_validation(text: str) -> int:
    """Validation messages of the engine: the AMD FSR runtime's own compute shaders trip the layer at
    vkCmdDispatch / vkCreateShaderModule (see check_remaster_frame.py), the screenshot readback once."""
    count = 0
    for line in text.splitlines():
        if "Vulkan validation:" not in line or "has not been acquired from VkSwapchainKHR" in line:
            continue
        if "vkCmdDispatch()" in line or "vkCreateShaderModule()" in line or "duplicate_message_limit" in line:
            continue
        count += 1
    return count


def fsr_checks(run: Runner, shot) -> None:
    """AO, bloom and tonemap at render resolution under the FSR upscaler (quality: render = output / 1.5)."""
    name = shot[0]
    if not (Path(run.args.exe).parent / "amd_fidelityfx_loader_vk.dll").exists():
        print(f"SKIP {name}: FSR checks, amd_fidelityfx_loader_vk.dll is not beside the exe")
        return
    fsr = ["--remaster", "--remaster-upscaler", "fsr", "--remaster-quality", "quality"]
    base, base_text = run.run(shot, fsr, "fsr", validate=True)
    post, post_text = run.run(shot, fsr + ["--remaster-ao", "--remaster-bloom", "--remaster-tonemap"], "fsr_post",
                              validate=True)
    again, _ = run.run(shot, fsr + ["--remaster-ao", "--remaster-bloom", "--remaster-tonemap"], "fsr_post_again")
    if base is None or post is None:
        return
    if "FSR unavailable" in base_text:
        print(f"SKIP {name}: FSR unavailable on this device, the upscale is bilinear")
    width, height, _, _ = read_bmp(post)
    render = re.search(r"Remaster frame: render (\d+)x(\d+) output (\d+)x(\d+)", post_text)
    (run.ok if render and render.group(1, 2) != render.group(3, 4) and (width, height) == (1280, 720) else run.fail)(
        f"{name}: post under FSR runs at render resolution ({render.group(0) if render else 'no frame line'}), "
        f"frame {width}x{height}")
    mean, share = difference(base, post)
    (run.ok if mean > 0.0 else run.fail)(f"{name}: AO/bloom/tonemap change the FSR frame (mean {mean:.3f}, {share:.1%} px)")
    for label in ("AO", "bloom", "tonemap"):
        line = f"Remaster {label}: requested on, using on"
        (run.ok if line in post_text else run.fail)(f"{name}: under FSR '{line}'")
    if again is not None:
        same = again.read_bytes() == post.read_bytes()
        print(f"info {name}: FSR + post repeat run {'byte-identical' if same else 'differs (FSR history)'}")
    base_count, post_count = own_validation(base_text), own_validation(post_text)
    (run.ok if post_count <= base_count else run.fail)(
        f"{name}: engine validation messages FSR {base_count}, FSR + AO/bloom/tonemap {post_count}")


def post_checks(run: Runner, shot, classic: Path) -> None:
    """S16-04: AO, bloom and tonemap on the remaster frame's HDR target."""
    name = shot[0]
    for extra in (["--remaster-ao"], ["--remaster-bloom"], ["--remaster-tonemap"]):
        alone, _ = run.run(shot, extra, "classic" + extra[0].replace("--remaster", ""))
        if alone is not None:
            (run.ok if alone.read_bytes() == classic.read_bytes() else run.fail)(
                f"{name}: {extra[0]} without the remaster frame keeps Classic bytes")
    base, _ = run.run(shot, ["--remaster"], "remaster")
    if base is None:
        return
    base_level = mean_level(base)
    for feature, flag, label in (("ao", "--remaster-ao", "AO"), ("bloom", "--remaster-bloom", "bloom"),
                                 ("tonemap", "--remaster-tonemap", "tonemap")):
        on, text = run.run(shot, ["--remaster", flag], "remaster_" + feature)
        again, _ = run.run(shot, ["--remaster", flag], "remaster_" + feature + "_again")
        if on is None:
            continue
        mean, share = difference(base, on)
        (run.ok if mean > 0.0 else run.fail)(f"{name}: {feature} changes the remaster frame (mean {mean:.3f}, {share:.1%} px)")
        line = f"Remaster {label}: requested on, using on"
        (run.ok if line in text else run.fail)(f"{name}: {feature} reports '{line}'")
        if again is not None:
            (run.ok if again.read_bytes() == on.read_bytes() else run.fail)(f"{name}: {feature} is deterministic")
        level = mean_level(on)
        if feature == "ao":
            (run.ok if level <= base_level + 0.05 else run.fail)(
                f"{name}: AO only darkens (mean level {base_level:.2f} -> {level:.2f})")
        if feature == "tonemap":
            (run.ok if mean < 3.0 else run.fail)(
                f"{name}: tonemap leaves colours below the knee alone (mean difference {mean:.3f})")
        if feature == "bloom":
            (run.ok if abs(level - base_level) < 2.0 else run.fail)(
                f"{name}: bloom keeps the mean level (energy-conserving: {base_level:.2f} -> {level:.2f})")
        fallback, text = run.run(shot, ["--remaster", flag, "--remaster-post-fallback", feature],
                                 "remaster_" + feature + "_fallback")
        if fallback is not None:
            (run.ok if fallback.read_bytes() == base.read_bytes() else run.fail)(
                f"{name}: {feature} fallback == remaster frame without it")
            (run.ok if f"Remaster {label}: requested on, using off" in text else run.fail)(
                f"{name}: {feature} fallback reports off")
    resized, _ = run.run(shot, POST_ON + ["--resize-at", "30:960x540"], "remaster_post_resize")
    if resized is not None:
        width, height, _, _ = read_bmp(resized)
        (run.ok if (width, height) == (960, 540) and colours(resized) >= 64 else run.fail)(
            f"{name}: remaster post resize to 960x540 ({width}x{height})")
    fsr_checks(run, shot)
    _, base_text = run.run(shot, ["--remaster"], "validate_remaster", validate=True)
    _, post_text = run.run(shot, POST_ON, "validate_remaster_post", validate=True)
    base_count = base_text.count("Vulkan validation:")
    post_count = post_text.count("Vulkan validation:")
    (run.ok if post_count <= base_count else run.fail)(
        f"{name}: validation messages remaster {base_count}, remaster + AO/bloom/tonemap {post_count}")


def main() -> int:
    below_normal()
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--report", default="")
    parser.add_argument("--shots", default="", help="comma list of shot names (default: all)")
    parser.add_argument("--budget", action="store_true",
                        help="only measure GPU frame time per option (--gpu-times, 600 frames) into --report")
    args = parser.parse_args()
    run = Runner(args)
    run.out.mkdir(parents=True, exist_ok=True)
    wanted = [s for s in args.shots.split(",") if s]
    shots = [s for s in SHOTS if not wanted or s[0] in wanted]

    if args.budget:
        return budget(run, shots, args.report)

    for shot in shots:
        name = shot[0]
        classic, _ = run.run(shot, [], "classic")
        if classic is None:
            continue
        if colours(classic) < 64:
            run.fail(f"{name}: classic frame is nearly blank")
        off, _ = run.run(shot, ["--remaster-msaa", "1", "--remaster-anisotropy", "1"], "off")
        if off is not None:
            (run.ok if off.read_bytes() == classic.read_bytes() else run.fail)(f"{name}: options off == classic")

        for feature, extra, log_line in (
            ("msaa", ["--remaster-msaa", "4"], "Remaster MSAA: requested 4x, using 4x"),
            ("anisotropy", ["--remaster-anisotropy", "16"], "Remaster anisotropy: requested 16x, using 16x"),
        ):
            on, text = run.run(shot, extra, feature)
            again, _ = run.run(shot, extra, feature + "_again")
            if on is not None:
                mean, share = difference(classic, on)
                (run.ok if mean > 0.0 else run.fail)(f"{name}: {feature} changes the frame (mean {mean:.3f}, {share:.1%} px)")
                (run.ok if log_line in text else run.fail)(f"{name}: {feature} reports '{log_line}'")
                if again is not None:
                    (run.ok if again.read_bytes() == on.read_bytes() else run.fail)(f"{name}: {feature} is deterministic")
            fallback, text = run.run(shot, extra + ["--remaster-post-fallback", feature], feature + "_fallback")
            if fallback is not None:
                (run.ok if fallback.read_bytes() == classic.read_bytes() else run.fail)(
                    f"{name}: {feature} fallback == classic")
                (run.ok if "using 1x" in text else run.fail)(f"{name}: {feature} fallback reports 1x")

        # High-resolution textures: copies of the shipped texels, then tinted copies.
        dump = run.out / f"{name}_dump"
        if dump.exists():
            shutil.rmtree(dump)
        module = shot[1][1]
        subprocess.run([args.exe, "--null", "--headless", "--install", args.install, "--module", module,
                        "--texture-dump", str(dump), "--no-audio", "--saves-dir", str(run.out / "saves"),
                        "--settings-file", str(run.out / "settings.ini")],
                       capture_output=True, timeout=300, check=False)
        if not (dump / "list.tsv").exists():
            run.fail(f"{name}: --texture-dump wrote nothing")
            continue
        same_cache = run.out / f"{name}_hires_same"
        tint_cache = run.out / f"{name}_hires_tint"
        made = make_cache(dump, same_cache, False)
        make_cache(dump, tint_cache, True)
        same, text = run.run(shot, ["--remaster-hires-textures", str(same_cache)], "hires_same")
        if same is not None:
            replaced = re.search(r"hires textures: replaced (\d+) refused (\d+)", text)
            count = int(replaced.group(1)) if replaced else 0
            (run.ok if count > 0 else run.fail)(f"{name}: hires replaced {count} of {made} textures")
            mean, share = difference(classic, same)
            (run.ok if mean < 3.0 else run.fail)(
                f"{name}: 2x copies of the shipped texels stay close to classic (mean {mean:.3f}, {share:.1%} px)")
        tint, _ = run.run(shot, ["--remaster-hires-textures", str(tint_cache)], "hires_tint")
        if tint is not None:
            mean, _ = difference(classic, tint)
            (run.ok if mean > 10.0 else run.fail)(f"{name}: tinted replacements reach the frame (mean {mean:.3f})")
        install_cache, text = run.run(shot, ["--remaster-hires-textures", args.install], "hires_install")
        if install_cache is not None:
            (run.ok if install_cache.read_bytes() == classic.read_bytes() and "inside the game install" in text
             else run.fail)(f"{name}: a cache folder inside the install is refused")

        # GL keeps Classic with every option.
        gl_classic, _ = run.run(shot, [], "gl_classic", backend="opengl")
        gl_all, _ = run.run(shot, ALL_ON + ["--remaster-hires-textures", str(tint_cache)], "gl_all", backend="opengl")
        if gl_classic is not None and gl_all is not None:
            (run.ok if gl_classic.read_bytes() == gl_all.read_bytes() else run.fail)(f"{name}: GL keeps Classic")

        # Resize with every option on.
        resized, _ = run.run(shot, ALL_ON + ["--remaster-hires-textures", str(same_cache), "--resize-at", "30:960x540"], "resize")
        if resized is not None:
            width, height, _, _ = read_bmp(resized)
            (run.ok if (width, height) == (960, 540) and colours(resized) >= 64 else run.fail)(
                f"{name}: resize to 960x540 with every option on ({width}x{height})")

        # Validation layers: no message the Classic run does not also report.
        _, base_text = run.run(shot, [], "validate_classic", validate=True)
        _, all_text = run.run(shot, ALL_ON + ["--remaster-hires-textures", str(same_cache)], "validate_all", validate=True)
        if "VK_LAYER_KHRONOS_validation is not installed" in all_text:
            run.fail(f"{name}: the validation layer is not installed")
        base = base_text.count("Vulkan validation:")
        extra = all_text.count("Vulkan validation:")
        (run.ok if extra <= base else run.fail)(f"{name}: validation messages classic {base}, every option {extra}")

        post_checks(run, shot, classic)

    if args.report:
        with open(args.report, "w", encoding="utf-8") as handle:
            handle.write("shot\tconfig\tavg_ms_per_frame\n")
            for name, tag, ms in run.times:
                handle.write(f"{name}\t{tag}\t{ms:.3f}\n")
    if run.failures:
        print(f"{len(run.failures)} check(s) failed")
        return 1
    print("remaster post gate passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
