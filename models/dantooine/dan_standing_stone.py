"""The standing stones of the plains: tall, leaning, split by frost and grown over with lichen."""
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "kit"))
import kit  # noqa: E402

# Name, seed, half widths at the foot, height, how much the top is narrower, lean, how flat the top is broken off.
STONES = [("dan_standing_stone_a", 3, (1.55, 1.05), 6.6, 0.62, (-0.75, 0.15), 0.35)]


def shape(random, seed, foot, height, narrow, lean, broken):
    """Cuts the stone out of a block with planes, as splitting rock does, then lets the weather at it."""
    up = np.linspace(0, 1, 260)
    turns = np.arange(300) / 300 * 2 * np.pi
    t, a = np.meshgrid(up, turns, indexing="ij")
    around = np.stack([np.cos(a), np.sin(a)], -1)
    # The outline of the block: the nearest of some planes in each direction, each with a slope of its own.
    far = np.full(t.shape, 9.0)
    count = 9
    for k in range(count):
        toward = (k + random.uniform(-0.3, 0.3)) / count * 2 * np.pi
        n = np.array([np.cos(toward), np.sin(toward)])
        reach = np.hypot(n[0] * foot[0], n[1] * foot[1]) * random.uniform(0.86, 1.08)
        slope = narrow + random.uniform(-0.12, 0.12)
        edge = reach * (1 + (slope - 1) * t**1.3)
        facing = np.maximum(around @ n, 1e-3)
        far = np.minimum(far, edge / facing)
    # Round off where planes meet: weather takes corners first.
    for _ in range(14):
        far = (np.roll(far, 1, 1) + 2 * far + np.roll(far, -1, 1)) / 4
    z = t * height
    x = around[..., 0] * far + lean[0] * t**1.6 * height * 0.18
    y = around[..., 1] * far + lean[1] * t**1.6 * height * 0.18
    side = np.stack([x, y, z - 0.6], -1).reshape(-1, 3)
    faces = [
        (i * 300 + j, i * 300 + (j + 1) % 300, (i + 1) * 300 + (j + 1) % 300, (i + 1) * 300 + j)
        for i in range(259)
        for j in range(300)
    ]
    faces += [tuple(range(299, -1, -1)), tuple(259 * 300 + j for j in range(300))]
    return side, faces


def weather(stone, seed, height, broken):
    p = kit.points(stone)
    # The top broke off along a slanting plane, with a step in it.
    ground = np.array([0.35, -0.12, 1.0]) / np.linalg.norm((0.35, -0.12, 1.0))
    for shift, turn in ((0.0, 1.0), (broken, -1.4)):
        n = ground * (1, turn, 1) + (0.25 * (turn - 1), 0, 0)
        n = n / np.linalg.norm(n)
        over = p @ n - (height - 0.6) * n[2] * 0.985 + shift * 0.5 + 0.10 * kit.octaves(p * 1.1, 3, seed + 5)
        p -= n * np.maximum(over, 0)[:, None]
    kit.move(stone, p)
    kit.remesh(stone, 0.028)
    p, n = kit.points(stone), kit.normals(stone)
    wide = p * (1, 1, 0.45)
    push = 0.20 * kit.octaves(wide * 0.75, 3, seed)
    # Slabs that split off left ledges: noise in steps, bent so that no ledge is straight.
    level = kit.octaves(p * (0.9, 0.9, 0.5) + 0.25 * kit.octaves(p * 1.7, 2, seed + 9)[:, None], 2, seed + 1) * 5
    push += 0.05 * (np.floor(level) + kit.step(0.80, 1.0, level % 1))
    # Clefts run up the stone.
    lines = np.abs(kit.octaves(p * (1.5, 1.5, 0.28) + 0.2 * kit.octaves(p * 2.2, 3, seed + 3)[:, None], 2, seed + 2))
    push -= 0.13 * (1 - kit.step(0.0, 0.055, lines)) * kit.step(-0.1, 0.35, kit.noise(p * 0.6, seed + 4))
    push += 0.035 * kit.octaves(p * 3.5, 4, seed + 6, 0.6) + 0.012 * kit.octaves(p * 14, 3, seed + 7, 0.6)
    kit.move(stone, p + n * push[:, None])


def paint(seed):
    """Grey rock with old and young lichen. Which grows where: yellow in the sun above, moss in the wet below."""
    s = kit.Paint("stone")
    place = s.bend(1.5, 0.35, s.stretch((1, 1, 1)))
    # Rock.
    wide, middle, grain = s.noise(0.9, 5), s.noise(5, 8, 0.62), s.noise(55, 5, 0.7)
    rock = s.mix(s.ramp(0.35, 0.65, wide), (0.185, 0.170, 0.150), (0.285, 0.262, 0.228))
    rock = s.mix(s.ramp(0.48, 0.70, middle), rock, (0.35, 0.325, 0.285))
    rock = s.mix(s.times(s.ramp(0.52, 0.75, s.noise(2.2, 6, 0.6, s.stretch((1, 1, 0.18)))), 0.6), rock, (0.090, 0.082, 0.074))
    rock = s.shade(rock, s.ramp(0.25, 0.75, grain, (0.70, 1.28)))
    split = s.cells(2.6, "DISTANCE_TO_EDGE", s.bend(3.5, 0.28, s.stretch((1, 1, 0.55))))
    crack = s.times(s.ramp(0.0, 0.016, split, (1, 0)), s.ramp(0.46, 0.60, s.noise(1.3, 3)))
    pit = s.ramp(0.10, 0.26, s.cells(38, where=s.bend(9, 0.04)), (1, 0))
    pit = s.times(pit, s.ramp(0.45, 0.62, s.noise(4, 3)))
    rock = s.mix(s.times(crack, 0.85), rock, (0.035, 0.031, 0.027))
    rock = s.mix(s.times(pit, 0.5), rock, (0.09, 0.083, 0.074))
    # Crusts of lichen grow as discs that run into each other and die off in the middle.
    def crust(scale, share, bend):
        cells = s.cells(scale, where=s.bend(scale * 1.9, bend / scale), output="Distance")
        edge = s.add(cells, s.times(s.add(s.noise(scale * 6, 5, 0.7), -0.5), 0.55))
        there = s.ramp(share - 0.05, share + 0.06, s.noise(0.75 + scale * 0.05, 4, 0.6, place), (0, 1))
        return s.times(s.ramp(0.30, 0.42, edge, (1, 0)), there), cells

    up, high = s.up(), s.height()
    pale, pale_cells = crust(3.4, 0.50, 0.5)
    yellow, yellow_cells = crust(5.5, 0.49, 0.5)
    small, _ = crust(13, 0.50, 0.5)
    yellow = s.times(yellow, s.ramp(-0.35, 0.35, s.add(up, s.times(s.add(high, -2.0), 0.12))))
    color = s.mix(s.times(pale, 0.85), rock, s.mix(s.ramp(0.1, 0.35, pale_cells), (0.36, 0.37, 0.31), (0.44, 0.455, 0.37)))
    color = s.mix(s.times(yellow, 0.9), color, s.mix(s.ramp(0.05, 0.38, yellow_cells), (0.235, 0.225, 0.075), (0.36, 0.345, 0.10)))
    color = s.mix(s.times(small, 0.65), color, (0.24, 0.255, 0.135))
    # Moss sits in hollows, on ledges and near the ground.
    wet = s.add(s.ramp(0.0, 1.9, high, (0.55, 0.0)), s.ramp(0.35, 0.9, up, (0.0, 0.5)))
    moss = s.ramp(0.52, 0.66, s.add(s.times(s.noise(2.4, 8, 0.65), 0.75), s.times(wet, 0.42)))
    tuft = s.noise(70, 4, 0.75)
    color = s.mix(moss, color, s.mix(s.ramp(0.35, 0.65, tuft), (0.045, 0.058, 0.017), (0.135, 0.150, 0.045)))
    # Soil splashes up at the foot.
    soil = s.ramp(-0.05, 0.75, s.add(high, s.times(s.noise(3, 5), -0.7)), (0.75, 0.0))
    color = s.mix(soil, color, (0.105, 0.076, 0.046))
    crusts = s.add(s.add(s.times(pale, 0.10), s.times(yellow, 0.16)), s.times(small, 0.10))
    height = s.add(s.times(middle, 0.35), s.times(grain, 0.16))
    height = s.add(height, s.add(s.times(crack, -0.9), s.times(pit, -0.28)))
    height = s.add(height, s.add(crusts, s.times(moss, s.add(0.25, s.times(tuft, 0.55)))))
    s.bump(height, 0.022)
    s.look(color, s.ramp(0.3, 0.7, grain, (0.84, 0.98)))
    return s


for name, seed, foot, height, narrow, lean, broken in STONES:
    random = kit.start(seed)
    stone = kit.mesh(name, *shape(random, seed, foot, height, narrow, lean, broken))
    weather(stone, seed, height, broken)
    kit.thin_out(stone, 14000)
    # What lies deeper than any ground nearby is never seen.
    kit.smooth(stone, 55)
    kit.unwrap(stone)
    kit.bake(stone, paint(seed), name, "stone", 2048)
    kit.save(name, [stone])
