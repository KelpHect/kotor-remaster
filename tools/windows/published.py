"""Reads Microsoft's published crate "windows": the package, its types, and the shape of its functions."""

from __future__ import annotations

import functools
import gzip
import hashlib
import io
import os
import re
import subprocess
import tarfile
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FORK = ROOT / "forks" / "windows"

VERSION = "0.101.0"
# From the last Cargo.lock that named the crate; crates.io computes it over the .crate file.
SHA256 = "fa86febe1d5f623619e56067e9c6f84c368cf94f9f36df738875a0dc5affd752"

CARGO = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")

# Records that we only pass a pointer to, which is null or comes from Windows. We never look into them, so their content isn't
# written.
OPAQUE = {
    "CONTEXT",
    "MINIDUMP_CALLBACK_INFORMATION",
    "MINIDUMP_USER_STREAM_INFORMATION",
    "PROPVARIANT",
}

Path_ = tuple[str, ...]


class Unsupported(Exception):
    """The published crate, a header or one of our crates has something these tools don't know."""


# ---- The published crate ----------------------------------------------------------------------------------------------


@functools.cache
def package() -> dict[str, str]:
    """Every file below src/Windows of the published crate, from cargo's download folder or fetched again."""
    name = f"windows-{VERSION}.crate"
    ours = ROOT / ".cache" / name
    for path in [*CARGO.glob(f"registry/cache/*/{name}"), ours]:
        if path.is_file() and hashlib.sha256(data := path.read_bytes()).hexdigest() == SHA256:
            break
    else:
        ours.parent.mkdir(exist_ok=True)
        url = f"https://static.crates.io/crates/windows/{name}"
        # The one that comes with Windows, whatever else lies in this folder or on the path.
        curl = Path(os.environ["SystemRoot"], "System32", "curl.exe")
        options = ["--fail", "--silent", "--show-error", "--proto", "=https", "--output"]
        subprocess.run([curl, *options, ours, url], check=True)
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

PRIMITIVES = {
    "bool",
    "i8",
    "u8",
    "i16",
    "u16",
    "i32",
    "u32",
    "i64",
    "u64",
    "isize",
    "usize",
    "f32",
    "f64",
}
STRINGS = {"PCWSTR", "PCSTR", "PWSTR", "PSTR"}


@dataclass(frozen=True)
class Type:
    """A type of the published crate with its names resolved.

    kind is primitive, core (windows_core), item (a name in module), generic, option, manual (ManuallyDrop), pointer (name is
    *const, *mut, & or &mut), array (name is the length), slice, function (args: parameters, then the result), unit or never.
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
            case "never":
                return "!"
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
    def __init__(self, text: str, module: Module, generics: Iterable[str], this: str):
        self.tokens = re.findall(r'\*const\b|\*mut\b|&mut\b|->|::|"[^"]*"|(?:r#)?\w+|[^\s\w]', text)
        self.text = text
        self.module = module
        self.generics = set(generics)
        self.this = this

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
        if token == "!":
            return Type("never")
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
                if name == "Self" and self.this:
                    return Type("item", self.this, self.module.path)
            case ["core", "ffi"] if name == "c_void":
                return Type("primitive", name)
            case ["core", "mem"] if name == "ManuallyDrop":
                return Type("manual", args=args)
            case ["windows_core"]:
                return Type("core", name, args=args)
        module = self.module.path
        for part in path[:-1]:
            module = module[:-1] if part == "super" else (*module, part)
        item = crate(module).items.get(name)
        if args or not item or item.kind not in ("record", "alias", "interface", "reexport"):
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
    (
        "skip",
        r"pub trait \w+_Impl\b|struct \w+_ImplVtbl<|impl<T: \w+_Impl> \w+_ImplVtbl<T>|impl windows_core::RuntimeName for ",
    ),
    ("const", r"pub const ((?:r#)?\w+):"),
    ("alias", r"pub type (\w+) ="),
    ("record", r"pub (?:struct|union) (\w+)"),
    ("function", r"pub unsafe fn (\w+)"),
    ("interface", r"windows_core::imp::define_interface!\((\w+),"),
    ("impl", r"windows_core::imp::interface_hierarchy!\((\w+),"),
    ("impl", r"unsafe impl (?:Send|Sync) for (\w+) "),
    ("impl", r"impl (?:[\w:]+(?:<\w+>)? for )?(\w+) \{"),
    ("reexport", r"pub use windows_core::(\w+);"),
    ("skip", r"pub mod \w+;|pub use \w+ as \w+;"),
]


class Module:
    def __init__(self, path: Path_):
        self.path = path
        self.items: dict[str, Item] = {}
        file = "/".join(path)
        if not is_module(path):
            raise Unsupported(f"there is no module {'::'.join(path)}")
        self.read(package()[f"{file}/mod.rs"])
        if (overrides := FORK / "overrides" / f"{file}.rs").is_file():
            self.read(overrides.read_text("utf-8"))

    def read(self, source: str) -> None:
        """Adds the items of a source file. One that is there already gives way to the new one."""
        items = {}
        impls = []
        for attributes, lines in pieces(
            (line for line in source.split("\n") if not line.startswith("//")), ";}"
        ):
            matches = ((kind, re.match(head, lines[0])) for kind, head in HEADS)
            kind, found = next(((kind, m) for kind, m in matches if m), ("", None))
            if not found:
                raise Unsupported(f"unknown item in {'::'.join(self.path)}: {lines[0][:150]}")
            if kind == "impl":
                impls.append((found[1], lines))
            elif kind != "skip" and (found[1] not in items or items[found[1]].kind != "const"):
                # A few records share their name with a constant, which is the one that is used: VK_F is a key.
                items[found[1]] = Item(self, found[1], kind, lines, attributes)
        for name, lines in impls:
            if name in items:
                items[name].impls.append(lines)
        self.items |= items

    def type(self, text: str, generics: Iterable[str] = (), this: str = "") -> Type:
        """The type that text names here. Self stands for the item called this."""
        return TypeReader(text, self, generics, this).whole()


@functools.cache
def crate(path: Path_) -> Module:
    return Module(path)


def is_module(path: Path_) -> bool:
    return f"{'/'.join(path)}/mod.rs" in package()


def record_fields(item: Item) -> dict[str, Type]:
    """The fields of a struct, union or method table. The field of a newtype is called 0."""
    if newtype := re.fullmatch(r"pub struct \w+\(pub (.+)\);", item.text):
        return {"0": item.module.type(newtype[1])}  # a number or a pointer
    if item.lines[-1] != "}" and not item.text.endswith("{}"):
        raise Unsupported(f"unknown record {item.text[:200]}")
    fields = {}
    for attributes, lines in pieces(item.lines[1:-1], ","):
        found = re.fullmatch(r"(?:pub )?((?:r#)?\w+): (.+),", " ".join(lines))
        if not found or attributes:
            raise Unsupported(f"unknown field {lines}")
        fields[found[1]] = item.module.type(found[2], this=item.name)
    return fields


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
    "optional_length": NAME
    + r"\.as_deref\(\)\.map_or\(0, "
    + SLICE
    + r"len\(\)\.try_into\(\)\.unwrap\(\)\)",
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

    def __init__(self, module: Module, text: str, slot: Type | None = None, this: str = ""):
        self.module = module
        read = functools.partial(module.type, this=this)
        head = re.match(r"pub unsafe fn ((?:r#)?\w+)(?:<([^>]*)>)?\(", text)
        if not head:
            raise Unsupported(f"unknown function: {text[:150]}")
        self.name = head[1]
        self.generics = split(head[2] or "")
        end = bracket(text, head.end() - 1)
        parameters = split(text[head.end() : end - 1])
        self.is_method = parameters[:1] == ["&self"]
        parameters = [p.removeprefix("mut ").split(": ", 1) for p in parameters[self.is_method :]]
        self.parameters = {name: read(kind, self.generics) for name, kind in parameters}
        rest = re.match(
            r"(?: -> (?P<result>.*?))?(?: where (?P<bounds>.*?),?)? \{ (?P<body>.*) \}$", text[end:]
        )
        self.result = read(rest["result"], self.generics) if rest["result"] else UNIT
        self.bounds = {}
        for bound in split(rest["bounds"] or ""):
            name, kind = bound.split(": ", 1)
            self.bounds[name] = read(kind, self.generics)
        body = rest["body"]
        self.dll = None
        if slot is None:
            link = re.match(
                r'windows_core::link!\("([\w.-]+)" "(\w+)" fn (\w+)(\(.*\)(?: -> .*?)?)\); ', body
            )
            if not link or link[3] != self.name:
                raise Unsupported(f"unknown import: {body[:150]}")
            self.dll = link[1]
            slot = module.type(f'unsafe extern "{link[2]}" fn{link[4]}')
            body = body[link.end() :]
        self.slot = slot
        call = (
            f"(windows_core::Interface::vtable(self).{self.name})" if self.is_method else self.name
        )
        start = body.index(call + "(")
        end = bracket(body, start + len(call))
        shape = f"{body[:start]}CALL{body[end:]}".replace("CALL .", "CALL.")
        if shape not in RESULTS:
            raise Unsupported(f"unknown body of {self.name}: {shape}")
        self.shape = RESULTS[shape]
        self.arguments = [self.argument(a) for a in split(body[start + len(call) + 1 : end - 1])]
        if len(self.arguments) != len(slot.args) - 1:
            raise Unsupported(
                f"{self.name} passes {len(self.arguments)} of {len(slot.args) - 1} arguments"
            )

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
                given = Type(
                    "pointer", "*mut" if mutable else "*const", args=reference.args[0].args
                )
                if kind == "start":
                    start = f"{name}.{method}()"
                elif mutable:
                    start = f"{name}.as_deref_mut().map_or(core::ptr::null_mut(), |slice| slice.as_mut_ptr())"
                else:
                    start = f"{name}.map_or(core::ptr::null(), |slice| slice.as_ptr())"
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
        given = []
        for name, kind in self.parameters.items():
            # An optional slice or array to write to is looked at twice, for its address and its length.
            twice = ("optional_start", name) in self.arguments and kind.args[0].name == "&mut"
            given.append(f"{'mut ' * twice}{name}: {kind.text(here)}")
        generics = f"<{', '.join(self.generics)}>" if self.generics else ""
        result = "" if self.result == UNIT else f" -> {self.result.text(here)}"
        lines = ["#[inline]"]
        lines.append(
            f"pub unsafe fn {self.name}{generics}({', '.join(['&self'] * self.is_method + given)}){result}"
        )
        if self.bounds:
            lines += [
                "where",
                *(f"    {name}: {kind.text(here)}," for name, kind in self.bounds.items()),
                "{",
            ]
        else:
            lines[-1] += " {"
        call = (
            f"(windows_core::Interface::vtable(self).{self.name})" if self.is_method else self.name
        )
        call += (
            f"({', '.join(self.passed(*a, to) for a, to in zip(self.arguments, self.slot.args))})"
        )
        body = []
        if self.dll:
            raw = ", ".join(f"_: {t.text(here)}" for t in self.slot.args[:-1])
            back = "" if self.slot.args[-1] == UNIT else f" -> {self.slot.args[-1].text(here)}"
            body.append(
                f'windows_core::import!("{self.dll}" "{self.slot.name}" fn {self.name}({raw}){back});'
            )
        match self.shape:
            case "value":
                body.append(f"unsafe {{ {call} }}")
            case "check" if ("query", "result__") in self.arguments:
                body.append(f"unsafe {{ windows_core::written({call}, result__) }}")
            case "check":
                body.append(f"unsafe {{ {call} }}.ok()")
            case "out":
                body += [
                    "let mut result__ = Default::default();",
                    f"unsafe {{ {call} }}.map(|| result__)",
                ]
            case "out_only":
                body += [
                    "let mut result__ = Default::default();",
                    f"unsafe {{ {call} }};",
                    "result__",
                ]
            case "object":
                body.append("let mut result__ = core::ptr::null_mut();")
                body.append(f"unsafe {{ {call}.and_then(|| windows_core::from_abi(result__)) }}")
            case "object_only":
                body.append("let mut result__ = core::ptr::null_mut();")
                body += ["unsafe {", f"    {call};", "    windows_core::from_abi(result__)", "}"]
            case "handle":
                body.append(f"let result__ = unsafe {{ {call} }};")
                body.append(
                    "if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }"
                )
        return [*lines, *(f"    {line}" for line in body), "}"]


def pointer_cast(function: str, have: Type, to: Type) -> str:
    if have.is_raw_pointer() and to.is_raw_pointer() and have.name == to.name:
        return ".cast()"
    raise Unsupported(f"{function} passes {have.text(())} as {to.text(())}")
