#!/usr/bin/env python3
"""Deterministic Classic vs remaster captures, one image per option set, for side-by-side comparisons.

Each shot is a fixed module (or save), a fixed camera, a fixed clock (--fixed-dt, --frames) and a hidden
Vulkan window; the engine saves the last frame. The same command gives the same bytes (check_remaster_post.py
checks this per feature). For every shot the script writes, under --out (never inside the repository or
the game install):

  <shot>/<set>.png               the frame with that option set
  <shot>/<set>_vs_classic.png    Classic (left) and the option set (right), side by side
  manifest.tsv                   shot, set, image, and the exact engine command line that made it

Option sets: classic, msaa4, anisotropy16, hires (only with --hires DIR), remaster (the remaster frame
alone, the baseline for the next three), remaster_ao, remaster_bloom, remaster_tonemap, fsr_quality (FSR at
render = output / 1.5), all (remaster frame + AO + bloom + tonemap + anisotropy 16 + hires when given) and
fsr_quality_all (the same under FSR; FSR needs amd_fidelityfx_loader_vk.dll beside the exe, else
bilinear). AO/bloom/tonemap are also compared with the remaster frame alone (<set>_vs_remaster.png).

Shots: the defaults below, or --shot NAME=ARGS (repeatable), where ARGS are engine options that fix the
scene, e.g.  --shot "ebon_hawk=--module ebo_m12aa --capture-camera 12.5,40.0,1.8,0,1,0.1,55 --frames 120"
or a save: --shot "taris=--load C:/saves/000003 --capture-camera entry --frames 90".

Usage: capture_remaster_compare.py --exe kotor_engine.exe --install GAME --out DIR [--width 2560 --height 1440]
       [--hires DIR] [--sets classic,remaster_bloom] [--shot ...]
"""
from __future__ import annotations

import argparse
import shlex
import struct
import subprocess
import sys
import zlib
from pathlib import Path

SHOTS = {
    "grass_sky": ["--module", "danm13", "--capture-camera", "entry", "--frames", "90"],
    "env_map": ["--module", "lev_m40aa", "--capture-camera", "entry", "--frames", "90"],
}
SETS = {
    "classic": [],
    "msaa4": ["--remaster-msaa", "4"],
    "anisotropy16": ["--remaster-anisotropy", "16"],
    "hires": ["--remaster-hires-textures", "{hires}"],
    "remaster": ["--remaster"],
    "remaster_ao": ["--remaster", "--remaster-ao"],
    "remaster_bloom": ["--remaster", "--remaster-bloom"],
    "remaster_tonemap": ["--remaster", "--remaster-tonemap"],
    "fsr_quality": ["--remaster", "--remaster-upscaler", "fsr", "--remaster-quality", "quality"],
    "fsr_quality_all": ["--remaster", "--remaster-upscaler", "fsr", "--remaster-quality", "quality", "--remaster-ao",
                        "--remaster-bloom", "--remaster-tonemap", "--remaster-anisotropy", "16",
                        "--remaster-hires-textures", "{hires}"],
    "all": ["--remaster", "--remaster-ao", "--remaster-bloom", "--remaster-tonemap", "--remaster-anisotropy", "16",
            "--remaster-hires-textures", "{hires}"],
}
POST_SETS = ("remaster_ao", "remaster_bloom", "remaster_tonemap")


def below_normal() -> None:
    if sys.platform == "win32":
        import ctypes
        kernel32 = ctypes.windll.kernel32
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), 0x4000)


def read_bmp(path: Path) -> tuple[int, int, list[bytes]]:
    """Top-down RGB rows of a 24/32-bit BMP."""
    data = path.read_bytes()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    step = struct.unpack_from("<H", data, 28)[0] // 8
    stride = (width * step + 3) & ~3
    rows = []
    for y in range(abs(height)):
        source = y if height < 0 else abs(height) - 1 - y
        row = data[offset + source * stride:offset + source * stride + width * step]
        rgb = bytearray(width * 3)
        rgb[0::3] = row[2::step]
        rgb[1::3] = row[1::step]
        rgb[2::3] = row[0::step]
        rows.append(bytes(rgb))
    return width, abs(height), rows


def write_png(path: Path, width: int, height: int, rows: list[bytes]) -> None:
    def chunk(kind: bytes, payload: bytes) -> bytes:
        return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", zlib.crc32(kind + payload))
    raw = b"".join(b"\x00" + row for row in rows)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def side_by_side(left: Path, right: Path, out: Path) -> None:
    lw, lh, lrows = read_bmp(left)
    rw, rh, rrows = read_bmp(right)
    height = min(lh, rh)
    gap = bytes([255, 255, 255]) * 8
    write_png(out, lw + 8 + rw, height, [lrows[y] + gap + rrows[y] for y in range(height)])


def main() -> int:
    below_normal()
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--width", type=int, default=2560)
    parser.add_argument("--height", type=int, default=1440)
    parser.add_argument("--hires", default="", help="a high-res texture pack folder (outside the install)")
    parser.add_argument("--sets", default="", help="comma list of option sets (default: all that apply)")
    parser.add_argument("--shot", action="append", default=[], help="NAME=engine options fixing the scene")
    args = parser.parse_args()

    exe = str(Path(args.exe).resolve())
    out = Path(args.out).resolve()
    install = Path(args.install).resolve()
    if out == install or install in out.parents:
        print("--out must not be inside the game install")
        return 2
    shots = dict(SHOTS)
    if args.shot:
        shots = {}
        for spec in args.shot:
            name, _, options = spec.partition("=")
            shots[name] = shlex.split(options, posix=False)
            if "--frames" not in shots[name]:
                shots[name] += ["--frames", "90"]  # the screenshot is the last frame of a fixed run
    wanted = [s for s in args.sets.split(",") if s] or list(SETS)
    sets = {k: v for k, v in SETS.items() if k in wanted and (args.hires or k != "hires")}
    if not args.hires:
        for name in ("all", "fsr_quality_all"):
            if name in sets:
                sets[name] = [a for a in sets[name] if a not in ("--remaster-hires-textures", "{hires}")]

    manifest = ["shot\tset\timage\tcommand"]
    failures = 0
    for shot, scene in shots.items():
        folder = out / shot
        folder.mkdir(parents=True, exist_ok=True)
        frames: dict[str, Path] = {}
        for name, options in sets.items():
            options = [args.hires if a == "{hires}" else a for a in options]
            bmp = folder / f"{name}.bmp"
            cmd = [exe, "--vulkan", "--no-fallback", "--hidden", "--install", str(install), "--width", str(args.width),
                   "--height", str(args.height), "--fixed-dt", "0.0166667", "--no-audio", "--no-movies", "--no-vsync",
                   "--max-fps", "0", "--screenshot", str(bmp), "--saves-dir", str(out / "saves"),
                   "--settings-file", str(out / "settings.ini")] + scene + options
            result = subprocess.run(cmd, capture_output=True, text=True, errors="replace", timeout=600, check=False)
            (folder / f"{name}.log").write_text(result.stdout + result.stderr, encoding="utf-8")
            if result.returncode != 0 or not bmp.exists():
                print(f"FAIL {shot}/{name}: exit {result.returncode}, see {folder / (name + '.log')}")
                failures += 1
                continue
            width, height, rows = read_bmp(bmp)
            png = folder / f"{name}.png"
            write_png(png, width, height, rows)
            frames[name] = bmp
            manifest.append(f"{shot}\t{name}\t{png}\t{subprocess.list2cmdline(cmd)}")
            print(f"ok   {shot}/{name}")
        for name, bmp in frames.items():
            if name != "classic" and "classic" in frames:
                side_by_side(frames["classic"], bmp, folder / f"{name}_vs_classic.png")
            if name in POST_SETS and "remaster" in frames:
                side_by_side(frames["remaster"], bmp, folder / f"{name}_vs_remaster.png")
        for bmp in frames.values():
            bmp.unlink()
    (out / "manifest.tsv").write_text("\n".join(manifest) + "\n", encoding="utf-8")
    print(f"{len(manifest) - 1} captures under {out}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
