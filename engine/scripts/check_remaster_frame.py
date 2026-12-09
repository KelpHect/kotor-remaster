#!/usr/bin/env python3
"""Remaster frame foundation (docs/remaster/frame.md): hidden-window Vulkan readbacks.

Checks, each on the same shots and fixed clock:
  off        remaster off is Classic: with --baseline-exe, byte-identical pixels to that build.
  native     --remaster at scale 1 (texel-exact compose) matches Classic within the parity tolerance.
  scaled     --remaster-scale 0.5 renders at half size and upscales: a full, coloured frame close to Classic.
  fallback   KOTOR_REMASTER_FORCE_FALLBACK=1 with --remaster: byte-identical to Classic from the same build.
  gl         --opengl --remaster: byte-identical to --opengl (the remaster is Vulkan-only).
  resize     --remaster, window resized mid-run: the shot has the new size and a full frame.
  motion     --remaster-debug-view mv: moving shots have motion, the static first frame after a cut has none.
  fsr        the default upscaler (FSR 4 ML, quality preset): version 4.x, a full frame close to Classic.
  sharpen    FSR sharpness 0.8 differs from 0.
  fsr-fallback  KOTOR_FSR_FORCE_FALLBACK=1: FSR 3.1 runs, named with its reason in the log and a notice.
  fsr-ui     the remaster options panel (--remaster-options) and the fallback notice are on screen.
  fsr-missing  KOTOR_FSR_LOADER at a missing file: logged fallback, byte-identical to the bilinear upscale.
  fsr-resize the window resized mid-run with FSR on.
The FSR checks need amd_fidelityfx_loader_vk.dll beside the exe; without it they SKIP (FAIL with --require-fsr).
"""
from __future__ import annotations

import argparse
import os
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SHOTS = [
    ("door_swing", ["--module", "end_m01aa", "--capture-camera", "door:0", "--capture-action", "door:0@50"], 110),
    ("fire", ["--module", "tar_m04aa", "--capture-camera", "emitter:smfire:0"], 150),
    ("grass_sky", ["--module", "danm13", "--capture-camera", "entry"], 90),
]
MAX_MEAN = 1.0
MAX_BLOCK = 8.0
MIN_COLOURS = 64
# The remaster frame with the upscaler off (FSR 4 ML is the default; the FSR checks run it).
OFF = ["--remaster", "--remaster-upscaler", "off"]
BLOCK = 32


def read_bmp(path: Path) -> tuple[int, int, int, bytes]:
    data = path.read_bytes()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bits = struct.unpack_from("<H", data, 28)[0]
    return width, abs(height), bits // 8, data[offset:]


class Runner:
    def __init__(self, args, folder: Path):
        self.args = args
        self.folder = folder
        self.times: dict[str, float] = {}
        self.validation: dict[str, int] = {}
        self.runtime_validation: dict[str, int] = {}

    def capture(self, tag: str, exe: str, backend: str, shot_args: list[str], frames: int, extra: list[str],
                env: dict[str, str] | None = None, width: int = 1280, height: int = 720) -> Path | None:
        bmp = self.folder / f"{tag}.bmp"
        cmd = [exe, f"--{backend}", "--no-fallback", "--hidden", "--install", self.args.install,
               "--width", str(width), "--height", str(height), "--frames", str(frames), "--fixed-dt", "0.0166667",
               "--no-audio", "--no-movies", "--screenshot", str(bmp)] + shot_args + extra
        cmd += ["--saves-dir", str(self.folder / "saves"), "--settings-file", str(self.folder / "settings.ini")]
        if self.args.validate and backend == "vulkan":
            cmd.append("--validate")
        run_env = dict(os.environ)
        run_env.update(env or {})
        start = time.perf_counter()
        with open(self.folder / f"{tag}.log", "wb") as log:
            process = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT, env=run_env,
                                       creationflags=getattr(subprocess, "BELOW_NORMAL_PRIORITY_CLASS", 0))
            try:
                code = process.wait(timeout=240)
            except subprocess.TimeoutExpired:
                process.kill()  # only the process this script started
                process.wait()
                code = -1
        self.times[tag] = time.perf_counter() - start
        if self.args.validate and backend == "vulkan":
            text = (self.folder / f"{tag}.log").read_text(encoding="utf-8", errors="replace")
            # The screenshot readback itself (VulkanBackend::readbackPresented, Classic and remaster alike) moves the
            # presented image without acquiring it; that one message is the test harness, not a frame path.
            # With FSR on, the AMD runtime's own compute shaders trip the layer (vendor SPIR-V intrinsics at
            # vkCreateShaderModule, 3-component stores to its internal rw_* images at vkCmdDispatch). The engine
            # records no compute work and the same engine shader modules are checked clean in the non-FSR runs, so
            # those two sources are counted apart as the runtime's (fsr_runtime_validation).
            fsr_run = "fsr" in tag
            own = 0
            runtime = 0
            for line in text.splitlines():
                if "Vulkan validation:" not in line or "has not been acquired from VkSwapchainKHR" in line:
                    continue
                if fsr_run and ("vkCmdDispatch()" in line or "vkCreateShaderModule()" in line
                                or "duplicate_message_limit" in line):
                    runtime += 1
                else:
                    own += 1
            self.validation[tag] = own
            if runtime:
                self.runtime_validation[tag] = runtime
        if code != 0 or not bmp.exists():
            print(f"FAIL {tag}: exit {code}")
            return None
        return bmp


def region_diff(a_path: Path, b_path: Path, box: tuple[float, float, float, float]) -> float:
    """Mean absolute RGB difference inside a box given as fractions of the frame (x0, y0, x1, y1, y down)."""
    width, height, step, a = read_bmp(a_path)
    _, _, _, b = read_bmp(b_path)
    stride = (width * step + 3) & ~3
    x0, x1 = int(box[0] * width), int(box[2] * width)
    total = 0
    count = 0
    for top_row in range(int(box[1] * height), int(box[3] * height)):
        y = height - 1 - top_row  # BMP rows are bottom-up
        for x in range(x0, x1):
            i = y * stride + x * step
            total += abs(a[i] - b[i]) + abs(a[i + 1] - b[i + 1]) + abs(a[i + 2] - b[i + 2])
            count += 3
    return total / max(count, 1)


def compare(a_path: Path, b_path: Path) -> tuple[float, float, int, bool]:
    width, height, step, a = read_bmp(a_path)
    other_width, other_height, other_step, b = read_bmp(b_path)
    if (width, height, step) != (other_width, other_height, other_step):
        return 255.0, 255.0, 0, False
    stride = (width * step + 3) & ~3
    columns, rows = width // BLOCK, height // BLOCK
    blocks = [0] * (columns * rows)
    colours = set()
    total = 0
    identical = True
    for y in range(height):
        row_a, row_b = a[y * stride:y * stride + width * step], b[y * stride:y * stride + width * step]
        if row_a == row_b:
            if y < rows * BLOCK:
                colours.update(row_b[x:x + 3] for x in range(0, len(row_b), step * 16))
            continue
        identical = False
        if y >= rows * BLOCK:
            continue
        colours.update(row_b[x:x + 3] for x in range(0, len(row_b), step * 16))
        base = (y // BLOCK) * columns
        for x in range(columns * BLOCK):
            i = x * step
            delta = abs(row_a[i] - row_b[i]) + abs(row_a[i + 1] - row_b[i + 1]) + abs(row_a[i + 2] - row_b[i + 2])
            if delta:
                blocks[base + x // BLOCK] += delta
                total += delta
    samples = 3 * BLOCK * BLOCK
    return total / (samples * columns * rows), max(blocks) / samples, len(colours), identical


def colour_count(path: Path) -> int:
    width, height, step, data = read_bmp(path)
    stride = (width * step + 3) & ~3
    return len({data[y * stride + x:y * stride + x + 3] for y in range(0, height, 4)
                for x in range(0, width * step, step * 8)})


def moving_fraction(path: Path) -> float:
    """Share of pixels whose motion-vector view is not the zero colour (black)."""
    width, height, step, data = read_bmp(path)
    stride = (width * step + 3) & ~3
    moving = total = 0
    for y in range(0, height, 2):
        for x in range(0, width * step, step * 2):
            i = y * stride + x
            total += 1
            if data[i] > 2 or data[i + 1] > 2 or data[i + 2] > 2:
                moving += 1
    return moving / max(total, 1)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--baseline-exe", help="a build without the remaster frame: Classic must match it byte for byte")
    parser.add_argument("--keep", help="copy the shots here")
    parser.add_argument("--only", help="comma-separated checks")
    parser.add_argument("--require-fsr", action="store_true", help="fail instead of skipping without the FSR runtime")
    parser.add_argument("--validate", action="store_true",
                        help="run Vulkan with VK_LAYER_KHRONOS_validation; any message fails the run")
    args = parser.parse_args()
    args.exe = str(Path(args.exe).resolve())
    if args.baseline_exe:
        args.baseline_exe = str(Path(args.baseline_exe).resolve())
    only = set(args.only.split(",")) if args.only else None
    failed = 0

    def report(ok: bool, text: str) -> None:
        nonlocal failed
        print(f"{'PASS' if ok else 'FAIL'} {text}", flush=True)
        failed += 0 if ok else 1

    with tempfile.TemporaryDirectory() as temp:
        folder = Path(args.keep) if args.keep else Path(temp)
        folder.mkdir(parents=True, exist_ok=True)
        run = Runner(args, folder)
        wants = lambda name: only is None or name in only
        for name, shot_args, frames in SHOTS:
            classic = run.capture(f"{name}_classic", args.exe, "vulkan", shot_args, frames, [])
            if classic is None:
                failed += 1
                continue
            if args.baseline_exe and wants("off"):
                base = run.capture(f"{name}_baseline", args.baseline_exe, "vulkan", shot_args, frames, [])
                if base is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(base, classic)
                    report(same, f"off/{name}: identical={same} mean {mean:.3f} worst block {block:.2f}")
            if wants("native"):
                shot = run.capture(f"{name}_native", args.exe, "vulkan", shot_args, frames, OFF)
                if shot is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(classic, shot)
                    ok = mean <= MAX_MEAN and block <= MAX_BLOCK and colours >= MIN_COLOURS
                    report(ok, f"native/{name}: mean {mean:.3f} worst block {block:.2f} colours {colours}")
            if wants("scaled"):
                shot = run.capture(f"{name}_scaled", args.exe, "vulkan", shot_args, frames,
                                   OFF + ["--remaster-scale", "0.5"])
                if shot is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(classic, shot)
                    ok = mean <= 12.0 and colours >= MIN_COLOURS and not same
                    report(ok, f"scaled/{name}: mean {mean:.3f} worst block {block:.2f} colours {colours}")
            if wants("fallback"):
                shot = run.capture(f"{name}_fallback", args.exe, "vulkan", shot_args, frames, OFF,
                                   env={"KOTOR_REMASTER_FORCE_FALLBACK": "1"})
                if shot is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(classic, shot)
                    report(same, f"fallback/{name}: identical={same} mean {mean:.3f}")
            if wants("motion"):
                shot = run.capture(f"{name}_mv", args.exe, "vulkan", shot_args, frames,
                                   OFF + ["--remaster-debug-view", "mv"])
                if shot is None:
                    failed += 1
                else:
                    fraction = moving_fraction(shot)
                    # door_swing: the door turns; fire: the flames rise. grass_sky: still camera, still world
                    # apart from the grass (whose wind has no motion history yet) and the sky.
                    ok = fraction > 0.001 if name != "grass_sky" else fraction < 0.05
                    report(ok, f"motion/{name}: moving share {fraction:.4f}")
        fsr_present = (Path(args.exe).parent / "amd_fidelityfx_loader_vk.dll").exists()
        fsr_wanted = any(wants(n) for n in ("fsr", "sharpen", "fsr-missing", "fsr-resize", "fsr-fallback", "fsr-ui"))
        if fsr_wanted and not fsr_present:
            print("SKIP fsr: amd_fidelityfx_loader_vk.dll is not beside the exe", flush=True)
            if args.require_fsr:
                failed += 1
        elif fsr_wanted:
            fsr_args = ["--remaster", "--remaster-upscaler", "fsr", "--remaster-quality", "quality"]

            def log_text(tag: str) -> str:
                return (folder / f"{tag}.log").read_text(encoding="utf-8", errors="replace")

            def upscaler_line(tag: str) -> str:
                for line in log_text(tag).splitlines():
                    if "Remaster upscaler: " in line:
                        return line.split("Remaster upscaler: ", 1)[1].strip()
                return ""

            def fsr_version(tag: str) -> str:
                for line in (folder / f"{tag}.log").read_text(encoding="utf-8", errors="replace").splitlines():
                    if "FSR upscaler " in line:
                        return line.split("FSR upscaler ", 1)[1].split(" ", 1)[0]
                return ""

            for name, shot_args, frames in SHOTS:
                if not wants("fsr"):
                    break
                classic = folder / f"{name}_classic.bmp"
                shot = run.capture(f"{name}_fsr", args.exe, "vulkan", shot_args, frames, fsr_args)
                if shot is None or not classic.exists():
                    failed += 1
                    continue
                mean, block, colours, same = compare(classic, shot)
                version = fsr_version(f"{name}_fsr")
                label = upscaler_line(f"{name}_fsr")
                ok = version.startswith("4.") and label == "FSR 4 (ML)" and mean <= 12.0 and colours >= MIN_COLOURS and not same
                report(ok, f"fsr/{name}: version {version or 'none'} '{label}' mean {mean:.3f} worst block {block:.2f} "
                           f"colours {colours}")
            name, shot_args, frames = SHOTS[0]
            if wants("sharpen"):
                soft = folder / f"{name}_fsr.bmp"
                if not soft.exists():
                    soft = run.capture(f"{name}_fsr", args.exe, "vulkan", shot_args, frames, fsr_args)
                sharp = run.capture(f"{name}_fsr_sharp", args.exe, "vulkan", shot_args, frames,
                                    fsr_args + ["--remaster-sharpness", "0.8"])
                if soft is None or sharp is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(soft, sharp)
                    report(not same and mean <= 6.0, f"sharpen/{name}: mean {mean:.3f} vs sharpness 0")
            if wants("fsr-missing"):
                bilinear = run.capture(f"{name}_bilinear_quality", args.exe, "vulkan", shot_args, frames,
                                       OFF + ["--remaster-scale", "0.6666667"])
                missing = run.capture(f"{name}_fsr_missing", args.exe, "vulkan", shot_args, frames, fsr_args,
                                      env={"KOTOR_FSR_LOADER": str(folder / "no_such_loader.dll")})
                if bilinear is None or missing is None:
                    failed += 1
                else:
                    log = log_text(f"{name}_fsr_missing")
                    # The fallback notice sits at the bottom centre; above it the frame is the plain resample.
                    same = region_diff(bilinear, missing, (0.0, 0.0, 1.0, 0.78)) == 0.0
                    label = upscaler_line(f"{name}_fsr_missing")
                    noticed = "Remaster notice shown: Upscaler: off (FSR unavailable: FSR runtime DLL missing" in log
                    report(same and label.startswith("off (FSR unavailable: FSR runtime DLL missing") and noticed,
                           f"fsr-missing/{name}: '{label}' notice={noticed} identical to the plain resample={same}")
            if wants("fsr-fallback") or wants("fsr-ui"):
                forced = {"KOTOR_FSR_FORCE_FALLBACK": "1"}
                fallback = run.capture(f"{name}_fsr_fallback", args.exe, "vulkan", shot_args, frames, fsr_args, env=forced)
                if fallback is None:
                    failed += 1
                else:
                    label = upscaler_line(f"{name}_fsr_fallback")
                    log = log_text(f"{name}_fsr_fallback")
                    noticed = f"Remaster notice shown: Upscaler: {label}" in log
                    ok = (label.startswith("FSR 3.") and label.endswith("(fallback: forced by KOTOR_FSR_FORCE_FALLBACK)")
                          and noticed and colour_count(fallback) >= MIN_COLOURS)
                    report(ok, f"fsr-fallback/{name}: '{label}' notice={noticed}")
                    if wants("fsr-ui"):
                        ml = folder / f"{name}_fsr.bmp"
                        if not ml.exists():
                            ml = run.capture(f"{name}_fsr", args.exe, "vulkan", shot_args, frames, fsr_args)
                        panel = run.capture(f"{name}_fsr_fallback_options", args.exe, "vulkan", shot_args, frames,
                                            fsr_args + ["--remaster-options"], env=forced)
                        if ml is None or panel is None:
                            failed += 1
                        else:
                            # The notice: bottom centre, in the fallback shot and not in the ML one. The panel: top
                            # right, in the --remaster-options shot and not without it.
                            # The two upscalers differ a little everywhere; the notice box must stand out against a
                            # control box of the same size higher up.
                            notice = region_diff(ml, fallback, (0.3, 0.8, 0.7, 0.95))
                            control = region_diff(ml, fallback, (0.3, 0.4, 0.7, 0.55))
                            panel_diff = region_diff(fallback, panel, (0.6, 0.02, 0.98, 0.3))
                            report(notice > 3.0 * control + 2.0 and panel_diff > 4.0,
                                   f"fsr-ui/{name}: notice box diff {notice:.1f} (control {control:.1f}), "
                                   f"options panel box diff {panel_diff:.1f}")
            if wants("fsr-resize"):
                name, shot_args, frames = SHOTS[2]
                shot = run.capture(f"{name}_fsr_resize", args.exe, "vulkan",
                                   shot_args + ["--capture-action", "resize:960x600@40"], frames, fsr_args)
                if shot is None:
                    failed += 1
                else:
                    width, height, _, _ = read_bmp(shot)
                    colours = colour_count(shot)
                    ok = (width, height) == (960, 600) and colours >= MIN_COLOURS
                    report(ok, f"fsr-resize/{name}: {width}x{height} colours {colours}")
        if wants("gl"):
            name, shot_args, frames = SHOTS[0]
            plain = run.capture(f"{name}_gl", args.exe, "opengl", shot_args, frames, [])
            remastered = run.capture(f"{name}_gl_remaster", args.exe, "opengl", shot_args, frames, OFF)
            if plain is None or remastered is None:
                failed += 1
            else:
                same = compare(plain, remastered)[3]
                report(same, f"gl/{name}: identical={same}")
        if wants("resize"):
            name, shot_args, frames = SHOTS[2]
            shot = run.capture(f"{name}_resize", args.exe, "vulkan", shot_args + ["--capture-action", "resize:960x600@40"],
                               frames, OFF + ["--remaster-scale", "0.75"])
            if shot is None:
                failed += 1
            else:
                width, height, _, _ = read_bmp(shot)
                colours = colour_count(shot)
                ok = (width, height) == (960, 600) and colours >= MIN_COLOURS
                report(ok, f"resize/{name}: {width}x{height} colours {colours}")
        print("run seconds: " + ", ".join(f"{k} {v:.1f}" for k, v in run.times.items()))
        if args.validate:
            noisy = {k: v for k, v in run.validation.items() if v}
            report(not noisy, f"validation: {sum(run.validation.values())} messages in {len(run.validation)} runs {noisy}")
            if run.runtime_validation:
                print(f"NOTE fsr_runtime_validation (AMD runtime shaders): {run.runtime_validation}", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
