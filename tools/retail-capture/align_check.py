#!/usr/bin/env python3
"""Pixel misalignment between a retail capture and our Remaster clip of the same name.

  align_check.py <retail.mp4> <remaster.mp4> [--samples 9] [--overlay dir]

At evenly spaced frames k, both frames are reduced to edge maps (Canny on a blurred grey image), and phase
correlation of the edge maps gives the global shift (dx, dy) in 1920x1080 pixels; local shifts are measured the
same way in a 4x3 grid of tiles, whose spread shows rotation / FOV mismatch that a single shift hides. The same
retail frame is also correlated with Remaster frames k-1 and k+1, to see whether the clips are a frame apart.
--overlay writes a red (retail) / cyan (Remaster) edge overlay per sample.
"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

import cv2
import numpy as np


def read_frames(path: str) -> list[np.ndarray]:
    cap = cv2.VideoCapture(path)
    frames = []
    while True:
        ok, f = cap.read()
        if not ok:
            break
        frames.append(f)
    return frames


def edges(img: np.ndarray) -> np.ndarray:
    g = cv2.GaussianBlur(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), (5, 5), 1.5)
    e = cv2.Canny(g, 40, 120).astype(np.float32)
    return cv2.GaussianBlur(e, (9, 9), 2.0)


def shift(a: np.ndarray, b: np.ndarray) -> tuple[float, float, float]:
    """(dx, dy, response): how far b's content sits from a's (b = a moved by dx, dy)."""
    win = cv2.createHanningWindow(a.shape[::-1], cv2.CV_32F)
    (dx, dy), resp = cv2.phaseCorrelate(a, b, win)
    return dx, dy, resp


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("retail")
    ap.add_argument("remaster")
    ap.add_argument("--samples", type=int, default=9)
    ap.add_argument("--overlay", type=Path)
    args = ap.parse_args()
    ret = read_frames(args.retail)
    rem = read_frames(args.remaster)
    if not ret or not rem:
        sys.exit("cannot read the clips")
    n = min(len(ret), len(rem))
    print(f"frames: retail {len(ret)}, remaster {len(rem)}; {ret[0].shape[1]}x{ret[0].shape[0]}")
    if args.overlay:
        args.overlay.mkdir(parents=True, exist_ok=True)
    ks = sorted({round(i * (n - 1) / (args.samples - 1)) for i in range(args.samples)})
    mags = []
    for k in ks:
        er = edges(ret[k])
        em = edges(rem[k])
        dx, dy, resp = shift(em, er)
        h, w = er.shape
        tiles = []
        for ty in range(3):
            for tx in range(4):
                ys, xs = slice(ty * h // 3, (ty + 1) * h // 3), slice(tx * w // 4, (tx + 1) * w // 4)
                if er[ys, xs].mean() < 1.0 or em[ys, xs].mean() < 1.0:
                    continue  # no structure (sky, flat floor)
                tdx, tdy, tr = shift(em[ys, xs], er[ys, xs])
                if tr > 0.05:
                    tiles.append(np.hypot(tdx, tdy))
        nb = []
        for j in (k - 1, k + 1):
            if 0 <= j < len(rem):
                nb.append(shift(edges(rem[j]), er)[2])
        mag = float(np.hypot(dx, dy))
        mags.append(mag)
        tile_txt = f"tiles median {np.median(tiles):.1f} max {np.max(tiles):.1f} px ({len(tiles)})" if tiles else "tiles -"
        print(f"frame {k:4d}: shift dx {dx:+6.1f} dy {dy:+6.1f} |{mag:5.1f}| px  resp {resp:.3f}  {tile_txt}  "
              f"resp k-1/k+1 {' '.join(f'{r:.3f}' for r in nb)}")
        if args.overlay:
            a = (er / max(er.max(), 1) * 255).astype(np.uint8)
            b = (em / max(em.max(), 1) * 255).astype(np.uint8)
            cv2.imwrite(str(args.overlay / f"overlay_{k:04d}.png"), cv2.merge([b, b, a]))
    print(f"global shift: mean {np.mean(mags):.1f} px, max {np.max(mags):.1f} px")


if __name__ == "__main__":
    main()
