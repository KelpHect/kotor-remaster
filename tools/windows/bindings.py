#!/usr/bin/env python3
"""Cuts the Windows bindings that our crates use out of Microsoft's published crate "windows".

    python tools/windows/bindings.py           scan the crates and write forks/windows/src/Win32
    python tools/windows/bindings.py --check   write nothing; fail when those files are out of date

No code of the published crate is copied. Each item is taken apart into names, types and numbers and written again from the
few shapes below. Anything of another shape stops the tool, so nothing can hide in 87 MB of generated code. headers.py
then compares what was written with Microsoft's own headers.
"""

from __future__ import annotations

import argparse
import functools
import gzip
import hashlib
import io
import os
import re
import subprocess
import sys
import tarfile
from collections import defaultdict
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FORK = ROOT / "forks" / "windows"

VERSION = "0.101.0"
# From the last Cargo.lock that named the crate; crates.io computes it over the .crate file.
SHA256 = "fa86febe1d5f623619e56067e9c6f84c368cf94f9f36df738875a0dc5affd752"

Path_ = tuple[str, ...]


class Unsupported(Exception):
    """The published crate or one of our crates has something this tool doesn't know."""


# ---- The published crate ----------------------------------------------------------------------------------------------


@functools.cache
def package() -> dict[str, str]:
    """Every file below src/Windows of the published crate, from cargo's download folder or fetched again."""
    name = f"windows-{VERSION}.crate"
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    ours = ROOT / ".cache" / name
    for path in [*cargo.glob(f"registry/cache/*/{name}"), ours]:
        if path.is_file() and hashlib.sha256(data := path.read_bytes()).hexdigest() == SHA256:
            break
    else:
        ours.parent.mkdir(exist_ok=True)
        url = f"https://static.crates.io/crates/windows/{name}"
        command = ["curl", "--fail", "--silent", "--show-error", "--proto", "=https", "-o", ours, url]
        subprocess.run(command, check=True)
        data = ours.read_bytes()
        if hashlib.sha256(data).hexdigest() != SHA256:
            ours.unlink()
            raise Unsupported(f"{url} doesn't have the pinned hash")
    prefix = f"windows-{VERSION}/src/Windows/"
    with tarfile.open(fileobj=io.BytesIO(gzip.decompress(data))) as archive:
        return {
            member.name.removeprefix(prefix): archive.extractfile(member).read().decode()
            for member in archive
            if member.isfile() and member.name.startswith(prefix)
        }


def cfg(tokens: list[str]) -> bool:
    """Evaluates the inside of #[cfg(...)] for 64-bit x86 with every cargo feature on."""
    head = tokens.pop(0)
    if tokens and tokens[0] == "(":
        tokens.pop(0)
        values = []
        while tokens[0] != ")":
            values.append(cfg(tokens))
            if tokens[0] == ",":
                tokens.pop(0)
        tokens.pop(0)
        return {"all": all(values), "any": any(values), "not": not values[0]}[head]
    if tokens and tokens[0] == "=":
        value = tokens[1].strip('"')
        del tokens[:2]
        known = {"feature": value, "target_arch": "x86_64", "target_pointer_width": "64"}
        return known[head] == value
    return {"windows": True}[head]


def enabled(attribute: str) -> bool:
    inside = attribute.removeprefix("#[cfg(").removesuffix(")]")
    return cfg(re.findall(r'"[^"]*"|\w+|[(),=]', inside))


def pieces(lines: Iterable[str], end: str) -> Iterator[tuple[list[str], list[str]]]:
    """Groups lines into pieces that end with one of the characters of end outside all brackets.

    Yields the attributes and the lines of each piece. Pieces that #[cfg] switches off are left out.
    """
    attributes: list[str] = []
    piece: list[str] = []
    depth = 0
    for line in map(str.strip, lines):
        if not line:
            continue
        if not piece and line.startswith("#[") and line.endswith("]"):
            attributes.append(line)
            continue
        piece.append(line)
        outside = re.sub(r'"(?:[^"\\]|\\.)*"', "", line)
        depth += sum(map(outside.count, "([{")) - sum(map(outside.count, ")]}"))
        if depth == 0 and line[-1] in end:
            conditions = [a for a in attributes if a.startswith("#[cfg(")]
            if all(map(enabled, conditions)):
                yield [a for a in attributes if a not in conditions], piece
            attributes, piece = [], []
    if piece:
        raise Unsupported(f"unfinished: {piece[0][:100]}")


def split(text: str, separator: str = ",") -> list[str]:
    """Splits at separators outside all brackets."""
    parts, depth, start = [], 0, 0
    for i, c in enumerate(text):
        if c in "([{<":
            depth += 1
        elif c in ")]}" or (c == ">" and text[i - 1] != "-"):
            depth -= 1
        elif c == separator and depth == 0:
            parts.append(text[start:i].strip())
            start = i + 1
    return [p for p in [*parts, text[start:].strip()] if p]


def bracket(text: str, start: int) -> int:
    """The index after the bracket that closes the one at start."""
    depth = 0
    for i in range(start, len(text)):
        depth += (text[i] in "([{") - (text[i] in ")]}")
        if depth == 0:
            return i + 1
    raise Unsupported(f"no closing bracket: {text[start : start + 100]}")


# ---- Types ------------------------------------------------------------------------------------------------------------

PRIMITIVES = {"bool", "i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "isize", "usize", "f32", "f64"}
STRINGS = {"PCWSTR", "PCSTR", "PWSTR", "PSTR"}


@dataclass(frozen=True)
class Type:
    """A type of the published crate with its names resolved.

    kind is primitive, core (windows_core), item (a name in module), generic, option, manual (ManuallyDrop), pointer (name is
    *const, *mut, & or &mut), array (name is the length), slice, function (args: parameters, then the result) or unit.
    """

    kind: str
    name: str = ""
    module: Path_ = ()
    args: tuple[Type, ...] = ()

    def is_raw_pointer(self) -> bool:
        return self.kind == "pointer" and self.name.startswith("*")

    def text(self, here: Path_) -> str:
        args = [a.text(here) for a in self.args]
        match self.kind:
            case "primitive" | "generic":
                return "core::ffi::c_void" if self.name == "c_void" else self.name
            case "core":
                return f"windows_core::{self.name}" + (f"<{', '.join(args)}>" if args else "")
            case "item":
                return relative(here, self.module) + self.name
            case "option":
                return f"Option<{args[0]}>"
            case "manual":
                return f"core::mem::ManuallyDrop<{args[0]}>"
            case "pointer":
                return self.name + (" " if self.name != "&" else "") + args[0]
            case "array":
                return f"[{args[0]}; {self.name}]"
            case "slice":
                return f"[{args[0]}]"
            case "unit":
                return "()"
            case "function":
                result = "" if self.args[-1].kind == "unit" else f" -> {args[-1]}"
                return f'unsafe extern "{self.name}" fn({", ".join(args[:-1])}){result}'
        raise AssertionError(self)

    def walk(self) -> Iterator[Type]:
        yield self
        for arg in self.args:
            yield from arg.walk()


UNIT = Type("unit")


def relative(here: Path_, there: Path_) -> str:
    """The path from one module to another, as a prefix for a name."""
    common = 0
    while common < min(len(here), len(there)) and here[common] == there[common]:
        common += 1
    return "super::" * (len(here) - common) + "".join(f"{part}::" for part in there[common:])


class TypeReader:
    def __init__(self, text: str, module: Module, generics: Iterable[str] = ()):
        self.tokens = re.findall(r'\*const\b|\*mut\b|&mut\b|->|::|"[^"]*"|(?:r#)?\w+|[^\s\w]', text)
        self.text = text
        self.module = module
        self.generics = set(generics)

    def eat(self, token: str) -> bool:
        if self.tokens and self.tokens[0] == token:
            self.tokens.pop(0)
            return True
        return False

    def expect(self, *tokens: str) -> None:
        for token in tokens:
            if not self.eat(token):
                raise Unsupported(f"expected {token} at {self.tokens[:3]} in {self.text}")

    def whole(self) -> Type:
        result = self.type()
        if self.tokens:
            raise Unsupported(f"{self.tokens[:3]} after the type {self.text}")
        return result

    def type(self) -> Type:
        token = self.tokens.pop(0)
        if token in ("*const", "*mut", "&", "&mut"):
            return Type("pointer", token, args=(self.type(),))
        if token == "[":
            element = self.type()
            if self.eat("]"):
                return Type("slice", args=(element,))
            self.expect(";")
            length = self.tokens.pop(0)
            self.expect("]")
            return Type("array", length, args=(element,))
        if token == "(":
            self.expect(")")
            return UNIT
        if token == "unsafe":
            return self.function()
        path = [token]
        while self.eat("::"):
            path.append(self.tokens.pop(0))
        args = []
        if self.eat("<"):
            while not self.eat(">"):
                args.append(self.type())
                self.eat(",")
        return self.named(path, tuple(args))

    def function(self) -> Type:
        self.expect("extern")
        abi = self.tokens.pop(0).strip('"')
        if abi not in ("system", "C"):
            raise Unsupported(f"calling convention {abi}")
        self.expect("fn", "(")
        types = []
        while not self.eat(")"):
            if self.tokens[1] == ":":
                del self.tokens[:2]
            types.append(self.type())
            self.eat(",")
        types.append(self.type() if self.eat("->") else UNIT)
        return Type("function", abi, args=tuple(types))

    def named(self, path: list[str], args: tuple[Type, ...]) -> Type:
        name = path[-1]
        match path[:-1]:
            case []:
                if name in PRIMITIVES:
                    return Type("primitive", name)
                if name in self.generics:
                    return Type("generic", name)
                if name == "Option":
                    return Type("option", args=args)
            case ["core", "ffi"] if name == "c_void":
                return Type("primitive", name)
            case ["core", "mem"] if name == "ManuallyDrop":
                return Type("manual", args=args)
            case ["windows_core"]:
                return Type("core", name, args=args)
        module = self.module.path
        for part in path[:-1]:
            module = module[:-1] if part == "super" else (*module, part)
        if args or name not in crate(module).items:
            raise Unsupported(f"{'::'.join(path)} in {self.text} of {'::'.join(self.module.path)}")
        return Type("item", name, module)


# ---- Items ------------------------------------------------------------------------------------------------------------


@dataclass
class Item:
    """One published item with the implementations that belong to it."""

    module: Module
    name: str
    kind: str
    lines: list[str]
    attributes: list[str]
    impls: list[list[str]] = field(default_factory=list)

    @property
    def text(self) -> str:
        return " ".join(self.lines)


HEADS = [
    # What only matters for objects written in Rust.
    ("skip", r"pub trait \w+_Impl\b|struct \w+_ImplVtbl<|impl<T: \w+_Impl> \w+_ImplVtbl<T>|impl windows_core::RuntimeName for "),
    ("const", r"pub const ((?:r#)?\w+):"),
    ("alias", r"pub type (\w+) ="),
    ("record", r"pub (?:struct|union) (\w+)"),
    ("function", r"pub unsafe fn (\w+)"),
    ("interface", r"windows_core::imp::define_interface!\((\w+),"),
    ("impl", r"windows_core::imp::interface_hierarchy!\((\w+),"),
    ("impl", r"unsafe impl (?:Send|Sync) for (\w+) "),
    ("impl", r"impl (?:[\w:]+(?:<\w+>)? for )?(\w+) \{"),
    ("module", r"pub mod (\w+);"),
    ("reexport", r"pub use windows_core::(\w+);"),
    ("skip", r"pub use \w+ as \w+;"),
]


class Module:
    def __init__(self, path: Path_):
        self.path = path
        self.items: dict[str, Item] = {}
        self.children: set[str] = set()
        file = "/".join(path) + "/mod.rs"
        if file not in package():
            raise Unsupported(f"there is no module {'::'.join(path)}")
        impls = []
        for attributes, lines in pieces(package()[file].split("\n"), ";}"):
            text = lines[0]
            for kind, head in HEADS:
                if found := re.match(head, text):
                    break
            else:
                raise Unsupported(f"unknown item in {file}: {text[:150]}")
            if kind == "module":
                self.children.add(found[1])
            elif kind == "impl":
                impls.append((found[1], lines))
            elif kind != "skip":
                self.items[found[1]] = Item(self, found[1], kind, lines, attributes)
        for name, lines in impls:
            if name in self.items:
                self.items[name].impls.append(lines)

    def type(self, text: str, generics: Iterable[str] = ()) -> Type:
        return TypeReader(text, self, generics).whole()


@functools.cache
def crate(path: Path_) -> Module:
    return Module(path)


# ---- Functions and methods --------------------------------------------------------------------------------------------

NAME = r"(?P<name>(?:r#)?\w+)"
SLICE = r"\|slice\| slice\."
ARGUMENTS = {
    "same": NAME,
    "cast": NAME + r" as _",
    "number": NAME + r"\.0 as _",
    "param": NAME + r"\.param\(\)\.abi\(\)",
    "or_zero": NAME + r"\.unwrap_or\(core::mem::zeroed\(\)\) as _",
    "into": NAME + r"\.into\(\)",
    "object": r"core::mem::transmute_copy\(" + NAME + r"\)",
    "length": NAME + r"\.len\(\)\.try_into\(\)\.unwrap\(\)",
    "start": r"core::mem::transmute\(" + NAME + r"\.as_(?:mut_)?ptr\(\)\)",
    "optional_length": NAME + r"\.as_deref\(\)\.map_or\(0, " + SLICE + r"len\(\)\.try_into\(\)\.unwrap\(\)\)",
    "optional_start": r"core::mem::transmute\(" + NAME + r"\.as_deref(?:_mut)?\(\)"
    r"\.map_or\(core::ptr::null(?:_mut)?\(\), " + SLICE + r"as_(?:mut_)?ptr\(\)\)\)",
    "iid": r"&T::IID",
    "query": r"(?P<name>result__) as \*mut _ as \*mut _",
    "result": r"&mut result__",
    "self": r"windows_core::Interface::as_raw\(self\)",
}
ZEROED = "let mut result__ = core::mem::zeroed();"
NULL = "let mut result__ = core::ptr::null_mut();"
FROM_ABI = "windows_core::imp::from_abi(result__)"
RESULTS = {
    "unsafe { CALL }": "value",
    "unsafe { CALL; }": "value",
    "unsafe { CALL.ok() }": "check",
    f"unsafe {{ {ZEROED} CALL.map(|| result__) }}": "out",
    f"unsafe {{ {ZEROED} CALL; result__ }}": "out_only",
    f"unsafe {{ {ZEROED} CALL.and_then(|| {FROM_ABI}) }}": "object",
    f"{NULL} unsafe {{ CALL.and_then(|| {FROM_ABI}) }}": "object",
    f"unsafe {{ {ZEROED} CALL; {FROM_ABI} }}": "object_only",
    "let result__ = unsafe { CALL }; (!result__.is_invalid()).then_some(result__)"
    ".ok_or_else(windows_core::Error::from_thread)": "handle",
}


class Function:
    """A function or method: what callers see, what Windows sees, and how one becomes the other."""

    def __init__(self, module: Module, text: str, slot: Type | None = None):
        self.module = module
        head = re.match(r"pub unsafe fn ((?:r#)?\w+)(?:<([^>]*)>)?\(", text)
        if not head:
            raise Unsupported(f"unknown function: {text[:150]}")
        self.name = head[1]
        self.generics = split(head[2] or "")
        end = bracket(text, head.end() - 1)
        parameters = split(text[head.end() : end - 1])
        self.is_method = parameters[:1] == ["&self"]
        parameters = [p.split(": ", 1) for p in parameters[self.is_method :]]
        self.parameters = {name: module.type(kind, self.generics) for name, kind in parameters}
        rest = re.match(r"(?: -> (?P<result>.*?))?(?: where (?P<bounds>.*?),?)? \{ (?P<body>.*) \}$", text[end:])
        self.result = module.type(rest["result"], self.generics) if rest["result"] else UNIT
        self.bounds = {}
        for bound in split(rest["bounds"] or ""):
            name, kind = bound.split(": ", 1)
            self.bounds[name] = module.type(kind, self.generics)
        body = rest["body"]
        self.dll = None
        if slot is None:
            link = re.match(r'windows_core::link!\("([\w.-]+)" "(\w+)" fn (\w+)(\(.*\)(?: -> .*?)?)\); ', body)
            if not link or link[3] != self.name:
                raise Unsupported(f"unknown import: {body[:150]}")
            self.dll = link[1]
            slot = module.type(f'unsafe extern "{link[2]}" fn{link[4]}')
            body = body[link.end() :]
        self.slot = slot
        call = f"(windows_core::Interface::vtable(self).{self.name})" if self.is_method else self.name
        start = body.index(call + "(")
        end = bracket(body, start + len(call))
        shape = f"{body[:start]}CALL{body[end:]}".replace("CALL .", "CALL.")
        if shape not in RESULTS:
            raise Unsupported(f"unknown body of {self.name}: {shape}")
        self.shape = RESULTS[shape]
        self.arguments = [self.argument(a) for a in split(body[start + len(call) + 1 : end - 1])]
        if len(self.arguments) != len(slot.args) - 1:
            raise Unsupported(f"{self.name} passes {len(self.arguments)} of {len(slot.args) - 1} arguments")

    def argument(self, text: str) -> tuple[str, str]:
        for kind, pattern in ARGUMENTS.items():
            if found := re.fullmatch(pattern, text):
                name = found.groupdict().get("name", "")
                if name in ("", "result__") or name in self.parameters:
                    return kind, name
        raise Unsupported(f"unknown argument of {self.name}: {text}")

    def types(self) -> Iterator[Type]:
        yield from [*self.parameters.values(), *self.bounds.values(), self.result, self.slot]

    def passed(self, kind: str, name: str, to: Type) -> str:
        """The expression that hands a parameter to Windows as the type to."""
        have = self.parameters.get(name)
        cast = lambda given: "" if given == to else pointer_cast(self.name, given, to)  # noqa: E731
        match kind:
            case "same" | "cast":
                return name + cast(have)
            case "number":
                return f"{name}.0 as {to.text(self.module.path)}"
            case "param":
                return f"{name}.abi()"
            case "or_zero":
                return f"{name}.unwrap_or_default(){cast(have.args[0])}"
            case "into":
                return f"{name}.into()"
            case "object":
                return f"windows_core::Interface::as_raw({name})"
            case "length":
                return f"windows_core::count({name}.len())"
            case "optional_length":
                return f"windows_core::count({name}.as_deref().map_or(0, <[_]>::len))"
            case "start" | "optional_start":
                reference = have.args[0] if kind == "optional_start" else have
                mutable = reference.name == "&mut"
                method = "as_mut_ptr" if mutable else "as_ptr"
                given = Type("pointer", "*mut" if mutable else "*const", args=reference.args[0].args)
                if kind == "start":
                    start = f"{name}.{method}()"
                else:
                    null = "null_mut" if mutable else "null"
                    start = f"{name}.map_or(core::ptr::{null}(), |slice| slice.{method}())"
                if to.kind == "core" and to.name in STRINGS:
                    return f"windows_core::{to.name}({start})"
                return start + cast(given)
            case "iid":
                return "&T::IID"
            case "query":
                return "result__.cast()"
            case "result":
                return "&mut result__"
            case "self":
                return "windows_core::Interface::as_raw(self)"
        raise AssertionError(kind)

    def write(self) -> list[str]:
        here = self.module.path
        given = [f"{name}: {kind.text(here)}" for name, kind in self.parameters.items()]
        generics = f"<{', '.join(self.generics)}>" if self.generics else ""
        result = "" if self.result == UNIT else f" -> {self.result.text(here)}"
        lines = ["#[inline]"]
        lines.append(f"pub unsafe fn {self.name}{generics}({', '.join(['&self'] * self.is_method + given)}){result}")
        if self.bounds:
            lines += ["where", *(f"    {name}: {kind.text(here)}," for name, kind in self.bounds.items()), "{"]
        else:
            lines[-1] += " {"
        call = f"(windows_core::Interface::vtable(self).{self.name})" if self.is_method else self.name
        call += f"({', '.join(self.passed(*a, to) for a, to in zip(self.arguments, self.slot.args))})"
        body = []
        if self.dll:
            raw = ", ".join(f"_: {t.text(here)}" for t in self.slot.args[:-1])
            back = "" if self.slot.args[-1] == UNIT else f" -> {self.slot.args[-1].text(here)}"
            body.append(f'windows_core::import!("{self.dll}" "{self.slot.name}" fn {self.name}({raw}){back});')
        match self.shape:
            case "value":
                body.append(f"unsafe {{ {call} }}")
            case "check":
                body.append(f"unsafe {{ {call} }}.ok()")
            case "out":
                body += ["let mut result__ = Default::default();", f"unsafe {{ {call} }}.map(|| result__)"]
            case "out_only":
                body += ["let mut result__ = Default::default();", f"unsafe {{ {call} }};", "result__"]
            case "object":
                body.append("let mut result__ = core::ptr::null_mut();")
                body.append(f"unsafe {{ {call}.and_then(|| windows_core::from_abi(result__)) }}")
            case "object_only":
                body.append("let mut result__ = core::ptr::null_mut();")
                body += ["unsafe {", f"    {call};", "    windows_core::from_abi(result__)", "}"]
            case "handle":
                body.append(f"let result__ = unsafe {{ {call} }};")
                body.append("if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }")
        return [*lines, *(f"    {line}" for line in body), "}"]


def pointer_cast(function: str, have: Type, to: Type) -> str:
    if have.is_raw_pointer() and to.is_raw_pointer() and have.name == to.name:
        return ".cast()"
    raise Unsupported(f"{function} passes {have.text(())} as {to.text(())}")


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
INVALID = re.compile(r"impl X \{ pub fn is_invalid\(&self\) -> bool \{ (self\.0(?:\.is_null\(\)| == [-01as_ |=.elf]*)) \} \}")
FROM = re.compile(r"impl From<(\w+)> for X \{ fn from\(value: \w+\) -> Self \{ Self\(value\.0\) \} \}")
UNUSED = re.compile(r"impl windows_core::(?:Free for X |imp::CanInto<\w+> for X \{\})")


@functools.cache
def core_names() -> set[str]:
    """What the hand-written part offers."""
    text = "\n".join(p.read_text("utf-8") for p in [FORK / "src/core.rs", *(FORK / "src/core").glob("*.rs")])
    return set(re.findall(r"^pub (?:unsafe )?(?:struct|trait|type|fn|const fn) (\w+)", text, re.M))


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
                raise Unsupported(f"{user} needs {part.name}: write it by hand in forks/windows/src/core")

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
        fields = record_fields(item)
        self.need_types(fields.values(), item.name)
        repr_ = [a for a in item.attributes if a.startswith("#[repr(")]
        derives = [a for a in item.attributes if a.startswith("#[derive(")]
        if len(repr_) != 1 or len(repr_ + derives) != len(item.attributes):
            raise Unsupported(f"attributes {item.attributes}")
        derived = set(re.findall(r"\w+", "".join(derives)[len("#[derive("):]))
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
                after += [f"impl {item.name} {{", f"    pub fn is_invalid(&self) -> bool {{ {found[1]} }}", "}"]
            elif found := FROM.fullmatch(text):
                here = item.module.path
                body = f"impl From<{found[1]}> for {item.name} {{ fn from(value: {found[1]}) -> Self {{ Self(value.0) }} }}"
                self.conversions.append(((here, item.name), (here, found[1]), [body]))
            elif kind != "bits" and not UNUSED.match(text):
                raise Unsupported(f"unknown implementation {text[:200]}")
        derive = [f"#[derive({', '.join(sorted(derived))})]"] if derived else []
        if item.lines[-1] == "}":
            here = item.module.path
            body = [item.lines[0], *(f"    pub {name}: {t.text(here)}," for name, t in fields.items()), "}"]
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
                return kind.name in {"BOOL", "GUID", "HRESULT", *STRINGS}
            case "item":
                item = crate(kind.module).items[kind.name]
                if item.kind == "alias":
                    return self.zero_is_valid(item.module.type(item.text.split(" = ", 1)[1].removesuffix(";")))
                return item.kind == "record" and all(map(self.zero_is_valid, record_fields(item).values()))
        return False

    def interface(self, item: Item) -> list[str]:
        here = item.module.path
        name = item.name
        head = re.fullmatch(rf"windows_core::imp::define_interface!\({name}, {name}_Vtbl, (0x[0-9a-f_]+)\);", item.text)
        if not head:
            raise Unsupported("an interface without an id, which isn't a COM interface")
        parents: list[Type] = []
        methods: list[list[str]] = []
        threads = set()
        for lines in item.impls:
            text = " ".join(lines)
            if text.startswith("windows_core::imp::interface_hierarchy!("):
                parents = [item.module.type(p) for p in split(text[:-2].split("(", 1)[1])[1:]]
            elif found := re.fullmatch(rf"unsafe impl (Send|Sync) for {name} \{{\}}", text):
                threads.add(found[1])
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
                kept[method] = Function(item.module, text, slots[method])
                self.need_types(kept[method].types(), f"{name}::{method}")

        ancestors = "".join(f", {p.text(here)}" for p in parents[1:])
        out = [f"windows_core::interface!({name}, {name}_Vtbl, {head[1]}{ancestors});"]
        if threads == {"Send", "Sync"}:
            out.append(f"windows_core::free_threaded!({name});")
        elif threads:
            raise Unsupported(f"only {threads}")
        if kept:
            out.append(f"impl {name} {{")
            out += [f"    {line}" for function in kept.values() for line in function.write()]
            out.append("}")
        out += ["#[repr(C)]", "#[doc(hidden)]", f"pub struct {name}_Vtbl {{", f"    pub base__: {base.text(here)},"]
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


def declarations(module: Path_, modules: Iterable[Path_]) -> list[str]:
    """The mod lines for the modules below one: a file for each that has items, a block for the others."""
    depth = len(module)
    lines = []
    for child in sorted({m[: depth + 1] for m in modules if m[:depth] == module and len(m) > depth}):
        if child in modules:
            lines.append(f"pub mod {child[-1]};")
        else:
            inside = declarations(child, modules)
            lines += [f"pub mod {child[-1]} {{", *(f"    {line}" for line in inside), "}"]
    return lines


def record_fields(item: Item) -> dict[str, Type]:
    """The fields of a struct, union or method table. The field of a newtype is called 0."""
    if newtype := re.fullmatch(r"pub struct \w+\(pub (.+)\);", item.text):
        return {"0": item.module.type(newtype[1])}
    if item.lines[-1] != "}" and not item.text.endswith("{}"):
        raise Unsupported(f"unknown record {item.text[:200]}")
    fields = {}
    for attributes, lines in pieces(item.lines[1:-1], ","):
        found = re.fullmatch(r"(?:pub )?((?:r#)?\w+): (.+),", " ".join(lines))
        if not found or attributes:
            raise Unsupported(f"unknown field {lines}")
        # A node of a chain points to the next one as Self.
        fields[found[1]] = item.module.type(re.sub(r"\bSelf\b", item.name, found[2]))
    return fields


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


def is_module(path: Path_) -> bool:
    return f"{'/'.join(path)}/mod.rs" in package()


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
        if re.search(r"^(?:\[[\w.-]*dependencies\.windows\]|windows\b)", manifest.read_text("utf-8"), re.M):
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
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="write nothing; fail when the files are out of date")
    options = parser.parse_args()
    uses = scan()
    bindings = Bindings(uses.called)
    for module, name in uses.items:
        bindings.need(module, name)
    bindings.follow()
    files = {FORK / "src" / path: text for path, text in bindings.files().items()}
    old = {p: p.read_text("utf-8") for p in [FORK / "src/Win32.rs", *(FORK / "src/Win32").rglob("*.rs")] if p.is_file()}
    changed = sorted(p for p in files.keys() | old.keys() if files.get(p) != old.get(p))
    if options.check:
        for path in changed:
            print(f"out of date: {path.relative_to(ROOT).as_posix()}")
        return bool(changed)
    for path in changed:
        if path in files:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(files[path], "utf-8", newline="\n")
        else:
            path.unlink()
    print(f"{len(bindings.written)} items in {len(files) - 1} modules, {len(changed)} files changed")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Unsupported as error:
        sys.exit(f"bindings.py: {error}")
