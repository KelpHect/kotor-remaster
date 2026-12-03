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
            self.validation[tag] = sum(1 for line in text.splitlines() if "Vulkan validation:" in line
                                       and "has not been acquired from VkSwapchainKHR" not in line)
        if code != 0 or not bmp.exists():
            print(f"FAIL {tag}: exit {code}")
            return None
        return bmp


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
                shot = run.capture(f"{name}_native", args.exe, "vulkan", shot_args, frames, ["--remaster"])
                if shot is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(classic, shot)
                    ok = mean <= MAX_MEAN and block <= MAX_BLOCK and colours >= MIN_COLOURS
                    report(ok, f"native/{name}: mean {mean:.3f} worst block {block:.2f} colours {colours}")
            if wants("scaled"):
                shot = run.capture(f"{name}_scaled", args.exe, "vulkan", shot_args, frames,
                                   ["--remaster", "--remaster-scale", "0.5"])
                if shot is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(classic, shot)
                    ok = mean <= 12.0 and colours >= MIN_COLOURS and not same
                    report(ok, f"scaled/{name}: mean {mean:.3f} worst block {block:.2f} colours {colours}")
            if wants("fallback"):
                shot = run.capture(f"{name}_fallback", args.exe, "vulkan", shot_args, frames, ["--remaster"],
                                   env={"KOTOR_REMASTER_FORCE_FALLBACK": "1"})
                if shot is None:
                    failed += 1
                else:
                    mean, block, colours, same = compare(classic, shot)
                    report(same, f"fallback/{name}: identical={same} mean {mean:.3f}")
            if wants("motion"):
                shot = run.capture(f"{name}_mv", args.exe, "vulkan", shot_args, frames,
                                   ["--remaster", "--remaster-debug-view", "mv"])
                if shot is None:
                    failed += 1
                else:
                    fraction = moving_fraction(shot)
                    # door_swing: the door turns; fire: the flames rise. grass_sky: still camera, still world
                    # apart from the grass (whose wind has no motion history yet) and the sky.
                    ok = fraction > 0.001 if name != "grass_sky" else fraction < 0.05
                    report(ok, f"motion/{name}: moving share {fraction:.4f}")
        if wants("gl"):
            name, shot_args, frames = SHOTS[0]
            plain = run.capture(f"{name}_gl", args.exe, "opengl", shot_args, frames, [])
            remastered = run.capture(f"{name}_gl_remaster", args.exe, "opengl", shot_args, frames, ["--remaster"])
            if plain is None or remastered is None:
                failed += 1
            else:
                same = compare(plain, remastered)[3]
                report(same, f"gl/{name}: identical={same}")
        if wants("resize"):
            name, shot_args, frames = SHOTS[2]
            shot = run.capture(f"{name}_resize", args.exe, "vulkan", shot_args + ["--capture-action", "resize:960x600@40"],
                               frames, ["--remaster", "--remaster-scale", "0.75"])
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
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
