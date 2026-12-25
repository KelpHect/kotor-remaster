#!/usr/bin/env python3
"""Every key=value a walk step carries must be an option the walk driver parses.

WalkDriver::isOptionKey (src/app/WalkTools.cpp) lists the keys; a key missing there stays a positional word, so
an unlisted `fight kills=3` requires one kill and `fight heal=50` never heals, without any message. This check reads the key
list from the source and fails on any key=value word in tests/walk/*.walk (steps other than the dialogue policies and
`expect`, whose words have their own grammar) that is not in it, and on a documented key missing from STEPS.md.
"""
import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parent.parent
source = (root / "src" / "app" / "WalkTools.cpp").read_text(encoding="utf-8")
match = re.search(r"bool isOptionKey\(const std::string& key\)\s*\{(.*?)\n\}", source, re.S)
if not match:
    print("check_walk_options: isOptionKey not found")
    sys.exit(2)
keys = set(re.findall(r'key == "(\w+)"', match.group(1)))
if not {"timeout", "range", "kills", "heal", "below", "count", "targets"} <= keys:
    print("check_walk_options: isOptionKey lost a key:", sorted(keys))
    sys.exit(1)

# Words with their own grammar: dialogue policies (hint a:b=c, hintfile=), expect lines, free text.
skip_verbs = {"dialogue", "autodialogue", "expect", "note", "script", "key", "hold", "wait", "waitfor", "shotas"}
bad = []
for path in sorted((root / "tests" / "walk").glob("*.walk")):
    for number, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.split("#", 1)[0].strip()
        words = line.split()
        # The creature assertions use the same option parser as fight. An
        # unrecognized count= would silently allow a missing guard.
        creature_check = words[:2] in (["expect", "dead"], ["expect", "alive"])
        if not words or (words[0] in skip_verbs and not creature_check):
            continue
        for word in words[3 if creature_check else 1:]:
            if "=" in word:
                key = word.split("=", 1)[0]
                if key not in keys:
                    bad.append(f"{path.name}:{number}: {word}")
if bad:
    print("check_walk_options: key=value words the walk driver does not parse as options:")
    for item in bad:
        print("  ", item)
    sys.exit(1)

docs = (root / "tests" / "walk" / "STEPS.md").read_text(encoding="utf-8")
missing = sorted(key for key in keys if f"{key}=" not in docs and key != "nth")
if missing:
    print("check_walk_options: option keys not documented in STEPS.md:", missing)
    sys.exit(1)
print("check_walk_options: ok keys=", ",".join(sorted(keys)))
