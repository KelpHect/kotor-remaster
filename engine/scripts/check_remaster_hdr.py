#!/usr/bin/env python3
"""Remaster HDR display output (docs/remaster/frame.md "HDR display output"): hidden-window readbacks decoded to nits.

Each HDR run writes <shot>.bmp (an SDR preview) and <shot>.bmp.hdr.raw (the swapchain words). Checks:
  calibration  --remaster-hdr-calibrate pattern, decoded from PQ:
                 black floor   the first black step is the black floor (0 nits: code 0)
                 paper white   the UI-white patch and the scene-white patch are paper white (+-3%)
                 hue ramp      six hues from 0 to 4x scene white keep their chromaticity (no hue shift), and
                               the ramp never exceeds the peak
  scene        a real frame (the fire emitter, additive overbright light): every pixel <= peak (+ PQ step)
  hdr post     --remaster-tonemap leaves the HDR frame bit-identical (the SDR tone map is off with HDR
               output); --remaster-ao --remaster-bloom change it and stay <= peak
  scrgb        the same pattern through scRGB: paper white within 3%
  sdr          --remaster without --remaster-hdr: the SDR swapchain, no raw dump (SDR path unchanged)
A display that is not in HDR mode may not offer an HDR swapchain format; the HDR checks then report SKIP
(exit 0 with --allow-skip).
"""
from __future__ import annotations

import argparse
import math
import os
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

M1, M2 = 0.1593017578125, 78.84375
C1, C2, C3 = 0.8359375, 18.8515625, 18.6875
TO_709 = ((1.6604910, -0.5876411, -0.0728499), (-0.1245505, 1.1328999, -0.0083494), (-0.0181508, -0.1005789, 1.1187297))


def pq_to_nits(code: float) -> float:
    e = max(min(code, 1.0), 0.0) ** (1.0 / M2)
    return 10000.0 * (max(e - C1, 0.0) / (C2 - C3 * e)) ** (1.0 / M1)


def half(h: int) -> float:
    return struct.unpack("<e", struct.pack("<H", h))[0]


class Raw:
    def __init__(self, path: Path):
        data = path.read_bytes()
        magic, self.width, self.height, self.mode = struct.unpack_from("<4I", data, 0)
        assert magic == 0x5244484B, "not a KHDR dump"
        self.data = data[16:]

    def nits709(self, x: int, y: int) -> tuple[float, float, float]:
        if self.mode == 2:
            h = struct.unpack_from("<4H", self.data, (y * self.width + x) * 8)
            return half(h[0]) * 80.0, half(h[1]) * 80.0, half(h[2]) * 80.0
        p = struct.unpack_from("<I", self.data, (y * self.width + x) * 4)[0]
        c = [pq_to_nits(((p >> shift) & 1023) / 1023.0) for shift in (0, 10, 20)]
        return tuple(sum(TO_709[r][k] * c[k] for k in range(3)) for r in range(3))

    def max_channel_2020(self, x: int, y: int) -> float:
        if self.mode == 2:
            return max(self.nits709(x, y))
        p = struct.unpack_from("<I", self.data, (y * self.width + x) * 4)[0]
        return max(pq_to_nits(((p >> shift) & 1023) / 1023.0) for shift in (0, 10, 20))

    def at(self, u: float, v: float) -> tuple[float, float, float]:
        return self.nits709(min(int(u * self.width), self.width - 1), min(int(v * self.height), self.height - 1))


def run(args, folder: Path, tag: str, extra: list[str], shot: list[str], frames: int) -> tuple[Path, str] | None:
    bmp = folder / f"{tag}.bmp"
    log = folder / f"{tag}.log"
    cmd = [args.exe, "--vulkan", "--no-fallback", "--hidden", "--install", args.install, "--width", "1280",
           "--height", "720", "--frames", str(frames), "--fixed-dt", "0.0166667", "--no-audio", "--no-movies",
           "--screenshot", str(bmp), "--saves-dir", str(folder / "saves"), "--settings-file",
           str(folder / "settings.ini")] + shot + extra
    if args.validate:
        cmd.append("--validate")
    with open(log, "wb") as out:
        process = subprocess.Popen(cmd, stdout=out, stderr=subprocess.STDOUT,
                                   creationflags=getattr(subprocess, "BELOW_NORMAL_PRIORITY_CLASS", 0))
        try:
            code = process.wait(timeout=240)
        except subprocess.TimeoutExpired:
            process.kill()  # only the process this script started
            process.wait()
            code = -1
    text = log.read_text(encoding="utf-8", errors="replace")
    if code != 0 or not bmp.exists():
        print(f"FAIL {tag}: exit {code}")
        return None
    return bmp, text


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--keep", help="keep the shots and logs here")
    parser.add_argument("--allow-skip", action="store_true", help="exit 0 when no HDR swapchain format is offered")
    parser.add_argument("--validate", action="store_true")
    parser.add_argument("--peak", type=float, default=1000.0)
    parser.add_argument("--paper-white", type=float, default=200.0)
    args = parser.parse_args()
    args.exe = str(Path(args.exe).resolve())
    failed = 0
    skipped = False

    def report(ok: bool, text: str) -> None:
        nonlocal failed
        print(f"{'PASS' if ok else 'FAIL'} {text}", flush=True)
        failed += 0 if ok else 1

    levels = ["--remaster-hdr-peak", str(args.peak), "--remaster-hdr-paper-white", str(args.paper_white),
              "--remaster-hdr-black", "0"]
    calibration_shot = ["--module", "danm13", "--capture-camera", "entry"]
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(args.keep) if args.keep else Path(temp)
        folder.mkdir(parents=True, exist_ok=True)
        for mode in ("hdr10", "scrgb"):
            result = run(args, folder, f"calibration_{mode}",
                         ["--remaster", "--remaster-hdr", mode, "--remaster-hdr-calibrate"] + levels,
                         calibration_shot, 60)
            if result is None:
                failed += 1
                continue
            bmp, log = result
            raw_path = Path(str(bmp) + ".hdr.raw")
            if not raw_path.exists():
                print(f"SKIP {mode}: no HDR swapchain (log: {[l for l in log.splitlines() if 'HDR' in l][:3]})")
                skipped = True
                continue
            raw = Raw(raw_path)
            expect_mode = 1 if mode == "hdr10" else 2
            if raw.mode != expect_mode:
                print(f"NOTE {mode}: the surface gave mode {raw.mode} instead")
            # Black floor: first step of the top band.
            black = max(raw.at(0.06, 0.12))
            report(black <= 0.01, f"{mode} black floor: {black:.4f} nits (expect 0)")
            # Paper white: UI-white (left) and scene-white (right) patches.
            for name, u in (("ui", 0.3), ("scene", 0.7)):
                r, g, b = raw.at(u, 0.62)
                lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
                ok = abs(lum - args.paper_white) <= 0.03 * args.paper_white
                report(ok, f"{mode} paper white ({name}): {lum:.1f} nits (expect {args.paper_white:.0f})")
            # Hue ramp: chromaticity constant along each row, never above the peak.
            worst_shift = 0.0
            worst_peak = 0.0
            for hue in range(6):
                v = 0.75 + (hue + 0.5) / 6.0 * 0.25
                reference = None
                for step in range(1, 40):
                    u = step / 40.0
                    x = min(int(u * raw.width), raw.width - 1)
                    y = min(int(v * raw.height), raw.height - 1)
                    worst_peak = max(worst_peak, raw.max_channel_2020(x, y))
                    rgb = raw.nits709(x, y)
                    total = sum(max(c, 0.0) for c in rgb)
                    if max(rgb) < 2.0 or total <= 0.0:
                        continue  # 10-bit PQ steps dominate near black
                    chroma = tuple(max(c, 0.0) / total for c in rgb)
                    if reference is None:
                        reference = chroma
                    worst_shift = max(worst_shift, max(abs(a - b) for a, b in zip(chroma, reference)))
            report(worst_shift <= 0.02, f"{mode} hue ramp: worst chromaticity shift {worst_shift:.4f} (<= 0.02)")
            report(worst_peak <= args.peak * 1.01,
                   f"{mode} hue ramp max: {worst_peak:.1f} nits (peak {args.peak:.0f})")
        if not skipped:
            result = run(args, folder, "scene_hdr10", ["--remaster", "--remaster-hdr", "hdr10"] + levels,
                         ["--module", "tar_m04aa", "--capture-camera", "emitter:smfire:0"], 150)
            if result is None:
                failed += 1
            else:
                raw_path = Path(str(result[0]) + ".hdr.raw")
                if raw_path.exists():
                    raw = Raw(raw_path)
                    brightest = max(raw.max_channel_2020(x, y) for y in range(0, raw.height, 2)
                                    for x in range(0, raw.width, 2))
                    report(brightest <= args.peak * 1.01, f"scene max: {brightest:.1f} nits (peak {args.peak:.0f})")
                else:
                    report(False, "scene: no HDR dump")
                # rm-post on HDR output: the SDR tone map stays off (the output pass maps to the display), so
                # --remaster-tonemap leaves the HDR frame bit-identical; AO and bloom still apply and stay <= peak.
                fire = ["--module", "tar_m04aa", "--capture-camera", "emitter:smfire:0"]
                tonemap = run(args, folder, "scene_hdr10_tonemap",
                              ["--remaster", "--remaster-hdr", "hdr10", "--remaster-tonemap"] + levels, fire, 150)
                post = run(args, folder, "scene_hdr10_post",
                           ["--remaster", "--remaster-hdr", "hdr10", "--remaster-ao", "--remaster-bloom"] + levels,
                           fire, 150)
                plain = raw_path.read_bytes() if raw_path.exists() else b""
                if tonemap is None or post is None:
                    failed += 1
                else:
                    same = Path(str(tonemap[0]) + ".hdr.raw").read_bytes() == plain
                    logged = "Remaster tonemap: off with HDR output" in tonemap[1]
                    report(same and logged, f"hdr tonemap: frame identical={same}, logged off={logged}")
                    post_raw = Raw(Path(str(post[0]) + ".hdr.raw"))
                    post_max = max(post_raw.max_channel_2020(x, y) for y in range(0, post_raw.height, 2)
                                   for x in range(0, post_raw.width, 2))
                    changed = post_raw.data != Raw(raw_path).data
                    report(changed and post_max <= args.peak * 1.01,
                           f"hdr ao+bloom: changed={changed}, max {post_max:.1f} nits (peak {args.peak:.0f})")
        sdr = run(args, folder, "sdr", ["--remaster"], calibration_shot, 60)
        if sdr is None:
            failed += 1
        else:
            report(not Path(str(sdr[0]) + ".hdr.raw").exists(), "sdr: SDR swapchain, no HDR dump")
        if args.validate:
            # Not counted: the screenshot readback itself (Classic too), and with FSR running the AMD runtime's own
            # shaders (vkCreateShaderModule / vkCmdDispatch; the engine records no compute work). See
            # check_remaster_frame.py.
            messages = 0
            runtime = 0
            for path in folder.glob("*.log"):
                text = path.read_text(encoding="utf-8", errors="replace")
                fsr = "Remaster upscaler: FSR" in text
                for line in text.splitlines():
                    if "Vulkan validation:" not in line or "has not been acquired from VkSwapchainKHR" in line:
                        continue
                    if fsr and ("vkCmdDispatch()" in line or "vkCreateShaderModule()" in line
                                or "duplicate_message_limit" in line):
                        runtime += 1
                    else:
                        messages += 1
            report(messages == 0, f"validation: {messages} messages (FSR runtime shaders, counted apart: {runtime})")
    if skipped and not args.allow_skip:
        failed += 1
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
