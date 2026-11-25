#!/usr/bin/env python3
"""Backend parity: plays one walk under the null backend and under a second one and compares the simulation.

    python backend_parity.py --engine kotor_engine.exe --out DIR [--second "--vulkan --hidden"] -- <walk args>

The walk args carry the module, save, input script and --fixed-dt; this adds the backend, --state-trace and a profile
under DIR for each run. The walk's step lines and every row of the game-state kinds must be equal, frame by frame; only
the wall clock column is dropped. Rows of what is drawn (gui, gui_stack, ctl, shot) are not compared: null has no panels.
Exit 0 when identical.
"""
import argparse
import os
import shlex
import subprocess
import sys

KINDS = ("act", "area", "cam", "camm", "clip", "dlg", "dlgcam", "mod", "obj", "party", "pause", "rnd", "sel", "snd")


def run(a, args, tag, backend):
    folder = os.path.join(a.out, tag)
    os.makedirs(folder, exist_ok=True)
    trace = os.path.join(folder, "trace.tsv")
    log_path = os.path.join(folder, "log.txt")
    for old in (trace, log_path):
        if os.path.exists(old):
            os.remove(old)
    cmd = [a.engine] + args + backend + ["--state-trace", trace, "--saves-dir", os.path.join(folder, "saves"),
                                         "--settings-file", os.path.join(folder, "settings.ini")]
    with open(log_path, "wb") as log:
        process = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    return process, trace, log_path


def read_steps(path):
    with open(path, encoding="utf-8", errors="replace") as log:
        return [line[line.index("WALK"):].strip() for line in log if "WALK step" in line or "WALK RESULT" in line]


def read_rows(path):
    rows = {kind: [] for kind in KINDS}
    with open(path, encoding="utf-8", errors="replace") as trace:
        for line in trace:
            if "	mus_loadscreen	" in line:
                continue  # the loading screen's own music; null draws no loading screen
            c = line.rstrip("\n").split("\t")
            if len(c) > 3 and not c[0].startswith("#") and c[3] in rows:
                rows[c[3]].append("\t".join([c[0]] + c[2:]))
    return rows


def same(name, x, y):
    if x == y:
        print(f"PARITY {name}: {len(x)} equal")
        return True
    at = next((i for i, (p, q) in enumerate(zip(x, y)) if p != q), min(len(x), len(y)))
    print(f"PARITY {name}: differs at row {at} (null {len(x)} rows, second {len(y)})")
    print(f"  null:   {x[at] if at < len(x) else '-'}\n  second: {y[at] if at < len(y) else '-'}")
    return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--engine", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--second", default="--vulkan --hidden")
    parser.add_argument("--timeout", type=float, default=500)
    parser.add_argument("rest", nargs=argparse.REMAINDER)
    a = parser.parse_args()
    args = a.rest[1:] if a.rest[:1] == ["--"] else a.rest
    runs = []
    try:
        for tag, backend in (("null", ["--null", "--headless"]), ("second", shlex.split(a.second))):
            runs.append(run(a, args, tag, backend))
        for process, _, _ in runs:
            process.wait(a.timeout)
    except subprocess.TimeoutExpired:
        print("PARITY RESULT FAIL (timeout)")
        return 1
    finally:
        for process, _, _ in runs:
            if process.poll() is None:
                process.kill()
                process.wait()
    (_, trace_n, log_n), (_, trace_s, log_s) = runs
    steps_n, steps_s = read_steps(log_n), read_steps(log_s)
    ok = same("steps", steps_n, steps_s)
    if "WALK RESULT PASS" not in steps_n:
        print("PARITY: the walk itself did not pass")
        ok = False
    rows_n, rows_s = read_rows(trace_n), read_rows(trace_s)
    for kind in KINDS:
        ok = same(kind, rows_n[kind], rows_s[kind]) and ok
    if not rows_n["obj"]:
        print("PARITY: no object rows")
        ok = False
    print("PARITY RESULT " + ("PASS" if ok else "FAIL"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
