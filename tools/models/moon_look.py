"""Draws the maps of a moon as a lit sphere, to judge them without the engine.

python tools/models/moon_look.py FOLDER NAME OUT.png [SIZE] [LONGITUDE]
Four phases side by side: almost full, gibbous, half and a crescent. The sun's light only, with cast shadows.
"""
import json
import sys

import numpy as np
from PIL import Image

Image.MAX_IMAGE_PIXELS = None
KNEE = 0.62


def sample(image, p):
    """Bilinear, p are directions (x to longitude 0, z north)."""
    rows, columns = image.shape[:2]
    row = np.clip((0.5 - np.arcsin(np.clip(p[..., 2], -1, 1)) / np.pi) * rows - 0.5, 0, rows - 1.001)
    column = (np.arctan2(p[..., 1], p[..., 0]) / (2 * np.pi) + 0.5) * columns - 0.5
    r, c = np.floor(row).astype(int), np.floor(column).astype(int)
    fr, fc = row - r, column - c
    if image.ndim == 3:
        fr, fc = fr[..., None], fc[..., None]
    at = lambda dr, dc: image[np.minimum(r + dr, rows - 1), (c + dc) % columns]
    return (at(0, 0) * (1 - fc) + at(0, 1) * fc) * (1 - fr) + (at(1, 0) * (1 - fc) + at(1, 1) * fc) * fr


def unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-9)


def draw(color, height, radius, size, phase, turn):
    axis = (np.arange(size) + 0.5) / size * 2.1 - 1.05
    across, up = np.meshgrid(axis, -axis)
    inside = across**2 + up**2 < 1
    toward = np.sqrt(np.maximum(1 - across**2 - up**2, 0))
    c, s = np.cos(turn), np.sin(turn)
    turned = lambda v: np.stack([v[..., 0] * c - v[..., 1] * s, v[..., 0] * s + v[..., 1] * c, v[..., 2]], -1)
    p = turned(np.stack([toward, across, up], -1))
    view = turned(np.array([1.0, 0, 0]))
    sun = turned(unit(np.array([np.cos(phase), np.sin(phase) * 0.97, np.sin(phase) * 0.24])))
    east = unit(np.stack([-p[..., 1], p[..., 0], 0 * p[..., 0]], -1))
    north = np.cross(p, east)
    d = np.pi / height.shape[0]
    h = lambda q: sample(height, unit(q)) / radius
    e = (h(p + east * d) - h(p - east * d)) / (2 * d)
    n = (h(p + north * d) - h(p - north * d)) / (2 * d)
    normal = unit(p - east * e[..., None] - north * n[..., None])
    lit, seen = np.maximum(normal @ sun, 0), np.maximum(normal @ view, 0.02)
    here, shade = 1 + h(p), np.ones(inside.shape)
    for k in range(1, 60):
        q = p * here[..., None] + sun * (d * 1.2 * k * (1 + k * 0.03))
        away = np.linalg.norm(q, axis=-1)
        shade = np.minimum(shade, np.clip(1 - (1 + h(q) - away) / (d * 0.12), 0, 1))
    # Bare dust: a full moon is evenly bright up to its edge.
    law = 2 * lit / (lit + seen + 1e-4) * (0.35 + 0.65 * np.cos(phase / 2) ** 4)
    return sample(color, p) * (law * shade * inside)[..., None]


def main():
    folder, name, out = sys.argv[1:4]
    size = int(sys.argv[4]) if len(sys.argv) > 4 else 640
    turn = np.radians(float(sys.argv[5])) if len(sys.argv) > 5 else 0.0
    about = json.load(open(f"{folder}/{name}.json"))
    color = (np.asarray(Image.open(f"{folder}/{name}_color.png").convert("RGB")) / 255.0) ** 2.2
    height = np.asarray(Image.open(f"{folder}/{name}_height.png")).astype(np.float64) / 65535
    height = height * (about["highest_m"] - about["lowest_m"]) + about["lowest_m"]
    parts = [draw(color, height, about["radius_km"] * 1000, size, np.radians(a), turn) for a in (18, 55, 90, 128)]
    exposure = 0.42 / np.percentile(parts[0][parts[0].sum(-1) > 0.01], 90)
    light = np.concatenate(parts, 1) * exposure * np.repeat([1, 1.1, 1.3, 1.7], size)[None, :, None]
    light = np.where(light < KNEE, light, KNEE + (1 - KNEE) * (1 - np.exp(-(light - KNEE) / (1 - KNEE))))
    Image.fromarray((light ** (1 / 2.2) * 255).astype(np.uint8)).save(out)


main()
