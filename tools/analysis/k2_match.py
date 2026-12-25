#!/usr/bin/env python3
"""Find the KOTOR 2 twin of every KOTOR 1 function and give it the K1 name.

KOTOR 2 was built from the KOTOR 1 sources with a newer compiler, so most functions exist in both
programs at another address. This tool compares exports of both and writes, for every pair it is
sure of, the K2 address, the K1 name, a confidence and what the pair was matched and checked by.
Everything it reads and writes is derived from the user's own executables and stays under artifacts/.

How to run it again, for these builds or others:

 1. Export both programs from their analysed Ghidra projects (work on copies):
      analyzeHeadless <folder> <project> -process swkotor2.exe -noanalysis -readOnly \
        -scriptPath tools/ghidra -postScript ExportForMatching.java <k2.features> <k2.pseudocode> 8
    and the same for swkotor.exe.
 2. Build K2's action table: extract_actions.py --game k2 --game-dir <install>.
 3. k2_match.py --k1-exe swkotor.exe --k1-features <file> --k1-pseudocode <file> \
        --k2-exe swkotor2.exe --k2-features <file> --k2-pseudocode <file> \
        --k1-names artifacts/analysis/names/candidate_names.tsv --actions artifacts/analysis/k2/action_table.json \
        --pairs artifacts/analysis/k2/pairs.tsv --out artifacts/analysis/names/k2_names.tsv
    --manual adds a table of names that were found by reading, --library the C library's (see --help).
    Three to six minutes and 6 GB. Needs numpy, scipy and pefile. With an existing --pairs file it only
    names again, in seconds; delete that file to match again.
 4. Put the names into a copy of the K2 project with tools/ghidra/ApplyNames.java and adopt it in
    hydralysis (prepare action=adopt target=kotor2), so that decompiled code shows them. --map writes
    the names for ghidra_query action=address_map, which makes address=name:<name> work.

What it compares, each weighted by how rare it is in the two programs:
  text    strings, floating point constants, imported functions and virtual call slots
  number  other constants and field offsets
  code    the decompiler's structural features (BSim), which survive a change of compiler
  calls   callers, callees and globals that are matched already, and their order in a matched pair
  vtable  the same slot of a matched virtual table; K2 has class names (RTTI) for its tables
  place   functions of one source file lie together in both programs
A pair must be each other's best candidate by a margin. Matching goes in rounds, because every pair
makes its neighbours easier; a pair counts when the last three rounds agree on it.

The first signal that finds a pair and the ones that confirm it are independent: "high" needs two
strong ones besides the code itself, "medium" one, "low" has only weak ones. --check reports how the
result does against pairs that share strings no other function has, with strings switched off.
"""
from __future__ import annotations

import argparse
import collections
import csv
import difflib
import hashlib
import json
import math
import re
import struct
import sys
import typing
from pathlib import Path

import numpy as np
import pefile
import scipy.sparse as sparse

TRIVIAL_NUMBERS = set(range(9)) | {12, 16, 20, 24, 0xFFFFFFFF}
WEIGHTS = {"text": 1.0, "number": 0.7, "field": 0.2, "code": 0.35}
THRESHOLDS = (0.5, 0.45, 0.42, 0.4, 0.36, 0.33, 0.3, 0.27, 0.24, 0.22, 0.2, 0.18, 0.18)
LATE_THRESHOLDS = (0.2, 0.18, 0.16, 0.14, 0.13, 0.12)


class Image:
    """Bytes of an executable by virtual address."""

    def __init__(self, path: Path):
        pe = pefile.PE(str(path), fast_load=True)
        pe.parse_data_directories([pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_IMPORT"]])
        base = pe.OPTIONAL_HEADER.ImageBase
        self.base = base
        self.sha256 = hashlib.sha256(path.read_bytes()).hexdigest()
        self.sections = [(s.Name.rstrip(b"\0").decode(), base + s.VirtualAddress,
                          s.get_data()[:s.Misc_VirtualSize].ljust(s.Misc_VirtualSize, b"\0")) for s in pe.sections]
        self.imports = {entry.address: entry.name.decode() if entry.name else f"{library.dll.decode()}#{entry.ordinal}"
                        for library in pe.DIRECTORY_ENTRY_IMPORT for entry in library.imports}

    def section(self, address: int) -> tuple[str, int, bytes] | None:
        for name, start, data in self.sections:
            if start <= address < start + len(data):
                return name, start, data
        return None

    def read(self, address: int, count: int) -> bytes:
        found = self.section(address)
        return b"" if found is None else found[2][address - found[1]:address - found[1] + count]

    def u32(self, address: int) -> int:
        raw = self.read(address, 4)
        return struct.unpack("<I", raw)[0] if len(raw) == 4 else 0

    def is_code(self, address: int) -> bool:
        found = self.section(address)
        return found is not None and found[0] == ".text"

    def is_data(self, address: int) -> bool:
        found = self.section(address)
        return found is not None and found[0] in (".rdata", ".data")

    def is_constant(self, address: int) -> bool:
        found = self.section(address)
        return found is not None and found[0] == ".rdata"

    def text(self, address: int, least: int) -> str | None:
        raw = self.read(address, 4096)
        end = raw.find(b"\0")
        if end < least or any(c not in (9, 10, 13) and not 32 <= c < 127 for c in raw[:end]):
            return None
        return raw[:end].decode("ascii")

    def rtti_tables(self) -> dict[int, tuple[str, int]]:
        """Address of every virtual table with a complete object locator: class name, offset in the object."""
        found = {}
        for name, start, data in self.sections:
            if name != ".rdata":
                continue
            words = np.frombuffer(data[:len(data) & ~3], "<u4")
            for i in np.nonzero((words >= start) & (words < start + len(data) - 20))[0]:
                locator = int(words[i]) - start
                if locator & 3:
                    continue
                signature, offset, _, descriptor, hierarchy = struct.unpack_from("<5I", data, locator)
                if signature or offset > 0x10000 or not self.is_data(descriptor) or not self.is_constant(hierarchy):
                    continue
                mangled = self.read(descriptor + 8, 256).split(b"\0")[0].decode("latin1")
                table = start + 4 * (int(i) + 1)
                if mangled.startswith(".?A") and self.is_code(self.u32(table)):
                    found[table] = (class_name(mangled), offset)
        return found

    def rtti_bases(self, table: int) -> list[str]:
        """The class of a virtual table and all its bases, nearest first."""
        hierarchy = self.u32(self.u32(table - 4) + 16)
        count, array = self.u32(hierarchy + 8), self.u32(hierarchy + 12)
        bases = []
        for i in range(min(count, 64)):
            descriptor = self.u32(self.u32(array + 4 * i))
            bases.append(class_name(self.read(descriptor + 8, 256).split(b"\0")[0].decode("latin1")))
        return bases


def class_name(mangled: str) -> str:
    body = re.sub(r"^\.\?A[VUW]\d?", "", mangled)
    if body.startswith("?"):
        return body.removesuffix("@@")
    return "::".join(reversed([part for part in body.split("@") if part]))


class Program:
    """The functions of one program as sequences of (kind, value): calls, strings, numbers, fields, globals."""

    def __init__(self, exe: Path, features: Path, pseudocode: Path):
        self.image = Image(exe)
        with features.open(encoding="utf-8") as handle:
            rows = [json.loads(line) for line in handle]
        self.rows = sorted((r for r in rows if not r["name"].startswith(("Unwind@", "Catch"))), key=lambda r: r["ea"])
        self.addresses = [r["ea"] for r in self.rows]
        self.index = {address: i for i, address in enumerate(self.addresses)}
        self.count = len(self.rows)
        self.thunks = {r["ea"]: r["refs"][0][1] for r in self.rows if r["n"] == 1 and r["refs"][:1] and r["refs"][0][0] == "j"}
        self.items = [self._items(r) for r in self.rows]
        self.globals = [list(dict.fromkeys(v for k, v in items if k == "g")) for items in self.items]
        starts = {a for used in self.globals for a in used if self.image.is_constant(a) and self.image.is_code(self.image.u32(a))}
        self.rtti = self.image.rtti_tables()
        starts |= self.rtti.keys()
        self.tables = {start: self._slots(start, starts) for start in starts}
        self.registrations = self._registrations(pseudocode)

    def function(self, address: int) -> int | None:
        for _ in range(8):
            if address not in self.thunks:
                break
            address = self.thunks[address]
        return self.index.get(address)

    def _registrations(self, pseudocode: Path) -> dict[int, dict[int, int]]:
        """Functions that fill a table of functions (the script actions, for one): offset to function."""
        by_name = {r["name"]: r["ea"] for r in self.rows}
        found = {}
        with pseudocode.open(encoding="utf-8") as handle:
            for line in handle:
                if line.count("(code **)") < 16:
                    continue
                row = json.loads(line)
                stores = re.findall(r"\+ (0x[0-9a-f]+)\) = (?:\(code \*\))?&?([\w:@]+);", row.get("pseudocode", ""))
                table = {int(offset, 16): self.function(by_name[name]) for offset, name in stores if name in by_name}
                if len(table) >= 16 and int(row["entry"], 16) in self.index:
                    found[self.index[int(row["entry"], 16)]] = table
        return found

    def _slots(self, start: int, starts: set[int]) -> list[int]:
        slots = []
        address = start
        while self.image.is_code(target := self.image.u32(address)) and (address == start or address not in starts):
            found = self.function(target)
            slots.append(-1 if found is None else found)
            address += 4
        return slots

    def _items(self, row: dict) -> list[tuple[str, object]]:
        image, items = self.image, []
        for kind, *rest in row["refs"]:
            if kind in ("c", "j", "p"):
                target = self.function(rest[0])
                if target is not None:
                    items.append(("p" if kind == "p" else "c", target))
            elif kind == "d":
                address, use, floating = rest
                if address in image.imports:
                    items.append(("i", image.imports[address]))
                elif floating and image.is_constant(address):
                    raw = image.read(address, floating)
                    if len(raw) == floating:
                        items.append(("f", f"{struct.unpack('<f' if floating == 4 else '<d', raw)[0]:.6g}"))
                elif not floating and (text := image.text(address, 3 if use == "o" else 4)):
                    items.append(("s", text))
                elif image.is_data(address):
                    items.append(("g", address))
            elif kind == "k":
                number = struct.unpack("<f", struct.pack("<I", rest[0] & 0xFFFFFFFF))[0]
                if rest[0] > 0xFFFF and 1e-5 < abs(number) < 1e7 and f"{number:.4g}" == f"{number:.6g}":
                    items.append(("f", f"{number:.6g}"))
                elif rest[0] not in TRIVIAL_NUMBERS:
                    items.append(("k", rest[0]))
            elif kind == "m" and rest[0] > 8:
                items.append(("m", rest[0]))
            elif kind == "v":
                items.append(("v", rest[0]))
        return items


class Overlap:
    """How much two sets of token lists share: a token weighs more the fewer functions have it."""

    def __init__(self, first: list[list], second: list[list], most: int, repeat: int = 4):
        rows = [[self._numbered(tokens, repeat) for tokens in side] for side in (first, second)]
        counts = [collections.Counter(token for tokens in side for token in tokens) for side in rows]
        vocabulary, weights = {}, []
        for token in counts[0].keys() | counts[1].keys():
            seen = max(counts[0][token], counts[1][token])
            if seen <= most:
                vocabulary[token] = len(weights)
                weights.append(math.log((len(first) + len(second)) / 2 / seen) + 0.5)
        weight = np.array(weights, np.float32)
        matrices = [self._matrix(side, vocabulary) for side in rows]
        self.totals = [np.asarray(m @ weight).ravel() for m in matrices]
        self.shared = (matrices[0].multiply(weight).tocsr() @ matrices[1].T.tocsr()).toarray().astype(np.float32)

    @staticmethod
    def _numbered(tokens: list, repeat: int) -> list:
        return [(token, n) for token, count in collections.Counter(tokens).items() for n in range(min(count, repeat))]

    @staticmethod
    def _matrix(rows: list[list], vocabulary: dict) -> sparse.csr_matrix:
        columns, ends = [], [0]
        for tokens in rows:
            columns.extend(vocabulary[t] for t in tokens if t in vocabulary)
            ends.append(len(columns))
        return sparse.csr_matrix((np.ones(len(columns), np.float32), columns, ends), (len(rows), len(vocabulary)))

    def ratio(self, i: int, j: int) -> float:
        union = self.totals[0][i] + self.totals[1][j] - self.shared[i, j]
        return float(self.shared[i, j] / union) if union > 0 else 0.0


class Matcher:
    def __init__(self, first: Program, second: Program, strings: bool = True, log=print):
        self.first, self.second, self.log = first, second, log
        kinds = {"text": "sfiv" if strings else "fiv", "number": "k", "field": "m"}
        self.channels = {name: Overlap(*([[item for item in items if item[0] in wanted] for items in p.items]
                                         for p in (first, second)), most=2500) for name, wanted in kinds.items()}
        self.channels["code"] = Overlap(*([r["sig"] for r in p.rows] for p in (first, second)), most=1500)
        self.shared = sum(WEIGHTS[name] * c.shared for name, c in self.channels.items())
        self.totals = [sum(WEIGHTS[name] * c.totals[side] for name, c in self.channels.items()) for side in (0, 1)]
        self.match = np.full(first.count, -1)
        self.global_twins: dict[int, int] = {}
        self.strings = strings

    def _twin_ids(self) -> tuple[np.ndarray, np.ndarray]:
        matched = np.nonzero(self.match >= 0)[0]
        ids = np.where(self.match >= 0, np.arange(self.first.count), -1), np.full(self.second.count, -1)
        ids[1][self.match[matched]] = matched
        return ids

    def _match_globals(self) -> None:
        """Globals and virtual tables that matched functions use in the same order."""
        votes = collections.Counter()
        for i in np.nonzero(self.match >= 0)[0]:
            ours, theirs = self.first.globals[i], self.second.globals[self.match[i]]
            for a, b in aligned([self.global_twins.get(a, ("?", a)) for a in ours], theirs):
                votes[ours[a], theirs[b]] += 1
        holders = collections.defaultdict(list)
        for table, slots in self.second.tables.items():
            for i, function in enumerate(slots):
                holders[i, function].append(table)
        for table, slots in self.first.tables.items():
            shared = collections.Counter(other for i, f in enumerate(slots) if f >= 0 and self.match[f] >= 0
                                         for other in holders.get((i, self.match[f]), ())[:8])
            for other, count in shared.items():
                if count >= 2:
                    votes[table, other] += count
        best: list[dict] = [{}, {}]
        for (a, b), count in votes.items():
            if (a in self.first.tables) == (b in self.second.tables):
                for side, key, other in ((0, a, b), (1, b, a)):
                    if count > best[side].get(key, (0, 0))[0]:
                        best[side][key] = count, other
        self.global_twins = {a: b for a, (_, b) in best[0].items() if best[1][b][1] == a}

    def slot_twins(self) -> list[tuple[int, int, int, int]]:
        """(K1 table, slot, K1 function, K2 function) for the slots of matched virtual tables."""
        twins = []
        for table, other in self.global_twins.items():
            if table in self.first.tables:
                ours, theirs = self.first.tables[table], self.second.tables[other]
                keys = [int(self.match[f]) if f >= 0 and self.match[f] >= 0 else ("?", i) for i, f in enumerate(ours)]
                pairs = zip(range(len(ours)), range(len(ours))) if len(ours) == len(theirs) else aligned(keys, theirs)
                twins += [(table, a, ours[a], theirs[b]) for a, b in pairs if ours[a] >= 0 and theirs[b] >= 0]
        return twins

    def _graph(self) -> Overlap:
        """Matched callers, callees, globals and virtual table slots as shared tokens."""
        self._match_globals()
        ids = self._twin_ids()
        back = {b: a for a, b in self.global_twins.items()}
        rows = []
        for side, program in enumerate((self.first, self.second)):
            tokens: list[list] = [[] for _ in range(program.count)]
            for i, items in enumerate(program.items):
                for kind, value in items:
                    if kind in "cp":
                        if ids[side][value] >= 0:
                            tokens[i].append(("callee", ids[side][value]))
                        if ids[side][i] >= 0:
                            tokens[value].append(("caller", ids[side][i]))
                for value in program.globals[i]:
                    if side == 0 and value in self.global_twins:
                        tokens[i].append(("global", value))
                    elif side == 1 and value in back:
                        tokens[i].append(("global", back[value]))
            rows.append(tokens)
        for table, slot, ours, theirs in self.slot_twins() + self.registered_twins():
            rows[0][ours].append(("slot", table, slot))
            rows[1][theirs].append(("slot", table, slot))
        return Overlap(rows[0], rows[1], most=4000)

    def registered_twins(self) -> list[tuple[int, int, int, int]]:
        """The same for tables that a matched pair of functions fills at run time."""
        twins = []
        for function, table in self.first.registrations.items():
            other = self.second.registrations.get(int(self.match[function]), {})
            twins += [(-function, offset, target, other[offset]) for offset, target in table.items() if offset in other]
        return twins

    def call_order(self) -> collections.Counter:
        """Votes for unmatched callees that stand between the same matched ones in a matched pair."""
        votes = collections.Counter()
        ids = self._twin_ids()
        for i in np.nonzero(self.match >= 0)[0]:
            sides = []
            for side, program, function in ((0, self.first, i), (1, self.second, self.match[i])):
                row = []
                for kind, value in program.items[function]:
                    if kind in "cp":
                        row.append((("twin", int(ids[side][value])) if ids[side][value] >= 0 else None, value))
                    elif kind in ("sfi" if self.strings else "fi"):
                        row.append(((kind, value), None))
                sides.append(row)
            if max(map(len, sides)) > 1500:
                continue
            keys = [[key if key else ("open", side, n) for n, (key, _) in enumerate(row)] for side, row in enumerate(sides)]
            pairs, at = set(), (0, 0)
            for block in difflib.SequenceMatcher(None, *keys, autojunk=False).get_matching_blocks():
                ours = [value for key, value in sides[0][at[0]:block.a] if key is None]
                theirs = [value for key, value in sides[1][at[1]:block.b] if key is None]
                if len(ours) == len(theirs):
                    pairs.update((a, b, 1.0) for a, b in zip(ours, theirs))
                elif 0 < len(ours) * len(theirs) <= 64:
                    share = 0.3 / max(len(ours), len(theirs))
                    pairs.update((a, b, share) for a in ours for b in theirs)
                at = block.a + block.size, block.b + block.size
            for a, b, weight in pairs:
                votes[a, b] += weight
        return votes

    def place(self, reach: int = 6, window: int = 12) -> sparse.csr_matrix:
        """How many neighbours of a K1 function have their twins around a K2 function, 0 to 1."""
        rows, columns, values = [], [], []
        for i in range(self.first.count):
            near = collections.Counter()
            for step in range(-reach, reach + 1):
                if step and 0 <= i + step < self.first.count and self.match[i + step] >= 0:
                    twin = int(self.match[i + step])
                    for shift in range(-window, window + 1):
                        if shift and 0 <= twin + shift < self.second.count:
                            near[twin + shift] += (1.0 if abs(shift) <= 4 else 0.6) / (2 + abs(step))
            for j, value in near.items():
                rows.append(i)
                columns.append(j)
                values.append(min(value, 1.0))
        return sparse.csr_matrix((np.array(values, np.float32), (rows, columns)), (self.first.count, self.second.count))

    def _score(self) -> tuple[np.ndarray, np.ndarray]:
        shared = self.shared.copy()
        ours, theirs = self.totals
        near = None
        if (self.match >= 0).any():
            self.graph = self._graph()
            shared += self.graph.shared
            ours, theirs = ours + self.graph.totals[0], theirs + self.graph.totals[1]
            for (a, b), weight in self.call_order().items():
                shared[a, b] += 2.5 * min(4.0, weight)
            near = self.place()
        score = shared / (shared + 0.6 * np.maximum(ours[:, None] - shared, 0) + 0.3 * np.maximum(theirs - shared, 0) + 5)
        if near is not None:
            score += 0.06 * near.toarray()
        return score, shared

    def _best_pairs(self, open_only: bool, threshold: float) -> np.ndarray:
        """Pairs that are each other's best candidate by a margin; open_only leaves matched functions out."""
        score, shared = self._score()
        if open_only:
            score[self.match >= 0] = -1
            score[:, self.match[self.match >= 0]] = -1
        every = np.arange(self.first.count)
        best = score.argmax(1)
        value = score[every, best]
        mutual = score.argmax(0)[best] == every
        score[every, best] = -1
        rival = np.maximum(score.max(1), score.max(0)[best])
        margin = (value - rival >= 0.03) | (value >= 1.12 * rival)
        sure = mutual & (value >= threshold) & margin & (shared[every, best] >= 6)
        fresh = sure | (self.match < 0)
        self.value[fresh], self.rival[fresh] = value[fresh], rival[fresh]
        return np.where(sure, best, -1)

    def run(self) -> None:
        self.value, self.rival = np.zeros(self.first.count), np.zeros(self.first.count)
        history = []
        for threshold in THRESHOLDS:
            history.append(self._best_pairs(False, threshold))
            self.match = history[-1]
            self.log(f"round {len(history)}: {int((self.match >= 0).sum())} pairs")
        self.match = np.where((history[-1] == history[-2]) & (history[-1] == history[-3]), history[-1], -1)
        for threshold in LATE_THRESHOLDS:
            found = self._best_pairs(True, threshold)
            self.match = np.where(self.match >= 0, self.match, found)
            self.log(f"late round: {int((self.match >= 0).sum())} pairs")
        self.graph = self._graph()
        self.near = self.place()
        self.log(f"{int((self.match >= 0).sum())} of {self.first.count} K1 functions have a twin among {self.second.count}")


def aligned(ours: list, theirs: list) -> list[tuple[int, int]]:
    """Index pairs of two sequences: equal elements, and equally long gaps between them."""
    if len(ours) == len(theirs):
        return [(i, i) for i in range(len(ours))]
    pairs, at = [], (0, 0)
    blocks = difflib.SequenceMatcher(None, ours, theirs, autojunk=False).get_matching_blocks()
    if len(blocks) == 1:
        return []
    for block in blocks:
        if block.a - at[0] == block.b - at[1]:
            pairs += [(at[0] + n, at[1] + n) for n in range(block.a - at[0])]
        pairs += [(block.a + n, block.b + n) for n in range(block.size)]
        at = block.a + block.size, block.b + block.size
    return pairs



class Pair(typing.NamedTuple):
    ours: int
    theirs: int
    confidence: str
    how: str


def signals(matcher: Matcher) -> dict[int, tuple[str, list[str]]]:
    """Confidence of every pair and what speaks for it, strongest kind of evidence first."""
    tables = {(a, b) for _, _, a, b in matcher.slot_twins()}
    registered = {(a, b) for _, _, a, b in matcher.registered_twins()}
    found = {}
    for i in np.nonzero(matcher.match >= 0)[0]:
        j = int(matcher.match[i])
        strong, weak = [], []

        def note(name: str, shared: float, ratio: float, enough: tuple, some: tuple | None) -> None:
            shown = f"{name} {shared:.0f}/{ratio:.2f}"
            if shared >= enough[0] and ratio >= enough[1]:
                strong.append(shown)
            elif some and shared >= some[0] and ratio >= some[1]:
                weak.append(shown)

        text, number, code = (matcher.channels[name] for name in ("text", "number", "code"))
        if (i, j) in registered:
            strong.append("registered")
        if (i, j) in tables:
            strong.append("vtable")
        note("calls", matcher.graph.shared[i, j], matcher.graph.ratio(i, j), (8, 0.5), (4, 0.3))
        note("text", text.shared[i, j], text.ratio(i, j), (5, 0.5), (5, 0.25))
        note("number", number.shared[i, j], number.ratio(i, j), (math.inf, 1), (6, 0.4))
        note("code", code.shared[i, j], code.ratio(i, j), (math.inf, 1), (8, 0.4))
        if matcher.near[i, j] >= 0.4:
            weak.append(f"place {matcher.near[i, j]:.2f}")
        clear = matcher.value[i] >= 1.12 * matcher.rival[i]
        if clear and (len(strong) >= 2 or strong and len(weak) >= 2):
            confidence = "high"
        elif strong or len(weak) >= 3:
            confidence = "medium"
        else:
            confidence = "low"
        found[int(i)] = confidence, strong + weak
    return found


def find_pairs(first: Program, second: Program) -> list[Pair]:
    matcher = Matcher(first, second)
    matcher.run()
    return [Pair(first.addresses[i], second.addresses[matcher.match[i]], confidence, "; ".join(how))
            for i, (confidence, how) in signals(matcher).items()]


def read_pairs(path: Path) -> list[Pair]:
    rows = (line.split("\t") for line in path.read_text(encoding="utf-8").splitlines()[1:])
    return [Pair(int(ours, 16), int(theirs, 16), confidence, how) for ours, theirs, confidence, how in rows]


def write_pairs(path: Path, pairs: list[Pair]) -> None:
    lines = [f"0x{p.ours:08X}\t0x{p.theirs:08X}\t{p.confidence}\t{p.how}\n" for p in pairs]
    path.write_text("k1_address\tk2_address\tconfidence\thow_matched\n" + "".join(lines), encoding="utf-8", newline="\n")


class Names:
    """Names for K2 functions: those of the K1 twins, then the C library, script actions and virtual tables."""

    def __init__(self, second: Program, pairs: list[Pair], candidates: dict[int, tuple[str, str]]):
        self.second = second
        self.rows: dict[int, dict] = {}
        self.classes: dict[int, set[int]] = collections.defaultdict(set)
        for table in second.rtti:
            for function in second.tables[table]:
                self.classes[function].add(table)
        for pair in pairs:
            function = second.index[pair.theirs]
            name, trust = candidates.get(pair.ours, (f"k1_{pair.ours:08x}", ""))
            self._add(function, self._by_class(function, name, trust), pair.confidence, pair.how, pair.ours, trust)

    def _add(self, function: int, name: str | None, confidence: str, how: str, twin: int | None = None, trust: str = "") -> None:
        if name and function not in self.rows:
            self.rows[function] = {"name": name, "confidence": confidence, "how": how, "twin": twin, "trust": trust}

    def _family(self, function: int) -> set[str]:
        return {base for table in self.classes.get(function, ()) for base in self.second.image.rtti_bases(table)}

    def _by_class(self, function: int, name: str, trust: str) -> str | None:
        """The class of a virtual function is certain in K2; many public K1 names only guess it."""
        family = self._family(function)
        owner, _, method = name.rpartition("::")
        deleting = name == "destructor'"  # what the K1 table keeps of `scalar deleting destructor'
        if deleting:
            owner, method = "?", "~"
        if not family or not owner or owner in family or len(self.classes[function]) > 12:
            return "deleting_destructor" if deleting else name
        if trust == "high" and not deleting:
            return None
        nearest = min(self.classes[function], key=lambda table: len(self.second.image.rtti_bases(table)))
        owner = self.second.rtti[nearest][0]
        return f"{owner}::{'~' + owner.rpartition('::')[2] if method.startswith('~') else method}"

    def add_virtual(self) -> None:
        """Virtual functions without a twin: the name the base class has in the same slot, else the slot number."""
        primary = {name: table for table, (name, offset) in self.second.rtti.items() if offset == 0}
        for table, (owner, offset) in sorted(self.second.rtti.items(), key=lambda row: len(self.second.image.rtti_bases(row[0]))):
            bases = [primary[base] for base in self.second.image.rtti_bases(table)[1:] if base in primary] if offset == 0 else []
            for slot, function in enumerate(self.second.tables[table]):
                if function < 0 or function in self.rows or len(self.classes[function]) > 12:
                    continue
                method = f"virtual_{slot:02d}" if offset == 0 else f"virtual_{offset:x}_{slot:02d}"
                for base in bases:
                    slots = self.second.tables[base]
                    known = self.rows.get(slots[slot]) if slot < len(slots) else None
                    if known and "::" in known["name"] and not known["name"].rpartition("::")[2].startswith("k1_"):
                        method = known["name"].rpartition("::")[2]
                        method = f"~{owner.rpartition('::')[2]}" if method.startswith("~") else method
                        break
                self._add(function, f"{owner}::{method}", "medium", f"slot {slot} of {owner}'s virtual table")

    def add_constructors(self) -> None:
        """Functions without a twin that store a class's virtual table."""
        deleted = {value for function in self.classes for kind, value in self.second.items[function] if kind == "c"}
        for function, used in enumerate(self.second.globals):
            stored = [self.second.rtti[address][0] for address in used if address in self.second.rtti]
            if stored and function not in self.rows and len(set(stored)) <= 4:
                owner = stored[0] if function in deleted else stored[-1]
                method = f"~{owner.rpartition('::')[2]}" if function in deleted else owner.rpartition("::")[2]
                self._add(function, f"{owner}::{method}", "low", f"stores the virtual table of {owner}")

    def add_actions(self, path: Path) -> None:
        handlers = collections.defaultdict(list)
        for action in json.loads(path.read_text(encoding="utf-8"))["actions"]:
            handlers[int(action["handler"][-8:], 16)].append(action)
        for address, actions in handlers.items():
            function = self.second.index.get(address)
            if function is not None:
                self._add(function, f"CSWVirtualMachineCommands::ExecuteCommand{actions[0]['name']}", "high",
                          f"handler of script action {', '.join(str(a['id']) for a in actions)}")

    def add_listed(self, path: Path, confidence: str, how: str, replace: bool = False) -> None:
        """Rows of address, name and optionally evidence, tab separated."""
        for line in path.read_text(encoding="utf-8").splitlines():
            address, name, *evidence = line.split("\t")
            function = self.second.index.get(int(address, 16)) if re.fullmatch(r"(0x)?[0-9a-fA-F]{6,8}", address) else None
            if function is not None:
                twin = self.rows.pop(function, {}).get("twin") if replace else None
                self._add(function, name, confidence, evidence[0] if evidence else how, twin)

    def write(self, path: Path) -> None:
        with path.open("w", encoding="utf-8", newline="\n") as handle:
            handle.write("address\tname\tconfidence\thow_matched\tk1_address\tk1_name_confidence\n")
            for function in sorted(self.rows):
                row = self.rows[function]
                twin = f"0x{row['twin']:08X}" if row["twin"] else ""
                handle.write(f"0x{self.second.addresses[function]:08X}\t{row['name']}\t{row['confidence']}\t{row['how']}\t"
                             f"{twin}\t{row['trust']}\n")

    def write_map(self, path: Path) -> None:
        """The names that aren't low, unique and in characters that Ghidra accepts, for hydralysis."""
        used, entries = collections.Counter(), []
        for function in sorted(self.rows):
            row = self.rows[function]
            if row["confidence"] == "low":
                continue
            name = re.sub(r"[^\w:~<>,]", "_", row["name"])
            used[name] += 1
            if used[name] > 1:
                name += f"_{used[name]}"
            address = self.second.addresses[function]
            entries.append({"name": name, "rva": f"0x{address - self.second.image.base:x}", "source": row["how"][:200]})
        source = "tools/analysis/k2_match.py: KOTOR 1 twins, virtual tables and script actions"
        path.write_text(json.dumps({"sha256": self.second.image.sha256, "source": source, "entries": entries}), encoding="utf-8")


def read_candidates(path: Path) -> dict[int, tuple[str, str]]:
    with path.open(encoding="utf-8") as handle:
        return {int(row["address"], 16): (row["name"], row["confidence"])
                for row in csv.DictReader(handle, delimiter="\t") if row["name"] and "}'" not in row["name"]}


def check(first: Program, second: Program) -> None:
    """Match without strings and compare with the pairs that two or more strings of their own give away."""
    owners = []
    for program in (first, second):
        users = collections.defaultdict(set)
        for i, items in enumerate(program.items):
            for kind, value in items:
                if kind == "s":
                    users[value].add(i)
        owners.append({text: next(iter(who)) for text, who in users.items() if len(who) == 1})
    votes = collections.Counter((owners[0][text], owners[1][text]) for text in owners[0].keys() & owners[1].keys())
    known = {a: b for (a, b), count in votes.items() if count >= 2}
    matcher = Matcher(first, second, strings=False)
    matcher.run()
    grades = {i: confidence for i, (confidence, _) in signals(matcher).items()}
    result = collections.Counter()
    for a, b in known.items():
        found = matcher.match[a]
        result[grades.get(a, "no pair"), "" if found < 0 else "right" if found == b else "wrong"] += 1
        if found >= 0 and found != b:
            print(f"wrong: {first.addresses[a]:08x} -> {second.addresses[found]:08x}, strings say {second.addresses[b]:08x}")
    for (grade, verdict), count in sorted(result.items()):
        print(f"{grade} {verdict}: {count}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for game in ("k1", "k2"):
        parser.add_argument(f"--{game}-exe", type=Path, required=True)
        parser.add_argument(f"--{game}-features", type=Path, required=True)
        parser.add_argument(f"--{game}-pseudocode", type=Path, required=True)
    parser.add_argument("--k1-names", type=Path, help="table with address, name and confidence of K1 functions")
    parser.add_argument("--actions", type=Path, help="K2's action table from extract_actions.py --game k2")
    parser.add_argument("--library", type=Path, help="C library names of K2: address, name")
    parser.add_argument("--manual", type=Path, help="K2 names found by reading: address, name, evidence")
    parser.add_argument("--pairs", type=Path, help="where to keep the pairs; an existing file is used instead of matching again")
    parser.add_argument("--out", type=Path, help="the table to write")
    parser.add_argument("--map", type=Path, help="also write the names for hydralysis' address_map")
    parser.add_argument("--check", action="store_true", help="measure the accuracy instead")
    args = parser.parse_args()
    first = Program(args.k1_exe, args.k1_features, args.k1_pseudocode)
    second = Program(args.k2_exe, args.k2_features, args.k2_pseudocode)
    if args.check:
        check(first, second)
        return 0
    if not args.out or not args.k1_names:
        parser.error("--out and --k1-names are needed without --check")
    if args.pairs and args.pairs.exists():
        pairs = read_pairs(args.pairs)
    else:
        pairs = find_pairs(first, second)
        if args.pairs:
            write_pairs(args.pairs, pairs)
    names = Names(second, pairs, read_candidates(args.k1_names))
    if args.manual:
        names.add_listed(args.manual, "high", "read by hand", replace=True)
    if args.library:
        names.add_listed(args.library, "high", "C library signature", replace=True)
    if args.actions:
        names.add_actions(args.actions)
    names.add_virtual()
    names.add_constructors()
    names.write(args.out)
    if args.map:
        names.write_map(args.map)
    print(f"{len(names.rows)} names:", dict(collections.Counter(row["confidence"] for row in names.rows.values())))
    return 0


if __name__ == "__main__":
    sys.exit(main())
