#!/usr/bin/env python3
"""Remaster path tracing and caustics gate (docs/remaster/pathtracing.md): hidden-window Vulkan readbacks.

Both run inside the remaster frame on the ray tracing acceleration structures, so every remaster run has
--remaster. Runs, on a shot per feature:
  off        Classic frame (no remaster option).
  classic    --pt --rt-caustics without --remaster: ignored, must equal off exactly.
  base       --remaster alone: what the others compare against.
  stats      --remaster --rt-stats: must equal base exactly (nothing runs).
  pt         --remaster --pt: the log names the mode, the frame is not blank and differs from base.
  reference  --remaster --pt-reference: the log names it; differs from base.
  caustics   --remaster --rt-caustics on a water / glass shot: targets found, differs from base.
  fallback   --remaster --pt --rt-caustics --rt-unsupported: both logged unavailable, equal to base exactly.
  resize     --remaster --pt --rt-caustics, the window resized at frame 30: the targets follow, frame whole.
With --validate the Khronos validation layer is on; the off and base runs' messages are the baseline and
any other message fails. --timing adds GPU timings (--rt-stats) at 2560x1440, native and FSR quality.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_remaster_rt as rt  # noqa: E402  (shares the run / compare helpers)

SHOTS = {
    "pt": ["--module", "end_m01aa", "--capture-camera", "creature:0"],
    # Environment-mapped floors: the mirror lobe.
    "reflections": ["--module", "lev_m40aa", "--capture-camera", "entry"],
    # Water seen from the docks (Manaan) and a Taris pool.
    "caustics": ["--module", "manm26ad", "--capture-camera", "entry"],
}
FRAMES = 90


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--saves-dir")
    parser.add_argument("--settings-file")
    parser.add_argument("--validate", action="store_true")
    parser.add_argument("--timing", action="store_true")
    parser.add_argument("--skip", default="", help="comma list of run names to skip")
    args = parser.parse_args()
    Path(args.out).mkdir(parents=True, exist_ok=True)
    skip = {s for s in args.skip.split(",") if s}
    failures: list[str] = []
    report: dict = {"runs": {}, "classic_validation": {}}
    classic_ids: dict[str, str] = {}

    def check(name: str, log: str) -> None:
        if name.endswith("_off") or name.endswith("_base"):
            ids = rt.validation_ids(log)
            classic_ids.update(ids)
            report["classic_validation"].update({k: v[:300] for k, v in ids.items()})
        else:
            new = {k: v for k, v in rt.validation_ids(log).items() if k not in classic_ids}
            if new:
                first = next(iter(new.values()))
                failures.append(f"{name}: {len(new)} new validation message ids, first: {first[:400]}")
        if "[ERROR]" in log:
            line = next(l for l in log.splitlines() if "[ERROR]" in l)
            failures.append(f"{name}: error logged: {line[:300]}")

    def shot_runs(shot_name: str, on_flags: list[str], mode_text: str) -> None:
        shot = SHOTS[shot_name]
        entry: dict = {}
        off, log = rt.run(args, f"{shot_name}_off", shot, [])
        if off is None:
            failures.append(f"{shot_name}: Classic run failed")
            return
        check(f"{shot_name}_off", log)
        classic, log = rt.run(args, f"{shot_name}_classic", shot, on_flags)
        if classic is None:
            failures.append(f"{shot_name}: options without --remaster run failed")
        else:
            check(f"{shot_name}_classic", log)
            entry["classic_vs_off"] = rt.compare(off, classic)
            if not entry["classic_vs_off"]["identical"]:
                failures.append(f"{shot_name}: options without --remaster changed Classic ({entry['classic_vs_off']})")
        base, log = rt.run(args, f"{shot_name}_base", shot, ["--remaster"])
        if base is None:
            failures.append(f"{shot_name}: --remaster run failed")
            report["runs"][shot_name] = entry
            return
        check(f"{shot_name}_base", log)
        if "stats" not in skip:
            stats, log = rt.run(args, f"{shot_name}_stats", shot, ["--remaster", "--rt-stats"])
            if stats is None:
                failures.append(f"{shot_name}: --rt-stats run failed")
            else:
                check(f"{shot_name}_stats", log)
                entry["stats_vs_base"] = rt.compare(base, stats)
                if not entry["stats_vs_base"]["identical"]:
                    failures.append(f"{shot_name}: --rt-stats alone changed the frame")
        on, log = rt.run(args, f"{shot_name}_on", shot, ["--remaster"] + on_flags)
        if on is None:
            failures.append(f"{shot_name}: {' '.join(on_flags)} run failed")
        else:
            check(f"{shot_name}_on", log)
            if mode_text not in log:
                failures.append(f"{shot_name}: log lacks '{mode_text}' (no ray tracing on this device?)")
            entry["on_vs_base"] = rt.compare(base, on)
            entry["on_colours"] = rt.colours(on)
            if entry["on_colours"] < rt.MIN_COLOURS:
                failures.append(f"{shot_name}: frame is nearly blank")
            if entry["on_vs_base"]["changed"] < rt.MIN_CHANGED:
                failures.append(f"{shot_name}: changed too little ({entry['on_vs_base']})")
            match = re.search(r"remaster caustics: (\d+) water / pane triangles", log)
            if match:
                entry["caustic_targets"] = int(match.group(1))
            match = re.search(r"remaster path tracer: (\d+) emissive triangles", log)
            if match:
                entry["emitters"] = int(match.group(1))
        if shot_name == "pt" and "reference" not in skip:
            ref, log = rt.run(args, "pt_reference", shot, ["--remaster", "--pt-reference"], frames=240)
            if ref is None:
                failures.append("pt: --pt-reference run failed")
            else:
                check("pt_reference", log)
                if "pt=reference" not in log:
                    failures.append("pt: log lacks 'pt=reference'")
                entry["reference_vs_base"] = rt.compare(base, ref)
                if on is not None:
                    entry["reference_vs_on"] = rt.compare(on, ref)
                if entry["reference_vs_base"]["changed"] < rt.MIN_CHANGED:
                    failures.append(f"pt: reference changed too little ({entry['reference_vs_base']})")
        fallback, log = rt.run(args, f"{shot_name}_fallback", shot, ["--remaster"] + on_flags + ["--rt-unsupported"])
        if fallback is None:
            failures.append(f"{shot_name}: fallback run failed")
        else:
            check(f"{shot_name}_fallback", log)
            for text in (["path tracing unavailable"] if "--pt" in on_flags else []) + (
                    ["ray-traced caustics unavailable"] if "--rt-caustics" in on_flags else []):
                if text not in log:
                    failures.append(f"{shot_name}: fallback log lacks '{text}'")
            entry["fallback_vs_base"] = rt.compare(base, fallback)
            if not entry["fallback_vs_base"]["identical"]:
                failures.append(f"{shot_name}: fallback differs from the remaster frame ({entry['fallback_vs_base']})")
        report["runs"][shot_name] = entry
        print(f"{shot_name}: {json.dumps(entry)}")

    shot_runs("pt", ["--pt"], "pt=on")
    if "reflections" not in skip:
        shot_runs("reflections", ["--pt"], "pt=on")
    if "caustics" not in skip:
        shot_runs("caustics", ["--rt-caustics"], "caustics=on")
        both, log = rt.run(args, "caustics_pt", SHOTS["caustics"], ["--remaster", "--pt", "--rt-caustics"])
        if both is None:
            failures.append("caustics: --pt --rt-caustics run failed")
        else:
            check("caustics_pt", log)
            report["runs"]["caustics_pt"] = {"colours": rt.colours(both)}

    if "resize" not in skip:
        resized, log = rt.run(args, "resize_pt", SHOTS["caustics"],
                              ["--remaster", "--pt", "--rt-caustics", "--capture-action", "resize:960x540@30"])
        if resized is None:
            failures.append("resize: run failed")
        else:
            check("resize_pt", log)
            width, height, _, _ = rt.read_bmp(resized)
            report["resize"] = {"size": [width, height], "colours": rt.colours(resized)}
            if (width, height) != (960, 540):
                failures.append(f"resize: frame is {width}x{height}, expected 960x540")
            if "remaster path tracer: screen targets 960x540" not in log:
                failures.append("resize: the path tracer's targets did not follow the window")
            if rt.colours(resized) < rt.MIN_COLOURS:
                failures.append("resize: frame after the resize is nearly blank")
            print(f"resize: {json.dumps(report['resize'])}")

    if args.timing:
        configs = {
            "remaster": ["--remaster"],
            "pt": ["--remaster", "--pt"],
            "pt_caustics": ["--remaster", "--pt", "--rt-caustics"],
            "caustics": ["--remaster", "--rt-caustics"],
            "pt_fsr": ["--remaster", "--pt", "--remaster-upscaler", "fsr", "--remaster-quality", "quality"],
            "pt_caustics_fsr": ["--remaster", "--pt", "--rt-caustics", "--remaster-upscaler", "fsr",
                                "--remaster-quality", "quality"],
        }
        report["timing"] = {}
        gpu = re.compile(r"remaster gpu ms .*?: (.*)$")
        ptgpu = re.compile(r"remaster pt gpu ms .*?: (.*)$")
        for name, flags in configs.items():
            for shot_name in ("pt", "caustics"):
                _, log = rt.run(args, f"timing_{name}_{shot_name}", SHOTS[shot_name], flags + ["--rt-stats"],
                                frames=400, size=(2560, 1440))
                frame = [m.group(1) for m in map(gpu.search, log.splitlines()) if m]
                passes = [m.group(1) for m in map(ptgpu.search, log.splitlines()) if m]
                report["timing"][f"{name}/{shot_name}"] = {"frame": frame[-1] if frame else None,
                                                           "pt": passes[-1] if passes else None}
                print(f"timing {name}/{shot_name}: {frame[-1] if frame else 'no samples'}"
                      f" | {passes[-1] if passes else ''}")

    (Path(args.out) / "remaster_pt.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    for failure in failures:
        print(f"FAIL {failure}")
    print("remaster pt gate:", "FAIL" if failures else "PASS")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
