#!/usr/bin/env python3
"""Prepare a PRIVATE copy of retail KotOR 1 for retailcap captures (never the Steam install).

  prepare_copy.py ini   <copy dir>
  prepare_copy.py save  <copy dir> <source save folder> [--appearance 92] [--gender 1] [--slot "000010 - RETAILCAP"]
  prepare_copy.py nss   <copy dir> <name> <file.nss> --compiler <nwnnsscomp.exe> --nwscript <nwscript.nss>

ini:  windowed 1920x1080 (no display-mode change), cheats on (the retail command interpreter's `warp`), sound off,
      movies off, mouse teleport off. Graphics quality keys are left as the copy has them (see README in the report).
save: copies a retail save folder into the copy's saves and patches, in place and size-preserving, the player
      creature's WORD Appearance_Type and BYTE Gender inside SAVEGAME.sav -> <LASTMODULE>.sav -> Module.ifo
      (Mod_PlayerList), so the PC matches our engine's default player (appearance.2da row 92).
nss:  compiles a setup script into the copy's Override (run by retailcap.dll's `script` step).
"""
from __future__ import annotations

import argparse
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path


def refuse_steam(path: Path) -> None:
    low = str(path.resolve()).lower()
    if "steamlibrary" in low or "steamapps" in low:
        sys.exit(f"refusing to write inside a Steam library: {path}")
    if not (path / "swkotor.exe").is_file():
        sys.exit(f"not a game copy (no swkotor.exe): {path}")


# --------------------------------------------------------------------------------------------------------------- ini
INI = {
    "Graphics Options": {"FullScreen": "0", "AllowWindowedMode": "1", "Width": "1920", "Height": "1080",
                         "RefreshRate": "60", "V-Sync": "0"},
    # Movies off: the menu is up in under a second (run unk_m41aa 8 Dec). The boot crash once blamed on this
    # (0x45a321) came from an ini written with CR CR LF line ends, fixed in set_ini.
    "Game Options": {"EnableCheats": "1", "Disable Movies": "1", "Enable Mouse Teleporting To Buttons": "0",
                     "Tutorial Popups": "0", "AutoSave": "0", "Mini Map": "1"},
    "Sound Options": {"Disable Sound": "1"},
}


def set_ini(copy: Path) -> None:
    path = copy / "swkotor.ini"
    lines = path.read_text(encoding="latin-1").splitlines()
    out: list[str] = []
    section = None
    seen: dict[str, set[str]] = {s: set() for s in INI}

    def flush(sec):
        if sec in INI:
            for k, v in INI[sec].items():
                if k not in seen[sec]:
                    out.append(f"{k}={v}")
                    seen[sec].add(k)

    for line in lines:
        m = re.match(r"^\[(.+)\]\s*$", line)
        if m:
            # missing keys go at the end of their section, before the blank lines that close it
            trailing = []
            while out and not out[-1].strip():
                trailing.append(out.pop())
            flush(section)
            out.extend(trailing)
            section = m.group(1)
            out.append(line)
            continue
        kv = re.match(r"^([^=]+)=(.*)$", line)
        if kv and section in INI and kv.group(1) in INI[section]:
            key = kv.group(1)
            out.append(f"{key}={INI[section][key]}")
            seen[section].add(key)
            continue
        out.append(line)
    flush(section)
    for sec in INI:
        if not seen[sec]:
            out.append(f"[{sec}]")
            flush(sec)
    # bytes: text mode on Windows would turn each \n into \r\n again (\r\r\n), which retail's ini reader misreads
    path.write_bytes(("\r\n".join(out) + "\r\n").encode("latin-1"))
    print(f"ini: {path}")
    for sec, kv in INI.items():
        print(f"  [{sec}] " + ", ".join(f"{k}={v}" for k, v in kv.items()))


# --------------------------------------------------------------------------------------------------------------- erf
def erf_entries(data: bytes, base: int = 0):
    sig = data[base:base + 8]
    if sig[:4] not in (b"MOD ", b"ERF ", b"SAV ") or sig[4:8] != b"V1.0":
        raise ValueError(f"not an ERF at {base}: {sig!r}")
    (_lc, _ls, count, _lo, key_off, res_off) = struct.unpack_from("<6I", data, base + 8)
    for i in range(count):
        resref, _rid, rtype, _u = struct.unpack_from("<16sIHH", data, base + key_off + 24 * i)
        off, size = struct.unpack_from("<II", data, base + res_off + 8 * i)
        yield resref.rstrip(b"\0").decode("latin-1").lower(), rtype, base + off, size


def gff_patch(data: bytearray, base: int, size: int, patches: dict[str, tuple[int, int]]) -> dict[str, list]:
    """Patch in place every field whose label is in `patches` (label -> (gff type, value)); report old values."""
    if data[base:base + 4] not in (b"IFO ",) or data[base + 4:base + 8] != b"V3.2":
        raise ValueError(f"not an IFO GFF: {bytes(data[base:base + 8])!r}")
    (s_off, s_cnt, f_off, f_cnt, l_off, l_cnt) = struct.unpack_from("<6I", data, base + 8)
    labels = [data[base + l_off + 16 * i: base + l_off + 16 * i + 16].rstrip(b"\0").decode("latin-1")
              for i in range(l_cnt)]
    done: dict[str, list] = {k: [] for k in patches}
    for i in range(f_cnt):
        at = base + f_off + 12 * i
        ftype, label, _value = struct.unpack_from("<III", data, at)
        name = labels[label]
        if name in patches:
            want_type, value = patches[name]
            if ftype != want_type:
                raise ValueError(f"{name}: field type {ftype}, expected {want_type}")
            old = struct.unpack_from("<I", data, at + 8)[0]
            struct.pack_into("<I", data, at + 8, value)  # BYTE/WORD live inline in the field entry
            done[name].append((i, old))
    return done


def nfo_last_module(folder: Path) -> str:
    data = (folder / "savenfo.res").read_bytes()
    (s_off, s_cnt, f_off, f_cnt, l_off, l_cnt, fd_off, fd_cnt) = struct.unpack_from("<8I", data, 8)
    labels = [data[l_off + 16 * i: l_off + 16 * i + 16].rstrip(b"\0").decode() for i in range(l_cnt)]
    for i in range(f_cnt):
        ftype, label, value = struct.unpack_from("<III", data, f_off + 12 * i)
        if labels[label] == "LASTMODULE":
            if ftype == 11:  # ResRef: length byte + chars
                n = data[fd_off + value]
                return data[fd_off + value + 1: fd_off + value + 1 + n].decode().lower()
            if ftype == 10:  # CExoString: u32 length + chars
                n = struct.unpack_from("<I", data, fd_off + value)[0]
                return data[fd_off + value + 4: fd_off + value + 4 + n].decode().lower()
    raise ValueError("savenfo has no LASTMODULE")


def install_save(copy: Path, source: Path, slot: str, appearance: int, gender: int) -> None:
    saves = copy / "saves"
    saves.mkdir(exist_ok=True)
    target = saves / slot
    if target.exists():
        shutil.rmtree(target)
    shutil.copytree(source, target)
    module = nfo_last_module(target)
    sav = target / "SAVEGAME.sav"
    data = bytearray(sav.read_bytes())
    nested = [(off, size) for name, rtype, off, size in erf_entries(data) if name == module]
    if len(nested) != 1:
        sys.exit(f"{sav}: expected one nested '{module}' archive, found {len(nested)}")
    ifo = [(off, size) for name, rtype, off, size in erf_entries(data, nested[0][0]) if name == "module" and rtype == 2014]
    if len(ifo) != 1:
        sys.exit(f"{sav}: {module} has {len(ifo)} Module.ifo")
    done = gff_patch(data, ifo[0][0], ifo[0][1], {"Appearance_Type": (2, appearance), "Gender": (0, gender)})
    for k, v in done.items():
        if len(v) != 1:
            sys.exit(f"{sav}: {k} found {len(v)} times in {module} Module.ifo (expected the one player)")
    sav.write_bytes(bytes(data))
    print(f"save: {target} (module {module}); Appearance_Type {done['Appearance_Type'][0][1] & 0xffff} -> {appearance}, "
          f"Gender {done['Gender'][0][1] & 0xff} -> {gender}")


def swap_feat(copy: Path, slot: str, old: int | None, new: int | None) -> None:
    """List the player's feats (Module.ifo FeatList, WORD Feat), or replace one value in place (size-preserving)."""
    target = copy / "saves" / slot
    module = nfo_last_module(target)
    sav = target / "SAVEGAME.sav"
    data = bytearray(sav.read_bytes())
    nested = [off for name, rtype, off, size in erf_entries(data) if name == module]
    ifo = [off for name, rtype, off, size in erf_entries(data, nested[0]) if name == "module" and rtype == 2014][0]
    (s_off, s_cnt, f_off, f_cnt, l_off, l_cnt) = struct.unpack_from("<6I", data, ifo + 8)
    labels = [data[ifo + l_off + 16 * i: ifo + l_off + 16 * i + 16].rstrip(b"\0").decode("latin-1") for i in range(l_cnt)]
    feats = []
    for i in range(f_cnt):
        at = ifo + f_off + 12 * i
        ftype, label, value = struct.unpack_from("<III", data, at)
        if labels[label] == "Feat" and ftype == 2:
            feats.append((at, value & 0xFFFF))
    print(f"{sav}: player feats {sorted(v for _, v in feats)}")
    if old is None:
        return
    hits = [at for at, v in feats if v == old]
    if new in [v for _, v in feats]:
        print(f"feat {new} already present")
        return
    if not hits:
        sys.exit(f"feat {old} not in the list")
    for at in hits:  # the list and the level-up record each hold it
        struct.pack_into("<I", data, at + 8, new)
    sav.write_bytes(bytes(data))
    print(f"feat {old} -> {new} ({len(hits)} fields)")


# --------------------------------------------------------------------------------------------------------------- nss
def compile_nss(copy: Path, name: str, nss: Path, compiler: Path, nwscript: Path) -> None:
    override = copy / "Override"
    override.mkdir(exist_ok=True)
    work = copy / "retailcap-nss"
    work.mkdir(exist_ok=True)
    src = work / f"{name}.nss"
    shutil.copyfile(nss, src)
    # The shipped K1 nwscript.nss declares function 767 as `SetAvailableNPCId(INT nNPC, OBJECT_ID oidNPC)`, which the
    # compiler rejects; the working copy spells the types the way every other declaration does.
    text = nwscript.read_text(encoding="latin-1").replace("(INT nNPC, OBJECT_ID oidNPC)", "(int nNPC, object oidNPC)")
    (work / "nwscript.nss").write_bytes(text.encode("latin-1"))
    out = override / f"{name}.ncs"
    cmd = [str(compiler), "-c", "-i", str(work), str(src), str(out)]
    r = subprocess.run(cmd, capture_output=True, text=True, cwd=work)
    print(r.stdout.strip())
    if r.returncode != 0 or not out.is_file():
        print(r.stderr.strip())
        sys.exit(f"compile failed: {' '.join(cmd)}")
    print(f"nss: {out} ({out.stat().st_size} bytes)")


def main() -> None:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("ini")
    a.add_argument("copy", type=Path)
    a = sub.add_parser("save")
    a.add_argument("copy", type=Path)
    a.add_argument("source", type=Path)
    a.add_argument("--slot", default="000010 - RETAILCAP")
    a.add_argument("--appearance", type=int, default=92)
    a.add_argument("--gender", type=int, default=1)
    a = sub.add_parser("feat")
    a.add_argument("copy", type=Path)
    a.add_argument("--slot", default="000010 - RETAILCAP")
    a.add_argument("--swap", help="old:new feat ids, e.g. 42:43 (heavy weapons -> lightsaber proficiency)")
    a = sub.add_parser("nss")
    a.add_argument("copy", type=Path)
    a.add_argument("name")
    a.add_argument("nss", type=Path)
    a.add_argument("--compiler", type=Path, required=True)
    a.add_argument("--nwscript", type=Path, required=True)
    args = ap.parse_args()
    refuse_steam(args.copy)
    if args.cmd == "ini":
        set_ini(args.copy)
    elif args.cmd == "feat":
        o, n = (map(int, args.swap.split(":")) if args.swap else (None, None))
        swap_feat(args.copy, args.slot, o, n)
    elif args.cmd == "save":
        install_save(args.copy, args.source, args.slot, args.appearance, args.gender)
    else:
        compile_nss(args.copy, args.name, args.nss, args.compiler, args.nwscript)


if __name__ == "__main__":
    main()
