#!/usr/bin/env python3
"""Compare two state traces (same walk, two platforms or builds) and report the first divergence.

    python compare_traces.py a.tsv b.tsv [--kinds act,area,...] [--label-a Windows --label-b Linux]

Columns: frame, wall clock (dropped), game time, kind, fields... Rows of the game-state kinds are compared per kind,
in order; drawn-state kinds (gui, shot, ctl) are skipped, as backend_parity.py does. The report names, for every kind,
the first differing row: its frame, game time, tag (first field) and the first differing field with both values.
Exit 0 when every compared kind is equal.
"""
import argparse
import sys

KINDS = ("act", "area", "cam", "camm", "clip", "dlg", "dlgcam", "mod", "obj", "party", "pause", "rnd", "sel", "snd")


def read(path):
    rows = {k: [] for k in KINDS}
    with open(path, encoding="utf-8", errors="replace") as trace:
        for line in trace:
            if "\tmus_loadscreen\t" in line:
                continue
            c = line.rstrip("\r\n").split("\t")
            if len(c) > 3 and not c[0].startswith("#") and c[3] in rows:
                rows[c[3]].append([c[0]] + c[2:])
    return rows


def main():
    p = argparse.ArgumentParser()
    p.add_argument("a")
    p.add_argument("b")
    p.add_argument("--kinds", default=",".join(KINDS))
    p.add_argument("--label-a", default="A")
    p.add_argument("--label-b", default="B")
    args = p.parse_args()
    ra, rb = read(args.a), read(args.b)
    ok = True
    first = None
    for kind in args.kinds.split(","):
        x, y = ra[kind], rb[kind]
        if x == y:
            print(f"{kind}: {len(x)} rows equal")
            continue
        ok = False
        at = next((i for i, (p_, q) in enumerate(zip(x, y)) if p_ != q), min(len(x), len(y)))
        if at >= len(x) or at >= len(y):
            print(f"{kind}: DIFF length {args.label_a}={len(x)} {args.label_b}={len(y)} (common prefix equal)")
            continue
        fa, fb = x[at], y[at]
        col = next((i for i, (p_, q) in enumerate(zip(fa, fb)) if p_ != q), min(len(fa), len(fb)))
        va = fa[col] if col < len(fa) else "-"
        vb = fb[col] if col < len(fb) else "-"
        tag = fa[3] if len(fa) > 3 else "-"
        print(f"{kind}: DIFF at row {at} frame {fa[0]} gametime {fa[1]} tag {tag} field#{col}: "
              f"{args.label_a}={va} {args.label_b}={vb}")
        print(f"   {args.label_a}: {' '.join(fa)[:240]}")
        print(f"   {args.label_b}: {' '.join(fb)[:240]}")
        frame = int(fa[0]) if fa[0].isdigit() else 0
        if first is None or frame < first[0]:
            first = (frame, kind, tag, col)
    if first:
        print(f"FIRST DIVERGENCE frame {first[0]} kind {first[1]} tag {first[2]} field#{first[3]}")
    print("COMPARE RESULT " + ("EQUAL" if ok else "DIFFERENT"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
