#!/usr/bin/env python3
"""Remaster ray tracing gate (docs/remaster/raytracing.md): hidden-window Vulkan readbacks per feature.

Ray tracing runs inside rm-frame's remaster frame (docs/remaster/frame.md), so every remaster run has
--remaster. For each feature (shadows, ao, reflections, gi) on a shot that shows it:
  off       Classic frame (no remaster option).
  classic   --rt-<feature> without --remaster: ignored (logged), must equal off exactly.
  base      --remaster alone: the remaster frame without ray tracing, what the others compare against.
  stats     --remaster --rt-stats: the ray tracing object exists but runs nothing; must equal base exactly.
  on        --remaster --rt-<feature>: the log names the mode, the frame is not blank and differs from base.
  fallback  --remaster --rt-<feature> --rt-unsupported: shadows fall back to shadow maps (logged, frame
            differs from base); the others fall back to the remaster frame's look and must equal base exactly.
Plus one resize run (every feature on, the window resized mid-run by the capture action) and, with
--validate, every run has the Khronos validation layer on; the off and base runs' messages are the baseline
(Classic's and the remaster frame's own) and any other message fails. --timing adds GPU timings
(--rt-stats) per configuration to the JSON report.

Every shot is deterministic: a fixed module and capture camera, --fixed-dt, a fixed frame count and a
fixed window size, so the same options give the same frame. --side-by-side writes
<feature>_compare.bmp (Classic | remaster frame | remaster + the feature) for each feature into --out
(local output only: captures of game content are never committed).
"""
from __future__ import annotations

import argparse
import json
import re
import struct
import subprocess
import sys
from pathlib import Path

SHOTS = {
    # The stencil shadow gate's area and camera: its light casts and the PC stands under it.
    "shadows": ["--module", "unk_m41aa", "--third-person"],
    "soft_shadows": ["--module", "unk_m41aa", "--third-person"],
    # The Endar Spire's first room from its entry: benches, consoles and lit panels.
    "ao": ["--module", "end_m01aa", "--capture-camera", "entry"],
    # Environment-mapped floors (the parity gate's env_map shot).
    "reflections": ["--module", "lev_m40aa", "--capture-camera", "entry"],
    "gi": ["--module", "end_m01aa", "--capture-camera", "entry"],
    # The Endar Spire's consoles and lit panels glow (self-illuminated batches).
    "emissive": ["--module", "end_m01aa", "--capture-camera", "entry"],
}
# The switches each feature adds, and the log lines of the mode on and of its fallback.
FLAGS = {
    "shadows": ["--rt-shadows"],
    "soft_shadows": ["--rt-shadows", "--rt-soft-shadows"],
    "ao": ["--rt-ao"],
    "reflections": ["--rt-reflections"],
    "gi": ["--rt-gi"],
    "emissive": ["--rt-emissive"],
}
MODE_LINE = {
    "shadows": ("shadows=rt", "shadows=shadowmap"),
    "soft_shadows": ("soft-shadows", "soft shadows need ray-traced shadows"),
    "ao": ("ao=rt", "ao=off"),
    "reflections": ("reflections=rt", "reflections=off"),
    "gi": ("gi=rt", "gi=off"),
    "emissive": ("emissive=restir", "emissive=off"),
}
# Fallbacks that still change the frame (shadow maps); the others must equal the remaster frame.
FALLBACK_CHANGES = {"shadows", "soft_shadows"}
FRAMES = 90
MIN_COLOURS = 64
MIN_CHANGED = 0.002  # share of pixels that must change when a feature is on


def read_bmp(path: Path) -> tuple[int, int, int, bytes]:
    data = path.read_bytes()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bits = struct.unpack_from("<H", data, 28)[0]
    return width, abs(height), bits // 8, data[offset:]


def compare(a_path: Path, b_path: Path) -> dict:
    width, height, step, a = read_bmp(a_path)
    w2, h2, s2, b = read_bmp(b_path)
    if (width, height, step) != (w2, h2, s2):
        return {"size_mismatch": True, "changed": 1.0, "mean": 255.0}
    stride = (width * step + 3) & ~3
    changed = 0
    total = 0
    for y in range(height):
        ra = a[y * stride:y * stride + width * step]
        rb = b[y * stride:y * stride + width * step]
        if ra == rb:
            continue
        for x in range(0, width * step, step):
            d = abs(ra[x] - rb[x]) + abs(ra[x + 1] - rb[x + 1]) + abs(ra[x + 2] - rb[x + 2])
            if d:
                total += d
                if d > 6:
                    changed += 1
    pixels = width * height
    return {"changed": changed / pixels, "mean": total / (3 * pixels), "identical": a == b}


def side_by_side(paths: list[Path], out: Path) -> None:
    """Joins same-sized bottom-up BMPs left to right into one 24-bit BMP."""
    images = [read_bmp(p) for p in paths]
    width, height = images[0][0], images[0][1]
    if any((w, h) != (width, height) for w, h, _, _ in images):
        return
    total = width * len(images)
    stride = (total * 3 + 3) & ~3
    rows = bytearray()
    for y in range(height):
        row = bytearray()
        for w, _, step, data in images:
            src_stride = (w * step + 3) & ~3
            line = data[y * src_stride:y * src_stride + w * step]
            if step == 3:
                row += line
            else:
                for x in range(0, w * step, step):
                    row += line[x:x + 3]
        row += bytes(stride - len(row))
        rows += row
    header = struct.pack("<2sIHHI", b"BM", 54 + len(rows), 0, 0, 54)
    top_down = struct.unpack_from("<i", paths[0].read_bytes(), 22)[0] < 0  # keep the source row order
    info = struct.pack("<IiiHHIIiiII", 40, total, -height if top_down else height, 1, 24, 0, len(rows), 2835,
                       2835, 0, 0)
    out.write_bytes(header + info + bytes(rows))


def colours(path: Path) -> int:
    width, height, step, data = read_bmp(path)
    stride = (width * step + 3) & ~3
    seen = set()
    for y in range(0, height, 4):
        row = data[y * stride:y * stride + width * step]
        seen.update(row[x:x + 3] for x in range(0, len(row), step * 8))
    return len(seen)


def run(args, name: str, shot: list[str], extra: list[str], frames: int = FRAMES, size=(1280, 720),
        validate: bool = True) -> tuple[Path | None, str]:
    bmp = Path(args.out) / f"{name}.bmp"
    if bmp.exists():
        bmp.unlink()
    cmd = [args.exe, "--vulkan", "--no-fallback", "--hidden", "--install", args.install,
           "--width", str(size[0]), "--height", str(size[1]), "--frames", str(frames), "--fixed-dt", "0.0166667",
           "--no-audio", "--no-movies", "--screenshot", str(bmp)] + shot + extra
    if args.validate and validate:
        cmd.append("--validate")
    if args.saves_dir:
        cmd += ["--saves-dir", args.saves_dir]
    if args.settings_file:
        cmd += ["--settings-file", args.settings_file]
    result = subprocess.run(cmd, capture_output=True, text=True, timeout=300, check=False)
    log = result.stdout + result.stderr
    (Path(args.out) / f"{name}.log").write_text(log, encoding="utf-8")
    if result.returncode != 0 or not bmp.exists():
        return None, log
    return bmp, log


def validation_messages(log: str) -> list[str]:
    return [line for line in log.splitlines() if "Vulkan validation:" in line]


def validation_ids(log: str) -> dict[str, str]:
    """VUID (or message id) -> first message; handles and addresses differ from run to run."""
    ids: dict[str, str] = {}
    for line in validation_messages(log):
        match = re.search(r"\[ (\S+) \]", line) or re.search(r"MessageID = (0x[0-9a-fA-F]+)", line)
        ids.setdefault(match.group(1) if match else line[-120:], line)
    return ids


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--saves-dir")
    parser.add_argument("--settings-file")
    parser.add_argument("--features", default="shadows,soft_shadows,ao,reflections,gi,emissive")
    parser.add_argument("--validate", action="store_true")
    parser.add_argument("--timing", action="store_true")
    parser.add_argument("--side-by-side", action="store_true")
    args = parser.parse_args()
    Path(args.out).mkdir(parents=True, exist_ok=True)
    failures: list[str] = []
    report: dict = {"features": {}, "classic_validation": {}}
    # Classic's own validation messages (the off runs) are recorded, not failed: this gate is about
    # what the remaster adds. Any message a remaster run logs beyond them fails.
    classic_ids: dict[str, str] = {}

    def check_validation(name: str, log: str) -> None:
        if name.endswith("_off") or name.endswith("_base"):
            ids = validation_ids(log)
            classic_ids.update(ids)
            report["classic_validation"].update({k: v[:300] for k, v in ids.items()})
        else:
            new = {k: v for k, v in validation_ids(log).items() if k not in classic_ids}
            if new:
                first = next(iter(new.values()))
                failures.append(f"{name}: {len(new)} new validation message ids, first: {first[:400]}")
        if "[ERROR]" in log:
            line = next(l for l in log.splitlines() if "[ERROR]" in l)
            failures.append(f"{name}: error logged: {line[:300]}")

    for feature in [f for f in args.features.split(",") if f]:
        shot = SHOTS[feature]
        entry: dict = {}
        off, log = run(args, f"{feature}_off", shot, [])
        if off is None:
            failures.append(f"{feature}: Classic run failed")
            continue
        check_validation(f"{feature}_off", log)
        entry["off_colours"] = colours(off)
        if entry["off_colours"] < MIN_COLOURS:
            failures.append(f"{feature}: Classic frame is nearly blank ({entry['off_colours']} colours)")

        classic, log = run(args, f"{feature}_classic", shot, FLAGS[feature])
        if classic is None:
            failures.append(f"{feature}: --rt-{feature} without --remaster run failed")
        else:
            check_validation(f"{feature}_classic", log)
            entry["classic_vs_off"] = compare(off, classic)
            if not entry["classic_vs_off"]["identical"]:
                failures.append(f"{feature}: --rt-{feature} without --remaster changed Classic ({entry['classic_vs_off']})")

        base, log = run(args, f"{feature}_base", shot, ["--remaster"])
        if base is None:
            failures.append(f"{feature}: --remaster run failed")
            report["features"][feature] = entry
            continue
        check_validation(f"{feature}_base", log)

        stats, log = run(args, f"{feature}_stats", shot, ["--remaster", "--rt-stats"])
        if stats is None:
            failures.append(f"{feature}: --rt-stats run failed")
        else:
            check_validation(f"{feature}_stats", log)
            entry["stats_vs_base"] = compare(base, stats)
            if not entry["stats_vs_base"]["identical"]:
                failures.append(f"{feature}: --rt-stats alone changed the frame ({entry['stats_vs_base']})")

        on, log = run(args, f"{feature}_on", shot, ["--remaster"] + FLAGS[feature])
        if on is None:
            failures.append(f"{feature}: --rt-{feature} run failed")
        else:
            check_validation(f"{feature}_on", log)
            if MODE_LINE[feature][0] not in log:
                failures.append(f"{feature}: log lacks '{MODE_LINE[feature][0]}' (no ray tracing on this device?)")
            entry["on_vs_base"] = compare(base, on)
            entry["on_colours"] = colours(on)
            if entry["on_colours"] < MIN_COLOURS:
                failures.append(f"{feature}: --rt-{feature} frame is nearly blank")
            if entry["on_vs_base"]["changed"] < MIN_CHANGED:
                failures.append(f"{feature}: --rt-{feature} changed too little ({entry['on_vs_base']})")

        fallback, log = run(args, f"{feature}_fallback", shot, ["--remaster"] + FLAGS[feature] + ["--rt-unsupported"])
        if fallback is None:
            failures.append(f"{feature}: fallback run failed")
        else:
            check_validation(f"{feature}_fallback", log)
            if MODE_LINE[feature][1] not in log:
                failures.append(f"{feature}: fallback log lacks '{MODE_LINE[feature][1]}'")
            entry["fallback_vs_base"] = compare(base, fallback)
            if feature in FALLBACK_CHANGES:
                if entry["fallback_vs_base"]["changed"] < MIN_CHANGED:
                    failures.append(f"shadows: shadow map fallback changed too little ({entry['fallback_vs_base']})")
            elif not entry["fallback_vs_base"]["identical"]:
                failures.append(f"{feature}: fallback differs from the remaster frame ({entry['fallback_vs_base']})")
        if args.side_by_side and on is not None:
            side_by_side([off, base, on], Path(args.out) / f"{feature}_compare.bmp")
        report["features"][feature] = entry
        print(f"{feature}: {json.dumps(entry)}")

    # Resize: every feature on, the window shrinks at frame 30; the frame after it must be whole.
    all_on = ["--remaster", "--rt-shadows", "--rt-soft-shadows", "--rt-ao", "--rt-reflections", "--rt-gi",
              "--rt-emissive"]
    resized, log = run(args, "resize_all", SHOTS["ao"], all_on + ["--capture-action", "resize:960x540@30"])
    if resized is None:
        failures.append("resize: run failed")
    else:
        check_validation("resize_all", log)
        width, height, _, _ = read_bmp(resized)
        report["resize"] = {"size": [width, height], "colours": colours(resized)}
        if (width, height) != (960, 540):
            failures.append(f"resize: frame is {width}x{height}, expected 960x540")
        if "remaster: screen targets 960x540" not in log:
            failures.append("resize: the remaster targets did not follow the window")
        if colours(resized) < MIN_COLOURS:
            failures.append("resize: frame after the resize is nearly blank")
        print(f"resize: {json.dumps(report['resize'])}")

    if args.timing:
        configs = {"remaster": ["--remaster"], "shadows": ["--remaster", "--rt-shadows"],
                   "soft_shadows": ["--remaster", "--rt-shadows", "--rt-soft-shadows"],
                   "emissive": ["--remaster", "--rt-emissive"],
                   "shadowmaps": ["--remaster", "--shadow-maps"], "ao": ["--remaster", "--rt-ao"],
                   "reflections": ["--remaster", "--rt-reflections"], "gi": ["--remaster", "--rt-gi"], "all": all_on}
        report["timing"] = {}
        pattern = re.compile(r"remaster gpu ms .*?: (.*)$")
        for name, flags in configs.items():
            for shot_name in ("ao", "reflections"):
                _, log = run(args, f"timing_{name}_{shot_name}", SHOTS[shot_name], flags + ["--rt-stats"], frames=400,
                             size=(1920, 1080), validate=False)  # the layer would skew the timings
                lines = [m.group(1) for m in map(pattern.search, log.splitlines()) if m]
                report["timing"][f"{name}/{shot_name}"] = lines[-1] if lines else None
                print(f"timing {name}/{shot_name}: {lines[-1] if lines else 'no samples'}")

    (Path(args.out) / "remaster_rt.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    for failure in failures:
        print(f"FAIL {failure}")
    print("remaster rt gate:", "FAIL" if failures else "PASS")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
