"""Verify the K1 lookup inventory against the installed VFS and map each call site.

The inventory is the input, not a list of allowed failures. Pass the engine's
dialogue-corpus log to check that no reference has been added or lost.
"""

import argparse
import csv
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIELDS = ("module", "dialogue", "script", "other_archive", "source", "field", "target",
          "source_reachability", "target_reachability", "on_lookup_failure")


def sites(g, missing):
    """Return (source, field, target, resref) records using zero-based DLG indexes."""
    def children(index, label):
        for field in g.fields_of(index):
            if field.label == label:
                return g.list_of(field)[1]
        return []

    def links(index, source, label, prefix):
        for ordinal, link in enumerate(children(index, label)):
            row = g.as_dict(link)
            name = row.get("Active", "").lower()
            # K1 005a3b16 can retain a failed reply for display. Do not silently
            # apply the default hidden-reply assumption to other installations.
            if label == "RepliesList" and name in missing and row.get("DisplayInactive", 0):
                raise ValueError(f"{source}.{label}[{ordinal}]: DisplayInactive set for {name}")
            yield source, f"{label}[{ordinal}].Active", prefix + str(row["Index"]), name

    root = g.as_dict(0)
    for label in ("EndConversation", "EndConverAbort"):
        yield "end", label, "", root.get(label, "").lower()
    yield from links(0, "start", "StartingList", "E")
    for kind, prefix, label, dest in (("EntryList", "E", "RepliesList", "R"),
                                      ("ReplyList", "R", "EntriesList", "E")):
        for number, index in enumerate(children(0, kind)):
            source = prefix + str(number)
            yield source, "Script", "", g.as_dict(index).get("Script", "").lower()
            yield from links(index, source, label, dest)


def reachable(records, blocked):
    """Upper bound only. Ignore speaker, order and the results of available conditions."""
    edges = defaultdict(list)
    for source, _, target, name in records:
        if target and name not in blocked:
            edges[source].append(target)
    seen = {"start"}
    pending = ["start"]
    while pending:
        for node in edges[pending.pop()]:
            if node not in seen:
                seen.add(node)
                pending.append(node)
    return seen


def classify(records, missing):
    all_nodes = reachable(records, set())
    possible = reachable(records, missing)
    rows = []
    for source, field, target, name in records:
        if name not in missing:
            continue
        if source == "end":
            reach = "end_hook"
        elif source not in all_nodes:
            reach = "unlinked"
        elif source not in possible:
            reach = "behind_missing_condition"
        else:
            reach = "possible"
        target_reach = ""
        if target:
            target_reach = ("alternate_path" if target in possible else
                            "blocked" if target in all_nodes else "unlinked")
        rows.append((name, source, field, target, reach, target_reach, "false" if target else "no_action"))
    outgoing = {src for src, _, target, name in records if target and name not in missing}
    terminal = {src for src, _, target, _ in records if target and src in possible} - outgoing
    return rows, all_nodes - possible, terminal


def inventory(path, log):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        rows = list(csv.reader(stream, delimiter="\t"))[1:]
    refs = {(m, d, n): owner for m, d, n, owner in rows}
    if not refs or len(refs) != len(rows):
        raise ValueError("empty or duplicate lookup inventory")
    if log:
        pattern = r"dialogue lookup: module=(\S+) dlg=(\S+) missing=(\S+) archive=(\S+)"
        found = re.findall(pattern, log.read_text(encoding="utf-8", errors="replace"))
        expected = [(*key, owner) for key, owner in refs.items()]
        if Counter(found) != Counter(expected):
            raise ValueError(f"lookup inventory drift: added {Counter(found) - Counter(expected)}, "
                             f"removed {Counter(expected) - Counter(found)}")
    return refs


def check_behavior(log, rows):
    results = re.findall(r"dialogue fallback: conditions=(\d+) actions=(\d+) passed=(\d+)",
                         log.read_text(encoding="utf-8", errors="replace"))
    conditions = sum(row[-1] == "false" for row in rows)
    expected = (conditions, len(rows) - conditions, len(rows))
    if len(results) != 1 or tuple(map(int, results[0])) != expected:
        raise ValueError(f"expected conditions, actions, passed {expected}, found {results}")


def audit(install, refs):
    previous = sys.path.copy()
    try:
        sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "tools/resources")]
        from kotor_vfs import Vfs
        from viewer.gffx import gff_from_bytes
    finally:
        sys.path[:] = previous

    by_module = defaultdict(lambda: defaultdict(set))
    for module, dialogue, name in refs:
        by_module[module][dialogue].add(name)
    rows = []
    blocked_nodes = 0
    for module, dialogues in sorted(by_module.items()):
        vfs = Vfs(install, active_module=module, include_texture_packs=False)
        for dialogue, expected in sorted(dialogues.items()):
            raw = vfs.resolve(dialogue, 2029).read_payload()
            if not raw:
                raise ValueError(f"{module}/{dialogue}: missing DLG")
            records = list(sites(gff_from_bytes(raw), expected))
            names = {name for _, _, _, name in records if name}
            missing = {name for name in names if not vfs.resolve(name, 2010).winner}
            if missing != expected:
                raise ValueError(f"{module}/{dialogue}: different missing names {sorted(missing ^ expected)}")
            classified, blocked, terminal = classify(records, missing)
            blocked_nodes += len(blocked)
            print(f"{module}/{dialogue}: sites={len(classified)} blocked_nodes={len(blocked)} "
                  f"lost_all_links={','.join(sorted(terminal)) or '-'}")
            for name, *site in classified:
                rows.append((module, dialogue, name, refs[module, dialogue, name], *site))
    # Check candidates in a separate mount. A match never changes the active area.
    for owner in sorted(set(refs.values()) - {"-"}):
        vfs = Vfs(install, active_module=owner, include_texture_packs=False)
        for (_, _, name), candidate in refs.items():
            if candidate == owner:
                data = vfs.resolve(name, 2010).read_payload()
                if not data or not data.startswith(b"NCS V1.0"):
                    raise ValueError(f"{owner}/{name}: missing or invalid sibling NCS")
    return sorted(rows), blocked_nodes


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install", type=Path, required=True)
    parser.add_argument("--inventory", type=Path, default=ROOT / "docs/K1_DIALOGUE_LOOKUPS.tsv")
    parser.add_argument("--log", type=Path)
    outputs = parser.add_mutually_exclusive_group(required=True)
    outputs.add_argument("--out", type=Path, help="write the current call sites")
    outputs.add_argument("--check", type=Path, help="compare against a saved call-site table")
    args = parser.parse_args()
    refs = inventory(args.inventory, args.log)
    rows, blocked_nodes = audit(args.install, refs)
    if args.log:
        check_behavior(args.log, rows)
    if args.check:
        with args.check.open(encoding="utf-8-sig", newline="") as stream:
            saved = list(map(tuple, csv.reader(stream, delimiter="\t")))
        if saved != [FIELDS, *rows]:
            raise ValueError(f"dialogue sites differ from {args.check}")
    else:
        with args.out.open("w", encoding="utf-8", newline="") as stream:
            table = csv.writer(stream, delimiter="\t", lineterminator="\n")
            table.writerow(FIELDS)
            table.writerows(rows)
    print(f"{len(refs)} references, {len(rows)} sites, {blocked_nodes} nodes behind missing conditions")
    print(Counter(row[-3:] for row in rows))


if __name__ == "__main__":
    main()
