#!/usr/bin/env python3
"""Remaster PBR material maps from the shipped (diffuse-only) KotOR textures.

Offline generator for the Remaster's --remaster-pbr-dir (docs/remaster/pbr.md). For each texture it writes, to a
cache folder outside the repo and outside the install:

    <resref>_n.png   tangent-space normal, RGB = (x, y, z) * 0.5 + 0.5; +x along +u, +y along +v (down the rows:
                     the engine's texel order), z out of the surface
    <resref>_h.png   height, 0 deep .. 255 high (high-frequency detail only)
    <resref>_r.png   perceptual roughness, the material class's base x a detail modulation (never below the base)
    <resref>_ao.png  R ambient occlusion, G cavity (1 = open), B 0
    index.txt        one line per texture: resref class normal_strength parallax_metres source

KotOR textures have their lighting painted in. So the maps are made from the luminance with the low frequencies
removed first (de-lit: a painted shadow under a ledge is a large, smooth darkening, not a bump), its local
contrast equalised (detail inside a painted shadow counts as much as in the light), and the height is taken from
the remaining high-frequency detail only.

Sources, strongest first: maps for the texture in --override-dir (a texture pack's <resref>_n / _normal etc.), a
higher-resolution copy of the texture in --override-dir (the maps are made from it), the TXI's bump map
(bumpmaptexture: the grey height map retail ships), then the texture itself.

The install is only ever read (rb); the generator refuses an output folder inside it.

    python tools/pbr/pbr_gen.py --modules korr_m36aa tat_m18aa --out C:/dev-overflow/kotor-lanes/pbr-cache
"""

from __future__ import annotations

import argparse
import io
import os
import re
import struct
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools"))

from viewer import kotor as K  # noqa: E402  (read-only install access)
from viewer import lyt as vlyt  # noqa: E402
from viewer import mdl as vmdl  # noqa: E402

DEFAULT_INSTALL = "E:/SteamLibrary/steamapps/common/swkotor"
DEFAULT_OUT = "C:/dev-overflow/kotor-lanes/pbr-cache"

# --------------------------------------------------------------------------------------------------------------
# Classes: the engine's SurfaceClass names, plus finer generator profiles picked from the texture name.
# normal: gradient strength; pom: parallax depth in metres (0 = none); ao: occlusion strength; base: roughness
# when the engine's table gives none; smooth: the finest detail kept (pixels of blur on the height).
PROFILES = {
    "rock":    dict(normal=1.20, pom=0.040, ao=0.6, base=0.90, smooth=1.0, band=24),
    "stone":   dict(normal=1.00, pom=0.025, ao=0.6, base=0.85, smooth=1.0, band=32),
    "ground":  dict(normal=0.25, pom=0.006, ao=0.5, base=0.92, smooth=1.3, band=48),
    "sand":    dict(normal=0.35, pom=0.006, ao=0.4, base=0.95, smooth=1.4, band=32),
    "bark":    dict(normal=1.20, pom=0.025, ao=0.6, base=0.90, smooth=1.0, band=24),
    "wall":    dict(normal=0.50, pom=0.010, ao=0.5, base=0.75, smooth=1.2, band=40),
    "floor":   dict(normal=0.30, pom=0.006, ao=0.5, base=0.60, smooth=1.3, band=48),
    "metal":   dict(normal=0.50, pom=0.005, ao=0.5, base=0.40, smooth=1.0, band=32),
    "wood":    dict(normal=0.60, pom=0.008, ao=0.6, base=0.75, smooth=1.1, band=32),
    "polished": dict(normal=0.30, pom=0.0, ao=0.4, base=0.20, smooth=1.3, band=48),
    "foliage": dict(normal=0.50, pom=0.0, ao=0.5, base=0.85, smooth=1.1, band=32),
    "grass":   dict(normal=0.0, pom=0.0, ao=0.5, base=0.90, smooth=1.2, band=40),
    "fabric":  dict(normal=0.30, pom=0.0, ao=0.4, base=0.85, smooth=1.3, band=40),
    "skin":    dict(normal=0.15, pom=0.0, ao=0.3, base=0.60, smooth=1.5, band=48),
    "unknown": dict(normal=0.50, pom=0.008, ao=0.5, base=0.75, smooth=1.2, band=40),
}
# Classes that get no maps: UI, sky, glows, water, glass (and lightmaps / environment maps, by name).
SKIP_CLASSES = {"sky", "emissive", "water", "glass"}

NAME_RULES = [
    ("skin", r"(^|_)(skin|face|head)|^p[fm]h|^n_.*h\d"),
    ("bark", r"bark|trunk|tree|wroot|root"),
    ("sand", r"sand|dune|aash"),
    ("rock", r"rock|rok|rck|cliff|clif|boulder|cave|crag|mesa|canyon"),
    ("ground", r"dirt|grnd|ground|mud|gravel|soil|path|earth|ash"),
    ("grass", r"grass|grs|lawn|moss"),
    ("stone", r"stone|stn|brick|cobble|marble|slab|ruin|tomb"),
    ("metal", r"metal|mtl|steel|iron|pipe|grate|panel|panl|pnl|tech|hull|vent|plate|door|dor|rust|crate"),
    ("wood", r"wood|wd|plank|board|log"),
    ("floor", r"flr|floor|tile"),
    ("wall", r"wal|wll|wl\d|trim|trm|tirm|ceil|col|pillar|town"),
    ("fabric", r"cloth|fabric|rug|carpet|banner|tent|curtain|sail"),
    ("foliage", r"leaf|leav|ivy|vine|fern|bush|shrub|plant|flower|fol"),
]
# Character / creature textures: never parallax (off for characters), subtle at most.
CHARACTER = re.compile(r"^(p_|n_|c_|pm|pf|pmb|pfb|pmh|pfh|w_|i_|mi_)")


def profile_for(name: str, engine_class: str | None) -> tuple[str, dict] | None:
    """The generator profile for a texture, or None to skip it."""
    if name.startswith("cm_") or re.search(r"_lm\d*$", name) or name.startswith("__"):
        return None  # environment / light maps
    if engine_class in SKIP_CLASSES:
        return None
    if re.search(r"sky|glow|lite|lgt|light|lit\d|holo|scr\d|screen|water|wtr|fx_|_fx|shade|shadow|blas|blst|"
                 r"outline|alpha|win\d|window|star|dust\d", name):
        return None
    by_name = None
    for prof, pattern in NAME_RULES:
        if re.search(pattern, name):
            by_name = prof
            break
    chosen = by_name
    if engine_class in ("skin", "fabric", "polished"):
        chosen = engine_class
    elif engine_class == "metal" and by_name in (None, "wall", "floor", "metal"):
        chosen = "metal"
    elif engine_class == "wood" and by_name in (None, "wall", "floor"):
        chosen = "wood"
    elif engine_class == "foliage" and by_name in (None,):
        chosen = "foliage"
    elif engine_class == "stone" and by_name in (None, "wall", "floor"):
        chosen = "stone" if by_name is None else by_name
    if chosen is None:
        chosen = "unknown"
    if chosen == "grass":
        return None  # grass ground: the nature lane's grass covers it; no relief of ours (coordinator, 7 Dec)
    prof = dict(PROFILES[chosen])
    if CHARACTER.match(name):
        prof["pom"] = 0.0
        prof["normal"] = min(prof["normal"], 0.3)
    return chosen, prof


# --------------------------------------------------------------------------------------------------------------
# Texture decoding (TPC: DXT1 / DXT5 / raw; TGA via PIL in file row order, as the engine addresses it).

def _rgb565(c: np.ndarray) -> np.ndarray:
    r = ((c >> 11) & 31).astype(np.int32)
    g = ((c >> 5) & 63).astype(np.int32)
    b = (c & 31).astype(np.int32)
    return np.stack([(r * 255 + 15) // 31, (g * 255 + 31) // 63, (b * 255 + 15) // 31], -1)


def _decode_dxt(data: bytes, off: int, w: int, h: int, dxt5: bool) -> np.ndarray:
    bw, bh = max(1, (w + 3) // 4), max(1, (h + 3) // 4)
    bsize = 16 if dxt5 else 8
    n = bw * bh
    blocks = np.frombuffer(data, dtype=np.uint8, count=n * bsize, offset=off).reshape(n, bsize)
    col = blocks[:, 8:16] if dxt5 else blocks[:, 0:8]
    c0 = col[:, 0].astype(np.uint32) | (col[:, 1].astype(np.uint32) << 8)
    c1 = col[:, 2].astype(np.uint32) | (col[:, 3].astype(np.uint32) << 8)
    bits = (col[:, 4].astype(np.uint32) | (col[:, 5].astype(np.uint32) << 8)
            | (col[:, 6].astype(np.uint32) << 16) | (col[:, 7].astype(np.uint32) << 24))
    p0, p1 = _rgb565(c0), _rgb565(c1)
    four = (c0 > c1) | dxt5
    p2 = np.where(four[:, None], (2 * p0 + p1) // 3, (p0 + p1) // 2)
    p3 = np.where(four[:, None], (p0 + 2 * p1) // 3, 0)
    pal = np.stack([p0, p1, p2, p3], 1)  # n, 4, 3
    idx = (bits[:, None] >> (2 * np.arange(16, dtype=np.uint32))[None, :]) & 3  # n, 16
    rgb = np.take_along_axis(pal, idx[:, :, None].astype(np.int64).repeat(3, 2), 1)  # n, 16, 3
    if dxt5:
        a0 = blocks[:, 0].astype(np.int32)
        a1 = blocks[:, 1].astype(np.int32)
        abits = np.zeros(n, dtype=np.uint64)
        for i in range(6):
            abits |= blocks[:, 2 + i].astype(np.uint64) << np.uint64(8 * i)
        tbl = np.zeros((n, 8), dtype=np.int32)
        tbl[:, 0], tbl[:, 1] = a0, a1
        big = a0 > a1
        for i in range(1, 7):
            tbl[:, 1 + i] = np.where(big, ((7 - i) * a0 + i * a1) // 7, 0)
        for i in range(1, 5):
            tbl[:, 1 + i] = np.where(big, tbl[:, 1 + i], ((5 - i) * a0 + i * a1) // 5)
        tbl[:, 6] = np.where(big, tbl[:, 6], 0)
        tbl[:, 7] = np.where(big, tbl[:, 7], 255)
        aidx = ((abits[:, None] >> (np.uint64(3) * np.arange(16, dtype=np.uint64))[None, :]) & np.uint64(7)).astype(np.int64)
        alpha = np.take_along_axis(tbl, aidx, 1)
    else:
        alpha = np.where((~four[:, None]) & (idx == 3), 0, 255)
    out = np.concatenate([rgb, alpha[:, :, None]], 2).astype(np.uint8)  # n, 16, 4
    out = out.reshape(bh, bw, 4, 4, 4).transpose(0, 2, 1, 3, 4).reshape(bh * 4, bw * 4, 4)
    return out[:h, :w]


def decode_tpc(data: bytes) -> tuple[np.ndarray, str]:
    """The top mip (H x W x 4 uint8, file row order) and the trailing TXI text."""
    data_size, = struct.unpack_from("<I", data, 0)
    w, h = struct.unpack_from("<HH", data, 8)
    enc, mips = data[12], data[13]
    off = 128
    if enc == 1:
        g = np.frombuffer(data, np.uint8, w * h, off).reshape(h, w)
        img = np.stack([g, g, g, np.full_like(g, 255)], -1)
        chain_unit = 1
    elif enc == 2 and data_size == w * h * 3:
        rgb = np.frombuffer(data, np.uint8, w * h * 3, off).reshape(h, w, 3)
        img = np.concatenate([rgb, np.full((h, w, 1), 255, np.uint8)], -1)
        chain_unit = 3
    elif enc == 4 and (data_size == w * h * 4 or data_size == 0):
        img = np.frombuffer(data, np.uint8, w * h * 4, off).reshape(h, w, 4).copy()
        chain_unit = 4
    elif enc == 0x0C:
        bgra = np.frombuffer(data, np.uint8, w * h * 4, off).reshape(h, w, 4)
        img = bgra[:, :, [2, 1, 0, 3]].copy()
        chain_unit = 4
    elif enc in (2, 4):
        img = _decode_dxt(data, off, w, h, enc == 4)
        chain_unit = 0
    else:
        raise ValueError(f"TPC encoding 0x{enc:02x}")
    # The TXI follows the mip chain.
    size = 0
    ww, hh = w, h
    for _ in range(max(1, mips)):
        if chain_unit:
            size += ww * hh * chain_unit
        else:
            size += max(1, (ww + 3) // 4) * max(1, (hh + 3) // 4) * (16 if enc == 4 else 8)
        ww, hh = max(1, ww // 2), max(1, hh // 2)
    tail = data[off + size:]
    txi = tail.decode("latin-1", "replace") if tail[:1].isalpha() else ""
    return img, txi


def decode_tga(data: bytes) -> np.ndarray:
    img = np.array(Image.open(io.BytesIO(data)).convert("RGBA"))
    # PIL returns top-down; the engine keeps a bottom-up TGA in file order (TextureCache.cpp decode).
    if len(data) > 17 and (data[17] & 0x20) == 0:
        img = img[::-1].copy()
    return img


def load_image_file(path: Path) -> np.ndarray:
    data = path.read_bytes()
    if path.suffix.lower() == ".tpc":
        return decode_tpc(data)[0]
    if path.suffix.lower() == ".tga":
        return decode_tga(data)
    return np.array(Image.open(path).convert("RGBA"))


# --------------------------------------------------------------------------------------------------------------
# The maps.

def gauss(x: np.ndarray, sigma: float) -> np.ndarray:
    return ndimage.gaussian_filter(x, sigma, mode="wrap") if sigma > 0 else x


def delit_detail(rgb: np.ndarray) -> np.ndarray:
    """The texture's luminance detail with the painted lighting removed: log luminance minus its low frequencies,
    divided by the local detail amplitude (so a painted shadow keeps its detail, and is not itself a bump)."""
    lum = rgb[..., 0] * 0.2126 + rgb[..., 1] * 0.7152 + rgb[..., 2] * 0.0722
    log_l = np.log(lum + 0.03)
    n = min(rgb.shape[0], rgb.shape[1])
    shading = gauss(log_l, max(2.0, n / 12.0))  # painted light and shadow: the smooth part
    detail = log_l - shading
    # Equalise to the texture's own typical amplitude (never above it: a clean panel stays clean, its faint noise
    # is not blown up into bumps).
    amplitude = np.sqrt(gauss(detail * detail, max(2.0, n / 16.0)))
    typical = float(np.median(amplitude)) + 1e-4
    return np.clip(detail * typical / np.maximum(amplitude, 0.5 * typical), -3.0 * typical, 3.0 * typical)


def height_from_detail(detail: np.ndarray, smooth: float, band: float = 24.0) -> np.ndarray:
    """High frequencies only: the detail between `smooth` px and 1/`band` of the texture, in 0..1."""
    n = min(detail.shape)
    fine = gauss(detail, smooth)
    broad = gauss(fine, max(2.0, n / band))
    h = fine - 0.6 * broad
    # Absolute scale (log luminance units): busy rock fills the range, a clean wall stays nearly flat.
    return 0.5 + 0.5 * np.tanh((h - float(np.median(h))) / 0.3)


def normal_from_height(h: np.ndarray, strength: float) -> np.ndarray:
    """+x along +u (columns), +y along +v (rows), z up. Strength is per 256 texels of the texture, so a 512 map and
    a 256 map of the same surface give the same slopes."""
    n = min(h.shape)
    k = strength * 3.0 * (n / 256.0)
    # Sobel on a slightly smoothed height: no single-texel noise in the normals (shimmer under the upscaler).
    hs = gauss(h, 0.6)
    dx = ndimage.sobel(hs, axis=1, mode="wrap") / 8.0
    dy = ndimage.sobel(hs, axis=0, mode="wrap") / 8.0
    nx, ny, nz = -dx * k, -dy * k, np.ones_like(h)
    length = np.sqrt(nx * nx + ny * ny + nz * nz)
    return np.stack([nx / length, ny / length, nz / length], -1)


def occlusion(h: np.ndarray, ao_strength: float) -> tuple[np.ndarray, np.ndarray]:
    """AO from how far a texel lies below its neighbourhood (a few scales), cavity from the finest scale."""
    n = min(h.shape)
    ao = np.ones_like(h)
    for sigma, weight in ((n / 128.0, 0.5), (n / 48.0, 0.35), (n / 20.0, 0.25)):
        below = np.maximum(gauss(h, max(1.0, sigma)) - h, 0.0)
        ao -= weight * below
    ao = np.clip(1.0 - (1.0 - ao) * 1.2 * ao_strength, 0.5, 1.0)
    cavity = np.clip(1.0 - np.maximum(gauss(h, 1.5) - h, 0.0) * 3.0 * ao_strength, 0.5, 1.0)
    return ao, cavity


def roughness_map(base: float, h: np.ndarray, cavity: np.ndarray, detail: np.ndarray) -> np.ndarray:
    """The class's base, rougher in cavities and on busy detail; never below the base (the engine also keeps
    max(table, map): the maps make nothing glossier)."""
    busy = np.clip(np.abs(gauss(detail, 1.0)) / 0.6, 0.0, 1.0)
    r = base * (1.0 + 0.25 * (1.0 - cavity) / 0.5 + 0.08 * busy)
    return np.clip(r, base, 1.0)


def to_u8(x: np.ndarray) -> np.ndarray:
    return np.clip(np.round(x * 255.0), 0, 255).astype(np.uint8)


# --------------------------------------------------------------------------------------------------------------
# Inputs.

def parse_txi(text: str) -> dict:
    out = {}
    for line in text.splitlines():
        parts = line.strip().split()
        if len(parts) >= 2:
            out[parts[0].lower()] = parts[1].lower()
        elif len(parts) == 1:
            out[parts[0].lower()] = ""
    return out


class Install:
    def __init__(self, gdir: str):
        self.game = K.Game(gdir)
        self.game.add_packs()
        self.module = None

    def bind(self, module: str):
        self.module = module
        self.game.use_module(module)
        self.game.add_packs()

    def texture(self, resref: str) -> tuple[np.ndarray, dict] | None:
        hit = self.game.find(resref, K.T_TPC)
        txi = ""
        if hit is not None:
            img, txi = decode_tpc(hit[0])
        else:
            hit = self.game.find(resref, K.T_TGA)
            if hit is None:
                return None
            img = decode_tga(hit[0])
        side = self.game.find(resref, K.T_TXI)
        if side is not None:
            txi = side[0].decode("latin-1", "replace")
        return img, parse_txi(txi)

    def room_textures(self, module: str) -> list[str]:
        """The textures of the area's room models (LYT rooms)."""
        self.bind(module)
        names: list[str] = []
        lyt_data = None
        ifo = self.game.find("module", K.T_IFO)
        area = module
        if ifo is not None:
            from viewer import gffx
            g = gffx.gff_from_bytes(ifo[0], "module.ifo")
            rows = gffx.list_field(g, 0, "Mod_Area_list")
            if rows and isinstance(rows[0].get("Area_Name"), str):
                area = rows[0]["Area_Name"]
        hit = self.game.find(area, K.T_LYT)
        if hit is not None:
            lyt_data = hit[0]
        if lyt_data is None:
            return names
        rooms, _hooks = vlyt.parse_lyt(lyt_data)
        for room in rooms:
            key = room["room"].lower()
            m = self.game.find(key, K.T_MDL)
            x = self.game.find(key, K.T_MDX)
            if m is None or x is None:
                continue
            try:
                model = vmdl.Mdl(m[0], x[0], key + ".mdl")
            except Exception as failure:  # a model the minimal parser cannot read: skip it
                print(f"  {key}: model not read ({failure})")
                continue
            for nd in model.nodes.values():
                t = (nd.get("tex0") or "").strip().lower()
                if t and t != "null" and t not in names:
                    names.append(t)
        return names


def read_materials_log(path: Path) -> dict[str, str]:
    """resref -> class from an engine log made with --remaster-debug-materials."""
    out = {}
    pattern = re.compile(r"remaster materials: \d+ (\S+) (\w+) \[(\w+): ([^\]]*)\]")
    for line in path.read_text(errors="replace").splitlines():
        m = pattern.search(line)
        if m and not m.group(4).startswith("not drawn"):
            cls = m.group(2).lower()
            # A TXI environment map made the engine call it polished or metal, but the walkmesh says what is walked
            # on (kas_m23aa lka_wall01: "txi env cm_kashyyyk, walkmesh wood 100%", the shining walkway planks): the
            # walkmesh's class, so the maps' roughness floor is the wood's and not the polish's.
            walked = re.search(r"walkmesh (\w+) (\d+)%", m.group(4))
            if cls in ("polished", "metal") and "txi env" in m.group(4) and walked and int(walked.group(2)) >= 50                     and walked.group(1).lower() in PROFILES:
                cls = walked.group(1).lower()
            out[m.group(1).lower()] = cls
    return out


def inside(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


OVERRIDE_MAP_SUFFIXES = {
    "n": ("_n", "_normal", "_nrm", "_norm"),
    "h": ("_h", "_height", "_disp", "_displacement", "_bump"),
    "r": ("_r", "_rough", "_roughness"),
    "ao": ("_ao", "_occlusion"),
}


def find_override(override_dir: Path | None, stem: str) -> Path | None:
    if override_dir is None:
        return None
    for ext in (".tga", ".png", ".dds", ".tpc"):
        for p in (override_dir / (stem + ext), override_dir / (stem.upper() + ext)):
            if p.exists():
                return p
    return None


# --------------------------------------------------------------------------------------------------------------

def generate(install: Install, resref: str, engine_class: str | None, out: Path, override_dir: Path | None,
             force: bool, preview: Path | None) -> str | None:
    picked = profile_for(resref, engine_class)
    if picked is None:
        return None
    prof_name, prof = picked
    targets = {k: out / f"{resref}_{k}.png" for k in ("n", "h", "r", "ao")}
    if not force and all(p.exists() for p in targets.values()):
        return f"{resref} {prof_name} {prof['normal']:.2f} {prof['pom']:.3f} cached"
    shipped = install.texture(resref)
    if shipped is None:
        print(f"  {resref}: not found")
        return None
    img, txi = shipped
    if "envmaptexture" in txi and engine_class is None and prof_name == "unknown":
        prof = dict(PROFILES["metal"])
        prof_name = "metal"
    if txi.get("proceduretype") or txi.get("blending") == "additive" or txi.get("isbumpmap"):
        return None  # water / animated, glows, a bump map itself
    if txi.get("decal") == "1" or txi.get("cube") == "1":
        return None
    source = "shipped"
    hires = find_override(override_dir, resref)
    if hires is not None:
        try:
            img = load_image_file(hires)
            source = "override"
        except Exception as failure:
            print(f"  {resref}: override {hires.name} not read ({failure})")
    alpha = img[..., 3].astype(np.float32) / 255.0
    alpha_is_mask = bool(txi.get("envmaptexture") or txi.get("bumpyshinytexture"))  # alpha = reflection mask
    card = prof_name in ("foliage", "grass") or re.search(r"leaf|fence|grill|branch|plant|net|web", resref)
    if not alpha_is_mask and card and 0.04 < (alpha < 0.5).mean() < 0.97:
        return None  # an alpha card (leaves, grilles, fences): nothing to bump
    rgb = img[..., :3].astype(np.float32) / 255.0

    detail = delit_detail(rgb)
    h = height_from_detail(detail, prof["smooth"], prof["band"])
    # Retail's own bump map (a grey height map), when the TXI names one: it leads the height.
    bump_name = txi.get("bumpmaptexture") or ""
    if bump_name:
        bump = install.texture(bump_name)
        if bump is not None:
            b = bump[0][..., :3].astype(np.float32).mean(-1) / 255.0
            b = np.array(Image.fromarray(to_u8(b)).resize((h.shape[1], h.shape[0]), Image.BILINEAR)) / 255.0
            b = b - gauss(b, max(3.0, min(b.shape) / 24.0)) * 0.6
            lo, hi = np.percentile(b, [1, 99])
            b = np.clip((b - lo) / max(hi - lo, 1e-6), 0, 1)
            h = 0.7 * b + 0.3 * h
            source += "+txibump"
    normal = normal_from_height(h, prof["normal"])
    ao, cavity = occlusion(h, prof["ao"])
    rough = roughness_map(prof["base"], h, cavity, detail)

    # Maps a texture pack ships for this texture replace the derived ones.
    if override_dir is not None:
        for key, suffixes in OVERRIDE_MAP_SUFFIXES.items():
            for suffix in suffixes:
                p = find_override(override_dir, resref + suffix)
                if p is None:
                    continue
                m = load_image_file(p).astype(np.float32) / 255.0
                m = np.array(Image.fromarray(to_u8(m)).resize((h.shape[1], h.shape[0]), Image.BILINEAR)) / 255.0
                if key == "n":
                    v = m[..., :3] * 2.0 - 1.0
                    v[..., 1] = -v[..., 1]  # packs use the OpenGL convention (+y up the image); ours runs down
                    normal = v / np.linalg.norm(v, axis=-1, keepdims=True).clip(1e-6)
                elif key == "h":
                    h = m[..., :3].mean(-1)
                elif key == "r":
                    rough = np.maximum(m[..., :3].mean(-1), prof["base"] * 0.9)
                elif key == "ao":
                    ao = m[..., :3].mean(-1)
                source += f"+pack{suffix}"
                break

    out.mkdir(parents=True, exist_ok=True)
    Image.fromarray(to_u8(normal * 0.5 + 0.5), "RGB").save(targets["n"])
    Image.fromarray(to_u8(h), "L").save(targets["h"])
    Image.fromarray(to_u8(rough), "L").save(targets["r"])
    Image.fromarray(np.stack([to_u8(ao), to_u8(cavity), np.zeros_like(to_u8(ao))], -1), "RGB").save(targets["ao"])
    if preview is not None:
        write_preview(preview / f"{resref}.png", rgb, normal, h, ao, cavity, rough)
    return f"{resref} {prof_name} {prof['normal']:.2f} {prof['pom']:.3f} {source}"


def write_preview(path: Path, rgb, normal, h, ao, cavity, rough):
    """A contact strip: the texture, the de-lit relit under a raking light from two sides, height, normal, AO x
    cavity, roughness."""
    l1 = np.array([0.7, -0.5, 0.5]); l1 /= np.linalg.norm(l1)
    l2 = np.array([-0.7, 0.5, 0.5]); l2 /= np.linalg.norm(l2)
    albedo = rgb
    lit1 = albedo * (np.clip(normal @ l1, 0, 1) * ao)[..., None] * 1.6
    lit2 = albedo * (np.clip(normal @ l2, 0, 1) * ao)[..., None] * 1.6
    g = lambda x: np.repeat(x[..., None], 3, -1)
    tiles = [rgb, lit1, lit2, g(h), normal * 0.5 + 0.5, g(ao * cavity), g(rough)]
    strip = np.concatenate([to_u8(np.clip(t, 0, 1)) for t in tiles], 1)
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(strip, "RGB").save(path)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--install", default=os.environ.get("KOTOR_GAME_DIR", DEFAULT_INSTALL))
    ap.add_argument("--modules", nargs="*", default=[], help="module stems: their room textures")
    ap.add_argument("--textures", nargs="*", default=[], help="extra resrefs")
    ap.add_argument("--materials-log", nargs="*", default=[], type=Path,
                    help="engine logs made with --remaster-debug-materials: their textures and classes")
    ap.add_argument("--override-dir", type=Path, default=None, help="texture pack folder (read only)")
    ap.add_argument("--out", type=Path, default=Path(DEFAULT_OUT))
    ap.add_argument("--preview", type=Path, default=None, help="write contact strips here")
    ap.add_argument("--force", action="store_true")
    args = ap.parse_args(argv)

    install_dir = Path(args.install)
    if inside(args.out, install_dir) or (args.preview is not None and inside(args.preview, install_dir)):
        print("refused: the output folder lies inside the install (the install is read only)")
        return 2
    if inside(args.out, REPO):
        print("refused: the output folder lies inside the repo (generated maps are never committed)")
        return 2

    install = Install(str(install_dir))
    classes: dict[str, str] = {}
    for log in args.materials_log:
        classes.update(read_materials_log(log))
    wanted: list[tuple[str, str]] = []  # (module, resref)
    for module in args.modules:
        for t in install.room_textures(module):
            wanted.append((module, t))
        print(f"{module}: {sum(1 for m, _ in wanted if m == module)} room textures")
    for t in list(classes) + [t.lower() for t in args.textures]:
        wanted.append((args.modules[0] if args.modules else "", t))

    index_path = args.out / "index.txt"
    index: dict[str, str] = {}
    if index_path.exists():
        for line in index_path.read_text().splitlines():
            if line.strip() and not line.startswith("#"):
                index[line.split()[0]] = line
    done = set()
    t0 = time.time()
    for module, resref in wanted:
        if resref in done:
            continue
        done.add(resref)
        if module and install.module != module:
            install.bind(module)
        try:
            line = generate(install, resref, classes.get(resref), args.out, args.override_dir, args.force, args.preview)
        except Exception as failure:
            print(f"  {resref}: failed ({failure})")
            continue
        if line is None:
            index.pop(resref, None)
            continue
        line = line.replace(" cached", f" {index.get(resref, 'x x x x shipped').split()[-1]}") if line.endswith(" cached") else line
        index[resref] = line
        print("  " + line)
    args.out.mkdir(parents=True, exist_ok=True)
    with open(index_path, "w", newline="\n") as f:
        f.write("# resref class normal_strength parallax_metres source (tools/pbr/pbr_gen.py)\n")
        for key in sorted(index):
            f.write(index[key] + "\n")
    print(f"{len(index)} textures with maps in {args.out} ({time.time() - t0:.1f} s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
