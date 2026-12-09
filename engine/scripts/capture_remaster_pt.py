#!/usr/bin/env python3
"""Deterministic Classic vs remaster captures for side-by-side comparisons (docs/remaster/pathtracing.md).

Reads scripts/remaster_pt_captures.json (capture points: module + capture camera; option sets) and runs
every point with every option set in a hidden Vulkan window at a fixed size, frame count and --fixed-dt,
so the same point gives the same frame on every run. BMPs and logs go to --out (never into the repo:
the captures show game assets). Reference option sets run `reference_frames` frames.

  python capture_remaster_pt.py --exe kotor_engine.exe --install <game> --out <dir> [--points a,b] [--sets x,y]
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--list", default=str(HERE / "remaster_pt_captures.json"))
    parser.add_argument("--points", default="", help="comma list of point names (default: all)")
    parser.add_argument("--sets", default="", help="comma list of option sets (default: all)")
    parser.add_argument("--saves-dir")
    parser.add_argument("--settings-file")
    parser.add_argument("--validate", action="store_true")
    args = parser.parse_args()
    spec = json.loads(Path(args.list).read_text(encoding="utf-8"))
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    points = [p for p in spec["points"] if not args.points or p["name"] in args.points.split(",")]
    sets = {k: v for k, v in spec["option_sets"].items() if not args.sets or k in args.sets.split(",")}
    width, height = spec["size"]
    failed = 0
    for point in points:
        for set_name, options in sets.items():
            frames = spec["reference_frames"] if "reference" in set_name else spec["frames"]
            bmp = out / f"{point['name']}__{set_name}.bmp"
            cmd = [args.exe, "--vulkan", "--no-fallback", "--hidden", "--install", args.install,
                   "--width", str(width), "--height", str(height), "--frames", str(frames),
                   "--fixed-dt", str(spec["fixed_dt"]), "--no-audio", "--no-movies", "--screenshot", str(bmp),
                   "--module", point["module"], "--capture-camera", point["camera"]] + options
            if args.validate:
                cmd.append("--validate")
            if args.saves_dir:
                cmd += ["--saves-dir", args.saves_dir]
            if args.settings_file:
                cmd += ["--settings-file", args.settings_file]
            result = subprocess.run(cmd, capture_output=True, text=True, timeout=900, check=False)
            (out / f"{point['name']}__{set_name}.log").write_text(result.stdout + result.stderr, encoding="utf-8")
            ok = result.returncode == 0 and bmp.exists()
            failed += 0 if ok else 1
            print(f"{point['name']} {set_name}: {'ok' if ok else 'FAILED'}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
