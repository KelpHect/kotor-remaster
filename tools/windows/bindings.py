#!/usr/bin/env python3
"""Cuts the Windows bindings that our crates use out of Microsoft's published crate "windows".

    python tools/windows/bindings.py           scan the crates, write forks/windows/src/Win32, compare with the headers
    python tools/windows/bindings.py --check   change no source file; fail when they are out of date or differ from them

No code of the published crate is copied. Each item is taken apart into names, types and numbers and written again from
the few shapes in published.py and below. Anything of another shape stops the tool, so nothing can hide in 87 MB of
generated code. headers.py then compares what was written with Microsoft's own headers.
"""

from __future__ import annotations

import argparse
import functools
import re
import sys
from collections import defaultdict
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field
from pathlib import Path

import headers
from published import (
    FORK,
    OPAQUE,
    ROOT,
    STRINGS,
    VERSION,
    Function,
    Item,
    Path_,
    Type,
    Unsupported,
    crate,
    is_module,
    pieces,
    record_fields,
    split,
)

# ---- Everything else --------------------------------------------------------------------------------------------------

NUMBER = r"-?(?:0x[0-9a-fA-F_]+?|\d[\d_]*?(?:\.\d+)?(?:e[+-]?\d+)?)(?:_?(?:[iu](?:8|16|32|64|size)|f32|f64))?"
GUID = r"windows_core::GUID::from_u128\(0x[0-9a-f_]+\)"
VALUE = re.compile(
    rf'{NUMBER}|[\w:]+\({NUMBER}(?: as (?:_|usize))?\)|{GUID}|windows_core::[sw]!\("(?:[^"\\]|\\.)*"\)'
    rf"|[\w:]+ \{{ fmtid: {GUID}, pid: {NUMBER} \}}"
)
FLAGS = (
    "impl X { pub const fn contains(&self, other: Self) -> bool { self.0 & other.0 == other.0 } }",
    "impl core::ops::BitOr for X { type Output = Self; fn bitor(self, other: Self) -> Self { Self(self.0 | other.0) } }",
    "impl core::ops::BitAnd for X { type Output = Self; fn bitand(self, other: Self) -> Self { Self(self.0 & other.0) } }",
    "impl core::ops::BitOrAssign for X { fn bitor_assign(&mut self, other: Self) { self.0.bitor_assign(other.0); } }",
    "impl core::ops::BitAndAssign for X { fn bitand_assign(&mut self, other: Self) { self.0.bitand_assign(other.0); } }",
    "impl core::ops::Not for X { type Output = Self; fn not(self) -> Self { Self(self.0.not()) } }",
)
IMPLS = {
    **dict.fromkeys(FLAGS, "flags"),
    "impl Default for X { fn default() -> Self { unsafe { core::mem::zeroed() } } }": "zeroed",
    "impl Default for X { fn default() -> Self { Self(core::ptr::null_mut()) } }": "null",
    "impl Clone for X { fn clone(&self) -> Self { unsafe { core::mem::transmute_copy(self) } } }": "bits",
}
INVALID = re.compile(
    r"impl X \{ pub fn is_invalid\(&self\) -> bool \{ (self\.0(?:\.is_null\(\)| == [-01as_ |=.elf]*)) \} \}"
)
FROM = re.compile(
    r"impl From<(\w+)> for X \{ fn from\(value: \w+\) -> Self \{ Self\(value\.0\) \} \}"
)
# The modules whose interfaces may be used by any thread. The reason is in `free_threaded!` in src/core/macros.rs.
FREE_THREADED = (("Win32", "Graphics", "Direct3D12"), ("Win32", "Graphics", "Dxgi"))
UNUSED = re.compile(r"impl windows_core::(?:Free for X |imp::CanInto<\w+> for X \{\})")


@functools.cache
def core_names() -> set[str]:
    """What the hand-written part offers."""
    text = "\n".join(
        p.read_text("utf-8") for p in [FORK / "src/core.rs", *(FORK / "src/core").glob("*.rs")]
    )
    return set(
        re.findall(
            r"^(?:pub (?:unsafe )?(?:struct|trait|type|fn|const fn)|macro_rules!) (\w+)", text, re.M
        )
    )


class Bindings:
    """The items our crates need, found by following names from the ones they use."""

    def __init__(self, called: set[str]):
        self.called = called
        self.written: dict[tuple[Path_, str], list[str]] = {}
        self.conversions: list[tuple[tuple[Path_, str], tuple[Path_, str], list[str]]] = []
        self.queue: list[tuple[Path_, str]] = []

    def need(self, module: Path_, name: str) -> None:
        if (module, name) not in self.written:
            self.written[module, name] = []
            self.queue.append((module, name))

    def need_types(self, types: Iterable[Type], user: str) -> None:
        for part in (part for t in types for part in t.walk()):
            if part.kind == "item":
                self.need(part.module, part.name)
            elif part.kind == "core" and part.name not in core_names():
                raise Unsupported(
                    f"{user} needs {part.name}: write it by hand in forks/windows/src/core"
                )

    def follow(self) -> None:
        while self.queue:
            key = self.queue.pop()
            item = crate(key[0]).items[key[1]]
            try:
                self.written[key] = getattr(self, item.kind)(item)
            except Unsupported as error:
                raise Unsupported(f"{'::'.join(key[0])}::{key[1]}: {error}") from None

    def const(self, item: Item) -> list[str]:
        found = re.fullmatch(r"pub const ((?:r#)?\w+): (.+?) = (.+);", item.text)
        if not found or not VALUE.fullmatch(found[3]):
            raise Unsupported(f"unknown value {item.text[:200]}")
        if macro := re.match(r"windows_core::(\w+)!", found[3]):
            self.need_types([Type("core", macro[1])], item.name)
        self.need_types([item.module.type(found[2])], item.name)
        return [item.text]

    def alias(self, item: Item) -> list[str]:
        kind = item.module.type(item.text.split(" = ", 1)[1].removesuffix(";"))
        self.need_types([kind], item.name)
        return [item.text]

    def reexport(self, item: Item) -> list[str]:
        self.need_types([Type("core", item.name)], item.name)
        return [item.text]

    def function(self, item: Item) -> list[str]:
        function = Function(item.module, item.text)
        self.need_types(function.types(), item.name)
        return function.write()

    def record(self, item: Item) -> list[str]:
        if item.name in OPAQUE:
            return ["#[repr(C)]", f"pub struct {item.name} {{", "    opaque: [u8; 0],", "}"]
        fields = record_fields(item)
        self.need_types(fields.values(), item.name)
        repr_ = [a for a in item.attributes if a.startswith("#[repr(")]
        derives = [a for a in item.attributes if a.startswith("#[derive(")]
        if len(repr_) != 1 or len(repr_ + derives) != len(item.attributes):
            raise Unsupported(f"attributes {item.attributes}")
        derived = set(re.findall(r"\w+", "".join(derives)[len("#[derive(") :]))
        if any(part.kind == "manual" for t in fields.values() for part in t.walk()):
            # A copy of an interface pointer that nobody counts, or one that is counted and never released.
            derived -= {"Clone", "Copy", "Eq", "PartialEq"}
        after = []
        for lines in item.impls:
            text = re.sub(rf"\b{item.name}\b", "X", " ".join(lines))
            if (kind := IMPLS.get(text)) == "zeroed":
                if not all(self.zero_is_valid(t) for t in fields.values()):
                    raise Unsupported("zero is not valid for every field")
                after.append(f"windows_core::zeroed!({item.name});")
            elif kind == "null":
                derived.add("Default")
            elif kind == "flags":
                if text == FLAGS[0]:
                    after.append(f"windows_core::flags!({item.name});")
            elif found := INVALID.fullmatch(text):
                after += [
                    f"impl {item.name} {{",
                    "    #[inline]",
                    f"    pub fn is_invalid(&self) -> bool {{ {found[1]} }}",
                    "}",
                ]
            elif found := FROM.fullmatch(text):
                here = item.module.path
                body = f"impl From<{found[1]}> for {item.name} {{ #[inline] fn from(value: {found[1]}) -> Self {{ Self(value.0) }} }}"
                self.conversions.append(((here, item.name), (here, found[1]), [body]))
            elif kind != "bits" and not UNUSED.match(text):
                raise Unsupported(f"unknown implementation {text[:200]}")
        derive = [f"#[derive({', '.join(sorted(derived))})]"] if derived else []
        if item.lines[-1] == "}":
            here = item.module.path
            body = [
                item.lines[0],
                *(f"    pub {name}: {t.text(here)}," for name, t in fields.items()),
                "}",
            ]
        else:
            body = item.lines
        return [*repr_, *derive, *body, *after]

    def zero_is_valid(self, kind: Type) -> bool:
        """Whether a value of all zero bytes is one the type allows."""
        match kind.kind:
            case "primitive" | "option":
                return True
            case "pointer":
                return kind.is_raw_pointer()
            case "array" | "manual":
                return self.zero_is_valid(kind.args[0])
            case "core":
                return kind.name in {"BOOL", "GUID", "HRESULT", "NTSTATUS", "WIN32_ERROR", *STRINGS}
            case "item":
                item = crate(kind.module).items[kind.name]
                if item.kind == "reexport":
                    return self.zero_is_valid(Type("core", kind.name))
                if item.kind == "alias":
                    return self.zero_is_valid(
                        item.module.type(item.text.split(" = ", 1)[1].removesuffix(";"))
                    )
                return item.kind == "record" and all(
                    map(self.zero_is_valid, record_fields(item).values())
                )
        return False

    def interface(self, item: Item) -> list[str]:
        here = item.module.path
        name = item.name
        head = re.fullmatch(
            rf"windows_core::imp::define_interface!\({name}, {name}_Vtbl, (0x[0-9a-f_]+)\);",
            item.text,
        )
        if not head:
            raise Unsupported("an interface without an id, which isn't a COM interface")
        parents: list[Type] = []
        methods: list[list[str]] = []
        for lines in item.impls:
            text = " ".join(lines)
            if text.startswith("windows_core::imp::interface_hierarchy!("):
                parents = [item.module.type(p) for p in split(text[:-2].split("(", 1)[1])[1:]]
            elif text in (f"unsafe impl Send for {name} {{}}", f"unsafe impl Sync for {name} {{}}"):
                pass  # is_free_threaded looks at them
            elif text.startswith(f"impl {name} {{"):
                methods = [lines for _, lines in pieces(lines[1:-1], "}")]
            elif not re.fullmatch(
                rf"impl core::ops::Deref for {name} \{{ type Target = [\w:]+; fn deref\(&self\) -> &Self::Target "
                r"\{ unsafe \{ core::mem::transmute\(self\) \} \} \}",
                text,
            ):
                raise Unsupported(f"unknown implementation {text[:200]}")
        if not parents or parents[0] != Type("core", "IUnknown"):
            raise Unsupported(f"its parents are {[p.text(here) for p in parents]}")
        self.need_types(parents, name)

        table = item.module.items[f"{name}_Vtbl"]
        slots = record_fields(table)
        base = slots.pop("base__")
        if base.name != f"{parents[-1].name}_Vtbl":
            raise Unsupported(f"the table begins with {base.name}")
        kept = {}
        for lines in methods:
            text = " ".join(lines)
            method = re.match(r"pub unsafe fn ((?:r#)?\w+)", text)[1]
            if method in self.called:
                kept[method] = Function(item.module, text, slots[method], name)
                self.need_types(kept[method].types(), f"{name}::{method}")

        ancestors = "".join(f", {p.text(here)}" for p in parents[1:])
        out = [f"windows_core::interface!({name}, {name}_Vtbl, {head[1]}{ancestors});"]
        if here[:3] in FREE_THREADED and is_free_threaded(item):
            # A reference to it is also one to each of its parents.
            if not all(is_free_threaded(crate(p.module).items[p.name]) for p in parents[1:]):
                raise Unsupported("it is free-threaded and one of its parents is not")
            out.append(f"windows_core::free_threaded!({name});")
        if kept:
            out.append(f"impl {name} {{")
            out += [f"    {line}" for function in kept.values() for line in function.write()]
            out.append("}")
        out += [
            "#[repr(C)]",
            "#[doc(hidden)]",
            f"pub struct {name}_Vtbl {{",
            f"    pub base__: {base.text(here)},",
        ]
        out += [f"    pub {s}: {t.text(here) if s in kept else 'usize'}," for s, t in slots.items()]
        return [*out, "}"]

    def files(self) -> dict[Path, str]:
        """The source files, by path below forks/windows/src."""
        modules = defaultdict(list)
        for module, name in self.written:
            modules[module].append(name)
        for to, source, lines in self.conversions:
            if source in self.written:
                self.written[to] += [line for line in lines if line not in self.written[to]]
        files = {}
        for module, names in modules.items():
            kept = [self.written[module, name] for name in crate(module).items if name in names]
            lines = [
                f"// Written by tools/windows/bindings.py from Microsoft's crate windows {VERSION} (MIT or Apache-2.0).",
                "// Don't edit: use a new name in a crate and run the tool again.",
                "// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.",
                "",
                "use crate::core as windows_core;",
                "",
                *declarations(module, modules),
                *(line for item in kept for line in item),
            ]
            files[Path(*module).with_suffix(".rs")] = "\n".join(lines) + "\n"
        root = [
            "// Written by tools/windows/bindings.py. Don't edit.",
            "",
            *declarations(("Win32",), modules),
        ]
        files[Path("Win32.rs")] = "\n".join(root) + "\n"
        return files


def is_free_threaded(item: Item) -> bool:
    """Whether the crate lets any thread hold the interface."""
    return all(
        [f"unsafe impl {trait} for {item.name} {{}}"] in item.impls for trait in ("Send", "Sync")
    )


def declarations(module: Path_, modules: Iterable[Path_]) -> list[str]:
    """The mod lines for the modules below one: a file for each that has items, a block for the others."""
    depth = len(module)
    lines = []
    for child in sorted(
        {m[: depth + 1] for m in modules if m[:depth] == module and len(m) > depth}
    ):
        if child in modules:
            lines.append(f"pub mod {child[-1]};")
        else:
            inside = declarations(child, modules)
            lines += [f"pub mod {child[-1]} {{", *(f"    {line}" for line in inside), "}"]
    return lines


# ---- What our crates use ----------------------------------------------------------------------------------------------

RUST = re.compile(
    r"""//[^\n]*|/\*.*?\*/|b?r(?P<hashes>\#*)".*?"(?P=hashes)|[bc]?"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\[^']+)'|\d\w*"""
    r"""|(?P<token>(?:r\#)?[A-Za-z_]\w*|::|[^\s\w])""",
    re.S,
)


@dataclass
class Uses:
    """The items our crates name, each with a place, and the names of all methods they call."""

    items: dict[tuple[Path_, str], str] = field(default_factory=dict)
    called: set[str] = field(default_factory=set)

    def name(self, path: Path_, place: str) -> None:
        """Notes the item at the start of a path below windows::, such as Win32::UI::X or Win32::UI::X::default."""
        module: Path_ = ()
        for i, part in enumerate(path):
            if is_module((*module, part)):
                module = (*module, part)
            elif module and part in crate(module).items:
                self.items.setdefault((module, part), place)
                return
            elif i == 0 and part == "core":
                return
            else:
                raise Unsupported(f"{place}: the published crate has no windows::{'::'.join(path)}")


def imports(tokens: list[str], start: int, prefix: Path_ = ()) -> Iterator[tuple[Path_, str]]:
    """Yields path and local name of everything a use declaration brings in; * for all of a module."""
    end = tokens.index(";", start)
    stack = [prefix]
    path = prefix
    i = start
    while i < end:
        match tokens[i]:
            case "{":
                stack.append(path)
            case "}" | ",":
                path = stack[-1]
                if tokens[i] == "}":
                    stack.pop()
            case "::":
                pass
            case "*":
                yield path, "*"
            case word:
                path = path if word == "self" and path else (*path, word)
                if tokens[i + 1] == "as":
                    yield path, tokens[i + 2]
                    i += 2
                elif tokens[i + 1] != "::":
                    yield path, path[-1]
        i += 1


def scan() -> Uses:
    uses = Uses()
    manifests = [p for d in ("crates", "forks") for p in sorted((ROOT / d).glob("*/Cargo.toml"))]
    for manifest in manifests:
        if re.search(
            r"^(?:\[[\w.-]*dependencies\.windows\]|windows\b)", manifest.read_text("utf-8"), re.M
        ):
            scan_package(manifest.parent, uses)
    return uses


def scan_package(folder: Path, uses: Uses) -> None:
    files = {}
    shared: list[tuple[Path_, str]] = []
    for path in sorted(folder.rglob("*.rs")):
        text = path.read_text("utf-8")
        found = [(m["token"], m.start()) for m in RUST.finditer(text) if m["token"]]
        tokens = [token for token, _ in found]
        own = []
        for i, token in enumerate(tokens):
            if token == "use":
                brought = [(p[1:], name) for p, name in imports(tokens, i + 1) if p[0] == "windows"]
                own += brought
                if i and tokens[i - 1] in ("pub", ")"):
                    shared += brought
        files[path] = (text, found, own)
    for path, (text, found, own) in files.items():
        place = lambda at: f"{path.relative_to(ROOT).as_posix()}:{text.count(chr(10), 0, at) + 1}"  # noqa: B023, E731
        names = {}
        globs = []
        for brought, name in [*own, *shared]:
            if name == "*":
                if brought != ("core",):
                    globs.append(crate(brought))
            elif is_module(brought):
                names[name] = brought
            else:
                uses.name(brought, place(0))
        tokens = ["", *(token for token, _ in found), "", ""]
        for i, (token, at) in enumerate(found, 1):
            if not token[0].isalpha():
                continue
            before, after = tokens[i - 1], tokens[i + 1]
            if before in (".", "::") and after in ("(", "::"):
                uses.called.add(token)
            if before in (".", "::"):
                continue
            if token == "windows" or token in names:
                whole = list(names.get(token, ()))
                j = i
                while tokens[j + 1] == "::" and tokens[j + 2][:1].isalpha():
                    whole.append(tokens[j + 2])
                    j += 2
                if j > i and not (token == "windows" and whole[0] not in ("Win32", "core")):
                    uses.name(tuple(whole), place(at))
            for module in globs:
                if token in module.items:
                    uses.items.setdefault((module.path, token), place(at))


def main() -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--check", action="store_true", help="change no source file; fail when they are out of date"
    )
    options = parser.parse_args()
    uses = scan()
    bindings = Bindings(uses.called)
    for module, name in uses.items:
        bindings.need(module, name)
    bindings.follow()
    files = {FORK / "src" / path: text for path, text in bindings.files().items()}
    old = {
        p: p.read_text("utf-8")
        for p in [FORK / "src/Win32.rs", *(FORK / "src/Win32").rglob("*.rs")]
        if p.is_file()
    }
    changed = sorted(p for p in files.keys() | old.keys() if files.get(p) != old.get(p))
    if options.check and changed:
        raise Unsupported(
            "out of date, run the tool: "
            + ", ".join(p.relative_to(ROOT).as_posix() for p in changed)
        )
    for path in changed:
        if path in files:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(files[path], "utf-8", newline="\n")
        else:
            path.unlink()
    print(
        f"{len(bindings.written)} items in {len(files) - 1} modules, {len(changed)} files changed"
    )
    headers.compare()
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Unsupported as error:
        sys.exit(f"bindings.py: {error}")
