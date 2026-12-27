#!/usr/bin/env python3
"""Convert the events of a live hook (events.jsonl) into recordings for engine/tests/fixtures/retail_traces.

    python tools/harness/semantic_from_events.py --events <run>/events.jsonl --out <name>-semantic.jsonl [--save <name>]
    python tools/harness/semantic_from_events.py --events <run>/events.jsonl --out-dir <folder> [--save <name>]

The second form writes a file for every module of a session that went through many. `--save` names the saved game that
the session began with.

Each line is JSON. `ms` is when the hook saw something, in milliseconds since its first event. The kinds are

- `header`: `modules` in the order in which they opened, `save`, and `before`: the modules that the session went through
  before these, each with the milliseconds that it stayed there. `absent` means that the player came into none of these but
  the first: the session went on before the original had loaded what the player sees.
- `kotor.action`: a call of an action (0x0052c0d0) that the runs below name by its number, counted from 0. Each is there only
  once. `at` is the position in the code, `args` what it took from the stack, the first argument first, `answer` what it left
  there. A vector is three numbers, last to first, a piece of a script is missing, an object is `{"object": number}`, and
  effects, events, places and talents are null.
- `kotor.module`: the runs after it are of this `module`, which the hook has watched until `end`.
- `kotor.run`: some code ran (0x005d2bd0) and called these `calls` in the order in which they were over. `object` is the number
  of the object that ran it. Without one it is a piece of a script that was put off, and not a script that was started by its name
  (0x005d45d0). `length` is the size of the code in bytes; the hook tells only the first 400 of a session. `cut` means that
  nobody knows how it went on: the hook tells no more than 12,000 actions. Runs that called nothing are left out.

Strings that could be texts of the game are left out: `{"text": length}`.
"""
from __future__ import annotations

import argparse
import json
import re
import struct
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CURRENT_RE = re.compile(r"currentgame[\\/]([A-Za-z0-9_]+)\.(?:rim|sav|mod|nwm)$", re.I)
SIGNATURE_RE = re.compile(r"^        (\d+) (?:\d+ )?\w+\([^()]*\)(?: -> (\w+))?;$", re.M)
ACTION_LIMIT = 12_000
FIRST_PLAYER = 0x7FFFFFF0
NAME_RE = re.compile(r"[\w#.\-]{0,40}\Z")


def answer_sizes() -> dict[int, int]:
    """How many cells each action of the first game leaves on the stack."""
    source = (REPO / "crates" / "ke-script" / "src" / "action.rs").read_text(encoding="utf-8")
    source = source[:source.index("\n    k2 {")]
    sizes = {"": 0, "Vector": 3}
    return {int(number): sizes.get(result, 1) for number, result in SIGNATURE_RE.findall(source)}


def cell(raw: dict):
    kind, value = raw["t"], raw["v"]
    if kind == 3:
        return value
    if kind == 4:
        number = struct.unpack("<f", struct.pack("<i", value))[0]
        return next(short for digits in range(1, 10)
                    if struct.pack("<f", short := float(f"{number:.{digits}g}")) == struct.pack("<f", number))
    if kind == 5:
        text = raw.get("s")
        if text is None:
            return None
        return text if NAME_RE.match(text) else {"text": len(text)}
    return {"object": value & 0xFFFFFFFF} if kind == 6 else None


def row(event: dict, sizes: dict[int, int]) -> tuple[str, dict] | None:
    """What an event says about scripts, if it says anything."""
    kind = event["f"]
    if kind == "run_command":
        return "command", {"command": event["cmd"], "object": event["a2"] & 0xFFFFFFFF}
    if kind == "vm_exec":
        return "exec", {"length": event["len"]}
    if kind == "vm_action":
        answers = sizes[event["id"]]
        taken = min(event["sp"] - event["sp_after"] + answers, len(event["stack"]))
        before, after = event["stack"], event["ret_cells"]
        return "action", {
            "action": event["id"],
            "at": event["ip"],
            "args": [cell(raw) for raw in reversed(before[len(before) - taken:])],
            "answer": [cell(raw) for raw in reversed(after[len(after) - answers:])],
        }
    if kind in ("vm_exec_exit", "run_command_exit"):
        return "end", {"of": "exec" if kind == "vm_exec_exit" else "command"}
    return None


def convert(events: Path) -> dict[str, list[dict]]:
    """The events of each module that a session went through, in their order. Those of actions, and `limit` after the last one."""
    sizes, parts, module = answer_sizes(), {}, None
    first, actions = None, 0
    with events.open(encoding="utf-8") as source:
        for line in source:
            event = json.loads(line)
            opened = CURRENT_RE.search(event.get("path") or "")
            lines = []
            if opened and event.get("ok") and opened.group(1).lower() != module:
                module = opened.group(1).lower()
                parts.setdefault(module, [])
                lines.append(("module", {"module": module}))
                if actions >= ACTION_LIMIT:
                    lines.append(("limit", {}))
            if module and (told := row(event, sizes)):
                lines.append(told)
            if event["f"] == "vm_action":
                actions += 1
                if actions == ACTION_LIMIT:
                    lines.append(("limit", {}))
            for kind, payload in lines:
                first = first if first is not None else event["t"]
                parts[module].append({"kind": f"kotor.{kind}", "ms": event["t"] - first, "payload": payload})
    return parts


def runs_of(rows: list[dict]) -> list[dict]:
    """Puts the events of modules together to runs: a line for each module and each run in it, in the order of their ends."""
    lines, module, waiting = [], None, []

    def finish(run: dict, cut: bool = False) -> None:
        if run["calls"]:
            line = {name: run[name] for name in ("object", "length") if run[name] is not None}
            line |= {"cut": True} if cut else {}
            lines.append({"kind": "kotor.run", "ms": run["ms"], **line, "calls": run["calls"]})

    def cut_all() -> None:
        for one in waiting:
            if "calls" in one:
                finish(one, cut=True)
        waiting.clear()

    for row in rows:
        kind, payload = row["kind"].removeprefix("kotor."), row["payload"]
        if kind == "limit":
            break
        if kind == "module":
            cut_all()
            module = {"kind": row["kind"], "ms": row["ms"], "module": payload["module"], "end": row["ms"]}
            lines.append(module)
            continue
        module["end"] = row["ms"]
        is_running = bool(waiting) and "calls" in waiting[-1]
        # The hook tells of the first runs only when they begin; later ones show by their first action.
        if kind == "exec" or (kind == "action" and not is_running):
            starter = waiting[-1]["name_of"] if waiting and not is_running else None
            waiting.append({"ms": row["ms"], "object": starter, "length": payload.get("length"), "calls": []})
        if kind == "command":
            waiting.append({"name_of": payload["object"]})
        elif kind == "action":
            waiting[-1]["calls"].append(payload)
        elif kind == "end" and waiting:
            if payload["of"] == "command":
                assert "name_of" in waiting.pop(), f"a run without an end at {row['ms']} ms"
            # Without a run it is the end of a script that has called nothing, since the hook has stopped to tell of beginnings.
            elif "calls" in waiting[-1]:
                finish(waiting.pop())
    cut_all()
    return lines


def write(out: Path, save: str | None, modules: list[str], rows: list[dict], before: list[list] | None = None,
          absent: bool = False) -> int:
    payload = {"schema": "kotor.retail-semantic/3", "modules": modules}
    payload |= {name: value for name, value in (("save", save), ("before", before), ("absent", absent)) if value}
    lines, calls = runs_of(rows), {}
    for line in lines:
        if line["kind"] == "kotor.run":
            told = [json.dumps(call, separators=(",", ":")) for call in line["calls"]]
            line["calls"] = [calls.setdefault(call, len(calls)) for call in told]
    with out.open("w", encoding="utf-8", newline="\n") as target:
        target.write(json.dumps({"kind": "header", "payload": payload}, separators=(",", ":")) + "\n")
        for call in calls:
            target.write(f'{{"kind":"kotor.action","payload":{call}}}\n')
        for line in lines:
            target.write(json.dumps(line, separators=(",", ":")) + "\n")
    return len(lines)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--events", required=True, type=Path)
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("--out", type=Path)
    target.add_argument("--out-dir", type=Path)
    parser.add_argument("--save")
    args = parser.parse_args(argv)
    parts = convert(args.events)
    if args.out:
        rows = [row for part in parts.values() for row in part]
        written = {args.out.name: write(args.out, args.save, list(parts), rows)}
    else:
        args.out_dir.mkdir(parents=True, exist_ok=True)
        written, before, opened = {}, [], [rows[0]["ms"] for rows in parts.values()]
        # Characters of the player have the last numbers of all, and their scripts run before they arrive.
        is_there = [any(row["payload"].get("object", 0) >= FIRST_PLAYER for row in rows) for rows in parts.values()]
        absent = not any(is_there[1:])
        assert absent or all(is_there), "the player came into some of the modules only"
        for (module, rows), start, end in zip(parts.items(), opened, [*opened[1:], opened[-1]]):
            written[module] = write(args.out_dir / f"{module}-semantic.jsonl", args.save, [module], rows, before, absent and bool(before))
            before = [*before, [module, end - start]]
    print(json.dumps(written))
    return 0 if any(written.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
