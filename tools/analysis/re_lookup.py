#!/usr/bin/env python3
"""Print recovered semantics for a script action or function of the user-owned binaries.

Reads only the git-ignored local exports under artifacts/ (from a git worktree: those of the main
checkout); nothing it prints may be committed (see tools/README.md). Use the output to cite
behaviour, not to copy code.

    re_lookup.py action SetLocked               # handler pseudocode by action name
    re_lookup.py action 509                     # ... or by action id
    re_lookup.py fn 00544390                    # pseudocode by entry address
    re_lookup.py fn CSWSModule::LoadModuleStart # ... or by exact name
    re_lookup.py find StartNewModule            # names matching a regex
    re_lookup.py twin 00544390                  # the same function in the other game, and how sure that is

--game k2 looks in KOTOR 2 instead of KOTOR 1. Its addresses, names and actions are its own:
    re_lookup.py --game k2 action GetInfluence
    re_lookup.py --game k2 find 'CSWSDialog::'

Unnamed K1 functions take candidate names from artifacts/analysis/names/candidate_names.tsv
when present (public symbol tables). K2 functions have the names of their K1 twins, from
artifacts/analysis/names/k2_names.tsv (written by k2_match.py). A trailing '?' means not high
confidence. Names are leads: confirm behaviour in the pseudocode before citing them.
"""
from __future__ import annotations

import argparse
import csv
import json
import re
import sys
from pathlib import Path


def artifacts() -> Path:
    """artifacts/ is not in git, so a worktree uses the one of the checkout it belongs to."""
    root = Path(__file__).resolve().parents[2]
    pointer = root / ".git"
    if pointer.is_file():
        root = Path(pointer.read_text(encoding="utf-8").removeprefix("gitdir:").strip()).parents[2]
    return root / "artifacts"


ARTIFACTS = artifacts()
NAMES = ARTIFACTS / "analysis" / "names"
GAMES = {
    "k1": {
        "actions": ARTIFACTS / "action_table.json",
        "inventory": ARTIFACTS / "lanes" / "engine-semantics" / "export-v4" / "functions-v4.jsonl",
        "names": NAMES / "candidate_names.tsv",
        "pseudocode": (
            ARTIFACTS / "ghidra" / "functions-full.jsonl",
            ARTIFACTS / "analysis" / "ghidra-handlers" / "new_functions.jsonl",
            ARTIFACTS / "analysis" / "ghidra-handlers" / "copy_functions.jsonl",
        ),
    },
    "k2": {
        "actions": ARTIFACTS / "analysis" / "k2" / "action_table.json",
        "inventory": ARTIFACTS / "analysis" / "k2" / "functions-full.jsonl",
        "names": NAMES / "k2_names.tsv",
        "pseudocode": (ARTIFACTS / "analysis" / "k2" / "functions-full.jsonl",),
    },
}


def address(text: str) -> str:
    return text.lower().removeprefix("fun_").removeprefix("0x").zfill(8)


def table(path: Path) -> list[dict]:
    if not path.exists():
        return []
    with path.open(encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t", quoting=csv.QUOTE_NONE))


def certain(row: dict) -> bool:
    return row["confidence"] == "high" and row.get("k1_name_confidence") in (None, "", "high")


def names(game: dict) -> dict[str, str]:
    labels = {}
    entry_and_name = re.compile(r'"entry": ?"([0-9A-Fa-f]{8})", ?"name": ?"((?:[^"\\\\]|\\\\.)*)"')
    with game["inventory"].open(encoding="utf-8") as handle:
        for line in handle:
            if found := entry_and_name.search(line):
                labels[found.group(1).lower()] = found.group(2)
    for row in table(game["names"]):
        entry = address(row["address"])
        if row["name"] and (labels.get(entry, "FUN_").startswith("FUN_") or game is GAMES["k2"]):
            labels[entry] = row["name"] if certain(row) else row["name"] + "?"
    return labels


def pseudocode(game: dict, entry: str) -> str | None:
    for source in game["pseudocode"]:
        if not source.exists():
            continue
        with source.open(encoding="utf-8") as handle:
            for line in handle:
                if entry in line[:40].lower():
                    row = json.loads(line)
                    if row.get("entry", "").lower() == entry and row.get("pseudocode"):
                        return row["pseudocode"].replace("\r\n", "\n")
    return None


def resolve_action(game: dict, key: str) -> dict:
    for action in json.loads(game["actions"].read_text(encoding="utf-8"))["actions"]:
        if str(action.get("id")) == key or str(action.get("name", "")).lower() == key.lower():
            return action
    raise SystemExit(f"no such action: {key}")


def resolve_function(labels: dict[str, str], key: str) -> str:
    if re.fullmatch(r"(fun_|0x)?[0-9a-f]{6,8}", key, re.IGNORECASE):
        return address(key)
    found = [entry for entry, name in labels.items() if name.rstrip("?").lower() == key.lower()]
    if len(found) != 1:
        raise SystemExit(f"{len(found)} functions are named {key}: {' '.join(found)}")
    return found[0]


def print_twin(game: str, labels: dict[str, str], entry: str) -> int:
    ours, theirs = ("k1_address", "address") if game == "k1" else ("address", "k1_address")
    for row in table(GAMES["k2"]["names"]):
        if row[ours] and address(row[ours]) == entry:
            other = address(row[theirs]) if row[theirs] else "none"
            print(f"{entry} {labels.get(entry, '?')} -> {other} ({row['confidence']}: {row['how_matched']})")
            return 0
    print(f"{entry} {labels.get(entry, '?')} -> no twin known", file=sys.stderr)
    return 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--game", choices=GAMES, default="k1")
    parser.add_argument("mode", choices=("action", "fn", "find", "twin"))
    parser.add_argument("key")
    args = parser.parse_args()
    game = GAMES[args.game]
    labels = names(game)
    if args.mode == "find":
        pattern = re.compile(args.key, re.IGNORECASE)
        for entry, name in labels.items():
            if pattern.search(name):
                print(entry, name)
        return 0
    if args.mode == "action":
        action = resolve_action(game, args.key)
        print(f"// action {action['id']} {action['name']}({action.get('args', '')})")
        entry = str(action.get("handler", ""))[-8:].lower()
    else:
        entry = resolve_function(labels, args.key)
    if args.mode == "twin":
        return print_twin(args.game, labels, entry)
    print(f"// entry {entry} name {labels.get(entry, '?')}")
    code = pseudocode(game, entry)
    if code is None:
        print("// no pseudocode in the local exports", file=sys.stderr)
        return 1
    print(re.sub(r"FUN_([0-9a-fA-F]{8})",
                 lambda m: labels.get(m.group(1).lower(), m.group(0)), code))
    return 0


if __name__ == "__main__":
    sys.exit(main())
