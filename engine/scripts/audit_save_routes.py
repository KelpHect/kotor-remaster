"""Find K1 route checks in a single series of numbered original saves.

A pair of slots is evidence of two states. It may skip intermediate areas,
come from a reload, or reflect different choices. Never apply the delta.
"""
import argparse
import csv
from functools import lru_cache
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tools/resources")]
from kotor_vfs import Vfs
from viewer.gffx import gff_from_bytes


def rows(gff, label):
    for field in gff.fields_of(0):
        if field.label == label:
            for index in gff.list_of(field)[1]:
                yield gff.as_dict(index)


def variables(slot):
    # Same layout as SaveGame.cpp readGlobals. Strings and locations are out of scope.
    path = next((p for p in slot.iterdir() if p.name.lower() == "globalvars.res"), None)
    if path is None:
        raise ValueError(f"{slot} lacks GLOBALVARS.res")
    gff = gff_from_bytes(path.read_bytes())
    data = gff.as_dict(0)
    numbers = memoryview(data["ValNumber"]).cast("b")
    bits = data["ValBoolean"]
    values = {}
    for i, row in enumerate(rows(gff, "CatNumber")):
        values[row["Name"]] = numbers[i]
    for i, row in enumerate(rows(gff, "CatBoolean")):
        values[row["Name"]] = (bits[i // 8] >> (7 - i % 8)) & 1
    return values


@lru_cache(maxsize=None)
def exits(install, module):
    vfs = Vfs(install, active_module=module, include_texture_packs=False)
    info = gff_from_bytes(vfs.resolve("module", 2014).read_payload())
    links = []
    for area in rows(info, "Mod_Area_list"):
        git = gff_from_bytes(vfs.resolve(area["Area_Name"], 2023).read_payload())
        for label in ("Door List", "TriggerList"):
            for obj in rows(git, label):
                dest = obj.get("LinkedToModule", "").lower()
                if dest and obj.get("LinkedToFlags"):
                    links.append((dest, obj["TemplateResRef"]))
    return links


def checkpoints(series, first, last):
    found = {}
    for path in series.rglob("*"):
        if path.name.lower() != "savenfo.res":
            continue
        slot = path.parent
        prefix = slot.name[:6]
        if len(prefix) != 6 or not prefix.isdigit() or not first <= int(prefix) <= last:
            continue
        number = int(prefix)
        if number in found:
            raise ValueError(f"duplicate slot {number} in {series}, choose one series")
        info = gff_from_bytes(path.read_bytes()).as_dict(0)
        found[number] = (slot, info["LASTMODULE"].lower(), info["TIMEPLAYED"])
    if len(found) < 2:
        raise ValueError(f"need at least two numbered saves in {series} within range")
    return sorted(found.items())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", type=Path)
    parser.add_argument("--first", type=int, default=0)
    parser.add_argument("--last", type=int, default=999999)
    parser.add_argument("--all", action="store_true", help="include same-module pairs")
    parser.add_argument("--install", type=Path, help="check static door and trigger links in K1")
    args = parser.parse_args()
    slots = checkpoints(args.series, args.first, args.last)
    out = csv.writer(sys.stdout, delimiter="\t", lineterminator="\n")
    out.writerow(("before", "after", "source", "destination", "slot_gap", "time_reversed",
                  "matching_static_templates", "number_or_boolean_changes"))
    for (a, (src, m, start)), (b, (dst, n, end)) in zip(slots, slots[1:]):
        if not args.all and m == n:
            continue
        links = "unchecked"
        if args.install:
            links = ",".join(name for dest, name in exits(args.install, m) if dest == n) or "-"
        old, new = variables(src), variables(dst)
        changes = [f"{k}={old.get(k, '?')}->{new.get(k, '?')}"
                   for k in sorted(old.keys() | new.keys()) if old.get(k) != new.get(k)]
        out.writerow((a, b, m, n, b - a - 1, int(end < start), links, ",".join(changes)))


if __name__ == "__main__":
    main()
