#!/usr/bin/env python3
"""Remaster FSR frame generation (docs/remaster/frame.md "Frame generation"): hidden-window Vulkan runs.

Every run renders a fixed clock (--fixed-dt, --frames) and, with --remaster-fg-record, writes the presented
frames from frame 60 on (rendered and generated, in present order) plus fg_frames.csv with their present-side
timestamps. Checks:
  fg          --remaster-framegen: FSR 4 frame generation runs ("Remaster frame generation: FSR 4 frame
              generation"); the recording alternates rendered and generated frames; each generated frame lies
              between its neighbours (closer to each than they are to each other) and is not a copy of either;
              the status line names it
  same        the rendered frame (the screenshot) is byte-identical with and without frame generation
              (presentation only: no game state, timing or picture change), upscaler off so FSR history
              cannot differ
  fallback    KOTOR_FSR_FORCE_FALLBACK=1: "FSR 3.x frame generation (fallback: forced by ...)" and the notice
  missing     the loader missing: "off (FSR runtime DLL missing ...)", the notice, and the plain swapchain
              (the frame identical to the run without frame generation)
  hdr         HDR10 with frame generation: generated frames decode to the same light as their neighbours
              (PQ handed to the generation: mean nits within 10%) and stay <= peak
  resize      a mid-run resize with frame generation: the shot has the new size
  validation  (--validate) no engine messages; the AMD runtime's shader messages are counted apart
The CSV and the present-interval summary are the frame-time numbers (--keep keeps them).
"""
from __future__ import annotations

import argparse
import csv
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_remaster_frame import Runner, read_bmp  # noqa: E402
from check_remaster_hdr import Raw  # noqa: E402

DOOR = ["--module", "end_m01aa", "--capture-camera", "door:0", "--capture-action", "door:0@50"]
FRAMES = 110
FG = ["--remaster", "--remaster-framegen"]


def pixels(path: Path) -> list[int]:
    width, height, step, data = read_bmp(path)
    stride = (width * step + 3) & ~3
    out = []
    for y in range(0, height, 2):
        row = data[y * stride:(y + 1) * stride]
        for x in range(0, width, 2):
            out.extend(row[x * step:x * step + 3])
    return out


def mean_diff(a: list[int], b: list[int]) -> float:
    return sum(abs(p - q) for p, q in zip(a, b)) / max(1, len(a))


def recording(folder: Path) -> list[dict[str, str]]:
    path = folder / "fg_frames.csv"
    if not path.exists():
        return []
    with open(path, newline="") as handle:
        return list(csv.DictReader(handle))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True)
    parser.add_argument("--install", required=True)
    parser.add_argument("--keep", help="keep the runs here")
    parser.add_argument("--only", help="comma-separated checks")
    parser.add_argument("--validate", action="store_true")
    parser.add_argument("--allow-skip", action="store_true", help="pass when the FSR runtime is absent")
    args = parser.parse_args()
    args.exe = str(Path(args.exe).resolve())
    only = set(args.only.split(",")) if args.only else None
    wants = lambda name: only is None or name in only
    failed = 0

    def report(ok: bool, text: str) -> None:
        nonlocal failed
        print(f"{'PASS' if ok else 'FAIL'} {text}", flush=True)
        failed += 0 if ok else 1

    with tempfile.TemporaryDirectory() as temp:
        folder = Path(args.keep) if args.keep else Path(temp)
        folder.mkdir(parents=True, exist_ok=True)
        run = Runner(args, folder)

        def log(tag: str) -> str:
            return (folder / f"{tag}.log").read_text(encoding="utf-8", errors="replace")

        if wants("fg"):
            rec = folder / "rec_sdr"
            shot = run.capture("fsr_fg", args.exe, "vulkan", DOOR, FRAMES,
                               FG + ["--remaster-fg-record", str(rec), "--remaster-fg-record-frames", "24"])
            if shot is None:
                failed += 1
            else:
                text = log("fsr_fg")
                if "Remaster frame generation: off" in text and args.allow_skip:
                    print("SKIP fg: frame generation unavailable here")
                else:
                    report("Remaster frame generation: FSR 4 frame generation" in text,
                           "fg: 'Remaster frame generation: FSR 4 frame generation' logged")
                    rows = recording(rec)
                    kinds = [row["kind"] for row in rows]
                    generated = kinds.count("generated")
                    alternates = all(kinds[i] != kinds[i + 1] for i in range(len(kinds) - 1))
                    report(len(rows) >= 20 and generated >= len(rows) // 2 - 1 and alternates,
                           f"fg: recorded {len(rows)} presented frames, {generated} generated, alternating={alternates}")
                    between = 0
                    copies = 0
                    checked = 0
                    for i in range(1, len(rows) - 1):
                        if rows[i]["kind"] != "generated" or not rows[i]["file"].endswith(".bmp"):
                            continue
                        before = pixels(rec / rows[i - 1]["file"])
                        middle = pixels(rec / rows[i]["file"])
                        after = pixels(rec / rows[i + 1]["file"])
                        span = mean_diff(before, after)
                        to_before = mean_diff(middle, before)
                        to_after = mean_diff(middle, after)
                        checked += 1
                        if span > 0.05 and to_before < span and to_after < span:
                            between += 1
                        if to_before == 0.0 or to_after == 0.0:
                            copies += 1
                    report(checked > 0 and between >= checked * 0.75 and copies == 0,
                           f"fg: generated frames between their neighbours {between}/{checked}, copies {copies}")
                    intervals = [float(row["interval_ms"]) for row in rows[1:]]
                    if intervals:
                        print(f"NOTE fg present interval: mean {sum(intervals) / len(intervals):.2f} ms, "
                              f"max {max(intervals):.2f} ms over {len(intervals)} presents")

        if wants("same"):
            plain = run.capture("same_plain", args.exe, "vulkan", DOOR, FRAMES,
                                ["--remaster", "--remaster-upscaler", "off"])
            with_fg = run.capture("same_fsr_fg", args.exe, "vulkan", DOOR, FRAMES,
                                  FG + ["--remaster-upscaler", "off"])
            if plain is None or with_fg is None:
                failed += 1
            else:
                report(plain.read_bytes() == with_fg.read_bytes(),
                       "same: the rendered frame is byte-identical with frame generation")

        if wants("fallback"):
            shot = run.capture("fallback_fsr_fg", args.exe, "vulkan", DOOR, 70, FG,
                               env={"KOTOR_FSR_FORCE_FALLBACK": "1"})
            if shot is None:
                failed += 1
            else:
                text = log("fallback_fsr_fg")
                label = next((line.split("Remaster frame generation: ", 1)[1].strip() for line in text.splitlines()
                              if "Remaster frame generation: " in line), "")
                notice = "Remaster notice shown:" in text and "rame generation" in text.split("Remaster notice shown:", 1)[1].splitlines()[0]
                report(label.startswith("FSR 3.") and "(fallback: forced by KOTOR_FSR_FORCE_FALLBACK)" in label
                       and notice, f"fallback: '{label}' notice={notice}")

        if wants("missing"):
            env = {"KOTOR_FSR_LOADER": str(folder / "no_such_loader.dll")}
            plain = run.capture("missing_plain", args.exe, "vulkan", DOOR, FRAMES,
                                ["--remaster", "--remaster-upscaler", "off"])
            shot = run.capture("missing_fsr_fg", args.exe, "vulkan", DOOR, FRAMES,
                               FG + ["--remaster-upscaler", "off"], env=env)
            if plain is None or shot is None:
                failed += 1
            else:
                text = log("missing_fsr_fg")
                label = next((line.split("Remaster frame generation: ", 1)[1].strip() for line in text.splitlines()
                              if "Remaster frame generation: " in line), "")
                notice = "Remaster notice shown:" in text
                same = plain.read_bytes() == shot.read_bytes()
                report(label.startswith("off (FSR runtime DLL missing") and notice and same,
                       f"missing: '{label}' notice={notice} identical to no frame generation={same}")

        if wants("hdr"):
            rec = folder / "rec_hdr"
            shot = run.capture("hdr_fsr_fg", args.exe, "vulkan", DOOR, FRAMES,
                               FG + ["--remaster-hdr", "hdr10", "--remaster-hdr-peak", "1000",
                                     "--remaster-fg-record", str(rec), "--remaster-fg-record-frames", "12"])
            if shot is None:
                failed += 1
            elif "HDR output off" in log("hdr_fsr_fg") or "hdr10" not in log("hdr_fsr_fg").lower():
                print("SKIP hdr: no HDR swapchain on this display")
            else:
                rows = recording(rec)
                worst = 0.0
                brightest = 0.0
                checked = 0
                for i in range(1, len(rows) - 1):
                    if rows[i]["kind"] != "generated":
                        continue
                    means = []
                    for row in (rows[i - 1], rows[i], rows[i + 1]):
                        raw = Raw(rec / row["file"])
                        values = [raw.max_channel_2020(x, y) for y in range(0, raw.height, 8)
                                  for x in range(0, raw.width, 8)]
                        brightest = max(brightest, max(values))
                        means.append(sum(values) / len(values))
                    reference = (means[0] + means[2]) / 2
                    worst = max(worst, abs(means[1] - reference) / max(reference, 1e-3))
                    checked += 1
                report(checked > 0 and worst <= 0.10 and brightest <= 1010.0,
                       f"hdr: {checked} generated frames, worst mean-light change {worst * 100:.1f}% "
                       f"(<= 10%), max {brightest:.1f} nits (<= peak)")

        if wants("resize"):
            shot = run.capture("resize_fsr_fg", args.exe, "vulkan", DOOR + ["--capture-action", "resize:960x600@40"],
                               FRAMES, FG)
            if shot is None:
                failed += 1
            else:
                width, height, _, _ = read_bmp(shot)
                text = log("resize_fsr_fg")
                report((width, height) == (960, 600) and text.count("Remaster frame generation: FSR") >= 2,
                       f"resize: {width}x{height}, frame generation recreated")

        if args.validate:
            own = sum(run.validation.values())
            report(own == 0, f"validation: {own} engine messages {dict((k, v) for k, v in run.validation.items() if v)}")
            if run.runtime_validation:
                print(f"NOTE fsr_runtime_validation (AMD runtime shaders): {run.runtime_validation}")

    print("frame generation checks " + ("failed" if failed else "passed"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
