#!/usr/bin/env python3
"""Compares the bindings in forks/windows with Microsoft's own headers.

    python tools/windows/headers.py

Two programs print what their compiler knows about every item in the bindings: a Rust one that uses the crate, and a C++
one that includes d3d12.h of the pinned DirectX package and the headers of the Windows SDK. The facts must agree: size and
alignment of each record, place and type of each field, no field missing; id and table of each interface, place of each method, types of
each call and callback, value of each constant. Two things are not in the compiler's reach: the library a function comes
from is looked up in the SDK's import libraries, and that the count of a slice goes with its address is read from the
annotations in the headers.

Needs the Windows SDK, a Visual Studio with the C++ tools, and the packages of "cargo xtask sdk".
"""

from __future__ import annotations

import ctypes
import functools
import hashlib
import os
import re
import subprocess
import sys
import tomllib
from collections import Counter, defaultdict
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path

from published import CARGO, FORK, OPAQUE, ROOT, Path_, Unsupported, bracket, split

WORK = ROOT / "target" / "windows-headers"
VSWHERE = Path(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe")
KITS = Path(r"C:\Program Files (x86)\Windows Kits\10")
DIRECT3D = "microsoft.direct3d.d3d12/build/native/include"
SYSTEM32 = 0x800  # LOAD_LIBRARY_SEARCH_SYSTEM32

# Constants that are the id of a class, which the headers give to the class itself.
CLASSES = {"MMDeviceEnumerator"}

# Headers beyond windows.h, by the module whose items they declare.
HEADERS = {
    "Win32/Graphics/Direct3D12": ["d3d12.h", "d3d12sdklayers.h"],
    "Win32/Graphics/Dxgi": ["dxgi1_6.h"],
    "Win32/Media/Audio": ["mmdeviceapi.h", "audioclient.h", "audiopolicy.h"],
    "Win32/Media/KernelStreaming": ["mmreg.h", "ks.h", "ksmedia.h"],
    "Win32/Media/Multimedia": ["mmreg.h", "ks.h", "ksmedia.h"],
    "Win32/Security/Authorization": ["sddl.h"],
    "Win32/System/Com": ["objbase.h"],
    "Win32/System/Com/StructuredStorage": ["propidl.h"],
    "Win32/System/Diagnostics/Debug": ["dbghelp.h"],
    "Win32/System/ProcessStatus": ["psapi.h"],
    "Win32/System/Threading": ["avrt.h"],
    "Win32/UI/HiDpi": ["shellscalingapi.h"],
    "Win32/UI/Input/XboxController": ["xinput.h"],
    "Win32/UI/Shell": ["shlobj.h"],
}

# Fields and callbacks with a pointer to something constant here and not in C, where an annotation says that it is only read.
READ_ONLY = {
    "D3D12_DXIL_SUBOBJECT_TO_EXPORTS_ASSOCIATION.pExports",
    "D3D12_GENERIC_PROGRAM_DESC.pExports",
    "D3D12_SUBOBJECT_TO_EXPORTS_ASSOCIATION.pExports",
    "LPTOP_LEVEL_EXCEPTION_FILTER",
}

# Names that the headers define as another name for something else.
ALIASES = {"HMODULE": "HINSTANCE", "HCURSOR": "HICON", "ID3DBlob": "ID3D10Blob"}


# ---- What the bindings declare ----------------------------------------------------------------------------------------


@dataclass
class Call:
    """A wrapper: what it takes, passes on and returns."""

    name: str
    owner: str  # the interface, for a method
    given: dict[str, str]
    passed: list[str]
    result: str

    def fact(self) -> str:
        return f"slot {self.owner}.{self.name}" if self.owner else f"function {self.name}"


@dataclass
class Declared:
    """The items of the written files, read back from their text."""

    consts: dict[str, tuple[Path_, str]] = field(default_factory=dict)
    newtypes: dict[str, tuple[Path_, str]] = field(default_factory=dict)
    records: dict[str, tuple[Path_, dict[str, str]]] = field(default_factory=dict)
    callbacks: dict[str, Path_] = field(default_factory=dict)
    interfaces: dict[str, Path_] = field(default_factory=dict)
    tables: dict[str, tuple[Path_, dict[str, str]]] = field(default_factory=dict)
    parents: dict[str, list[str]] = field(default_factory=dict)
    imports: dict[str, tuple[Path_, str, str]] = field(default_factory=dict)
    calls: list[Call] = field(default_factory=list)


def declared() -> Declared:
    found = Declared()
    for path in sorted((FORK / "src/Win32").rglob("*.rs")):
        module = path.relative_to(FORK / "src").with_suffix("").parts
        text = path.read_text("utf-8")
        for name, kind in re.findall(r"^pub const ((?:r#)?\w+): (.+?) = ", text, re.M):
            found.consts[name] = module, kind
        for name, inner in re.findall(r"^pub struct (\w+)\(pub (.+)\);", text, re.M):
            found.newtypes[name] = module, inner
        for name, body in re.findall(
            r"^pub (?:struct|union) (\w+) \{\n(.*?)^\}", text, re.M | re.S
        ):
            fields = dict(re.findall(r"^    pub ((?:r#)?\w+): (.+),$", body, re.M))
            if name.endswith("_Vtbl"):
                found.tables[name.removesuffix("_Vtbl")] = module, fields
            else:
                found.records[name] = module, fields
        for name in re.findall(r"^pub type (\w+) = ", text, re.M):
            found.callbacks[name] = module
        for name, parents in re.findall(
            r"^windows_core::interface!\((\w+), \w+, \w+(.*)\);", text, re.M
        ):
            found.interfaces[name] = module
            found.parents[name] = [p.split("::")[-1] for p in split(parents)]
        for dll, abi, name, rest in re.findall(
            r'windows_core::import!\("([\w.-]+)" "(\w+)" fn (\w+)(\(.*\).*)\);', text
        ):
            found.imports[name] = module, dll, f'unsafe extern "{abi}" fn{rest.replace("_: ", "")}'
        blocks = [("", re.sub(r"^impl \w+ \{\n.*?^\}", "", text, flags=re.M | re.S))]
        blocks += re.findall(r"^impl (\w+) \{\n(.*?)^\}", text, re.M | re.S)
        found.calls += [call for owner, block in blocks for call in calls(owner, block)]
        items = len(re.findall(r"^pub (?:const|struct|union|type|unsafe fn) ", text, re.M))
        known = [
            found.consts,
            found.newtypes,
            found.records,
            found.callbacks,
            found.tables,
            found.imports,
        ]
        if items != sum(
            1
            for kind in known
            for value in kind.values()
            if (value if kind is found.callbacks else value[0]) == module
        ):
            raise Unsupported(f"{path.relative_to(ROOT)} has items this check doesn't see")
    return found


def calls(owner: str, text: str) -> Iterator[Call]:
    """The wrappers in a block of functions."""
    for start in re.finditer(r"^ *pub unsafe fn ((?:r#)?\w+)(?:<[^>]*>)?\(", text, re.M):
        name = start[1]
        end = bracket(text, start.end() - 1)
        target = (
            rf"\(windows_core::Interface::vtable\(self\)\.{name}\)\("
            if owner
            else rf"(?<=[ (]){name}\("
        )
        call = re.compile(target).search(text, text.index("unsafe {", end)).end()
        head = text[end : text.index("{", end)]
        bounds = dict(re.findall(r"(\w+): windows_core::Param<([\w:]+)>", head))
        given = [
            p.removeprefix("mut ").split(": ", 1)
            for p in split(text[start.end() : end - 1])
            if p != "&self"
        ]
        passed = split(text[call : bracket(text, call - 1) - 1])
        result = re.match(r" -> (.+?)(?:\n| $)", head)
        yield Call(
            name.removeprefix("r#"),
            owner,
            {n: bounds.get(kind, kind) for n, kind in given},
            passed[1:] if owner else passed,
            result[1] if result else "()",
        )


def leaves(found: Declared, record: str, ours: str = "", theirs: str = "") -> list[tuple[str, str]]:
    """Paths to the fields of a record in Rust and in C++, through the unnamed records inside it."""
    paths = []
    for name, kind in found.records[record][1].items():
        plain = name.removeprefix("r#")
        inner = re.fullmatch(rf"(?:core::mem::ManuallyDrop<)?({record}_\d+)>?", kind)
        if not inner:
            paths.append((ours + name, theirs + plain))
        elif re.fullmatch(r"Anonymous\d*", name):
            paths += leaves(found, inner[1], f"{ours}{name}.", theirs)
        else:
            paths += leaves(found, inner[1], f"{ours}{name}.", f"{theirs}{plain}.")
    return paths


def is_unnamed(found: Declared, record: str) -> bool:
    return (
        re.sub(r"(_\d+)$", "", record) in found.records and re.search(r"_\d+$", record) is not None
    )


# ---- The Rust program -------------------------------------------------------------------------------------------------

RUST = """
#![allow(warnings)]
use std::any::type_name;
use windows::core::{Interface, PCSTR, PCWSTR, GUID};

fn fact(key: &str, value: impl std::fmt::Display) { println!("{key}\\t{value}"); }
fn fact_record<T>(name: &str) { fact(&format!("record {name}"), format!("{} {}", size_of::<T>(), align_of::<T>())); }
fn fact_field<R, T>(key: &str, offset: usize, _: fn(*const R) -> *const T) { fact(key, format!("{offset} {}", type_name::<T>())); }
fn fact_type<T>(key: &str) { fact(key, type_name::<T>()); }
fn digits(id: GUID) -> String { format!("{:08x}{:04x}{:04x}{:016x}", id.data1, id.data2, id.data3, u64::from_be_bytes(id.data4)) }
fn fact_guid(key: &str, id: GUID) { fact(key, digits(id)); }
fn fact_property(key: &str, id: GUID, number: u32) { fact(key, format!("{} {number}", digits(id))); }
fn fact_wide(key: &str, text: PCWSTR) {
    if (text.0 as isize) < 0x10000 { return fact(key, text.0 as isize); }
    let mut units = Vec::new();
    unsafe { while *text.0.add(units.len()) != 0 { units.push(*text.0.add(units.len())); } }
    fact(key, format!("{:?}", String::from_utf16_lossy(&units)));
}
"""


def rust_program(found: Declared) -> str:
    modules: dict[Path_, list[str]] = {}

    def add(module: Path_, line: str) -> None:
        modules.setdefault(module, []).append(line)

    for name, (module, kind) in found.consts.items():
        plain = name.removeprefix("r#")
        if kind == "windows_core::GUID":
            add(module, f'fact_guid("const {plain}", {name});')
        elif kind == "windows_core::PCWSTR":
            add(module, f'fact_wide("const {plain}", {name});')
        elif kind in ("f32", "f64"):
            add(module, f'fact("const {plain}", {name}.to_bits());')
        elif kind.split("::")[-1] in ("HRESULT", "NTSTATUS", "WIN32_ERROR"):
            add(module, f'fact("const {plain}", {name}.0);')
        elif kind.split("::")[-1] in ("PROPERTYKEY", "DEVPROPKEY"):
            add(module, f'fact_property("const {plain}", {name}.fmtid, {name}.pid);')
        else:
            last = kind.split("::")[-1]
            inner = found.newtypes.get(last)
            value = f"{name}.0" if inner else name
            if inner and inner[1].startswith("*"):
                value += " as isize"
            add(module, f'fact("const {plain}", {value});')
            if inner and not inner[1].startswith("*"):
                add(module, f'fact("constant type {plain}", "{last}");')
    for name, (module, _) in found.records.items():
        if is_unnamed(found, name) or name in OPAQUE:
            continue
        add(module, f'fact_record::<{name}>("{name}");')
        for ours, theirs in leaves(found, name):
            get = f"|r: *const {name}| unsafe {{ &raw const (*r).{ours} }}"
            add(
                module,
                f'fact_field("field {name}.{theirs}", std::mem::offset_of!({name}, {ours}), {get});',
            )
    for name, module in found.callbacks.items():
        add(module, f'fact_type::<{name}>("callback {name}");')
    for name, module in found.interfaces.items():
        add(module, f'fact_guid("id {name}", <{name} as Interface>::IID);')
        add(module, f'fact("table {name}", size_of::<{name}_Vtbl>());')
        for parent in found.parents[name]:
            add(module, f'fact("extends {name}:{parent}", "yes");')
        for slot in found.tables[name][1]:
            if slot != "base__":
                get = f"|r: *const {name}_Vtbl| unsafe {{ &raw const (*r).{slot} }}"
                plain = slot.removeprefix("r#")
                add(
                    module,
                    f'fact_field("slot {name}.{plain}", std::mem::offset_of!({name}_Vtbl, {slot}), {get});',
                )
    for name, (module, _, signature) in found.imports.items():

        def absolute(path: re.Match, module: Path_ = module) -> str:
            above = path[0].count("super::")
            return f"windows::{'::'.join(module[:-above])}::{path[0].replace('super::', '')}"

        signature = re.sub(r"(?:super::)+(?:\w+::)*\w+", absolute, signature)
        add(module, f'fact_type::<{signature}>("function {name}");')

    lines = [RUST]
    for i, (module, facts) in enumerate(modules.items()):
        lines += [
            f"mod m{i} {{",
            f"use windows::{'::'.join(module)}::*;",
            "use windows::core as windows_core;",
            "use super::{fact, fact_field, fact_guid, fact_property, fact_record, fact_type, fact_wide, Interface};",
            "pub fn print() {",
            *facts,
            "}}",
        ]
    calls = " ".join(f"m{i}::print();" for i in range(len(modules)))
    return "\n".join([*lines, f"fn main() {{ {calls} }}", ""])


# ---- The C++ program --------------------------------------------------------------------------------------------------

CPP = r"""
#include <cstdint>
#include <cstdio>
#include <string>
#include <type_traits>

namespace {
// The name the bindings use for a record whose C name is another, such as tagRECT.
template <class T> struct Known { static constexpr const char* name = nullptr; };

template <class T> std::string raw() {
    std::string text = __FUNCSIG__;
    size_t start = text.find("raw<") + 4;
    return text.substr(start, text.rfind(">(void)") - start);
}
template <class T> std::string type();
template <class F> struct Signature;
template <class R, class... A> struct Signature<R(A...)> {
    static std::string text() {
        std::string out = "fn(";
        const char* between = "";
        ((out += between, out += type<A>(), between = ", "), ...);
        return out + ") -> " + type<R>();
    }
};
template <class R, class... A> struct Signature<R(A...) noexcept> : Signature<R(A...)> {};
template <class P> std::string pointer() { return (std::is_const_v<P> ? "*const " : "*mut ") + type<std::remove_cv_t<P>>(); }
template <class T> std::string type() {
    using U = std::remove_cv_t<T>;
    if constexpr (std::is_void_v<U>) return "void";
    else if constexpr (std::is_reference_v<U>) return pointer<std::remove_reference_t<U>>();
    else if constexpr (std::is_pointer_v<U>) {
        if constexpr (std::is_function_v<std::remove_pointer_t<U>>) return Signature<std::remove_pointer_t<U>>::text();
        else return pointer<std::remove_pointer_t<U>>();
    } else if constexpr (std::is_array_v<U>)
        return "[" + type<std::remove_extent_t<U>>() + "; " + std::to_string(std::extent_v<U>) + "]";
    else if constexpr (std::is_floating_point_v<U>) return "f" + std::to_string(sizeof(U) * 8);
    else if constexpr (std::is_same_v<U, bool>) return "bool";
    else if constexpr (std::is_same_v<U, char>) return "char";
    // As large as int, and the type of HRESULT, where BOOL is an int.
    else if constexpr (std::is_same_v<U, long>) return "long";
    else if constexpr (std::is_same_v<U, unsigned long>) return "ulong";
    else if constexpr (std::is_integral_v<U>) return (std::is_signed_v<U> ? "i" : "u") + std::to_string(sizeof(U) * 8);
    else if (Known<U>::name) return Known<U>::name;
    else if constexpr (requires(U& object) { object.lpVtbl; }) return "interface " + raw<U>().substr(7);
    else if constexpr (requires { sizeof(U); }) {
        if constexpr (std::is_base_of_v<IUnknown, U>) return "interface " + raw<U>().substr(7);
        else return raw<U>();
    } else return raw<U>();
}

void fact(const std::string& key, const std::string& value) { printf("%s\t%s\n", key.c_str(), value.c_str()); }
template <class T> void record(const std::string& name) {
    fact("record " + name, std::to_string(sizeof(T)) + " " + std::to_string(alignof(T)));
}
template <class T> void field(const std::string& key, size_t offset) { fact(key, std::to_string(offset) + " " + type<T>()); }
std::string digits(const GUID& id) {
    char text[33];
    sprintf_s(text, "%08lx%04x%04x", id.Data1, id.Data2, id.Data3);
    for (int i = 0; i < 8; i++) sprintf_s(text + 16 + 2 * i, sizeof text - 16 - 2 * i, "%02x", id.Data4[i]);
    return text;
}
template <class T> void constant(const std::string& name, const T& value) {
    if constexpr (std::is_same_v<T, GUID>) fact("const " + name, digits(value));
    else if constexpr (requires { value.fmtid; }) fact("const " + name, digits(value.fmtid) + " " + std::to_string(value.pid));
    else if constexpr (std::is_same_v<T, float>) fact("const " + name, std::to_string(*reinterpret_cast<const uint32_t*>(&value)));
    else if constexpr (std::is_same_v<T, double>) fact("const " + name, std::to_string(*reinterpret_cast<const uint64_t*>(&value)));
    else if constexpr (std::is_pointer_v<T>) fact("const " + name, std::to_string(reinterpret_cast<intptr_t>(value)));
    else if constexpr (std::is_array_v<T>) {
        std::string text = "\"";
        for (auto unit : value) if (unit) text += static_cast<char>(unit);
        fact("const " + name, text + "\"");
    } else {
        fact("const " + name, std::to_string(static_cast<long long>(value)));
        fact("constant type " + name, type<T>());
    }
}
}
"""


def cpp_programs(found: Declared) -> dict[str, str]:
    includes = {"windows.h": None}
    for module in sorted(
        {m for m, *_ in [*found.records.values(), *found.consts.values(), *found.imports.values()]}
    ):
        includes |= dict.fromkeys(HEADERS.get("/".join(module), ()))
    include = "\n".join(f"#include <{name}>" for name in includes)
    # What we call has to exist on the oldest Windows the engine runs on, 10 22H2, whose interfaces are those of 10 2004.
    target = "#define NOMINMAX\n#define _WIN32_WINNT 0x0A00\n#define NTDDI_VERSION 0x0A000008\n"
    records = [name for name in found.records if not is_unnamed(found, name)]
    known = [
        f'template <> struct Known<{n}> {{ static constexpr const char* name = "{n}"; }};'
        for n in records
    ]
    known = [
        "namespace {",
        *known,
        'template <> struct Known<GUID> { static constexpr const char* name = "GUID"; };',
        # Enums without a name of their own in C.
        *(
            f'template <> struct Known<{n}> {{ static constexpr const char* name = "enum {n}"; }};'
            for n in ("EDataFlow", "ERole")
            if n in found.newtypes
        ),
        # Records in C, plain numbers here.
        'template <> struct Known<LARGE_INTEGER> { static constexpr const char* name = "i64"; };',
        'template <> struct Known<ULARGE_INTEGER> { static constexpr const char* name = "u64"; };',
        "}",
    ]

    facts = []
    for name in records:
        if name in OPAQUE:
            continue
        facts.append(f'record<{name}>("{name}");')
        facts.append(f'fact("class {name}", raw<{name}>());')
        for _, path in leaves(found, name):
            if not path.startswith("_bitfield"):
                kind = f"decltype((({name}*)0)->{path})"
                facts.append(f'field<{kind}>("field {name}.{path}", offsetof({name}, {path}));')
    for name in (name.removeprefix("r#") for name in found.consts):
        if name in CLASSES:
            facts.append(f'fact("const {name}", digits(__uuidof({name})));')
        else:
            facts.append(f'constant("{name}", {name});')
    facts += [f'fact("callback {name}", type<{name}>());' for name in found.callbacks]
    facts += [f'fact("id {name}", digits(__uuidof({name})));' for name in found.interfaces]
    facts += [
        f'fact("extends {name}:{parent}", std::is_base_of_v<{parent}, {name}> ? "yes" : "no");'
        for name, parents in found.parents.items()
        for parent in parents
    ]
    facts += [f'fact("function {name}", type<decltype(&{name})>());' for name in found.imports]
    main = [
        target,
        "#include <initguid.h>",
        include,
        CPP,
        *known,
        "void tables();",
        "int main() {",
        *facts,
        "tables(); }",
    ]

    # With CINTERFACE the headers declare each interface as a plain struct of function pointers.
    slots = []
    for name in found.interfaces:
        table = f"{ALIASES.get(name, name)}Vtbl"
        slots.append(f'fact("table {name}", std::to_string(sizeof({table})));')
        for slot in found.tables[name][1]:
            if slot != "base__":
                plain = slot.removeprefix("r#")
                kind = f"decltype((({table}*)0)->{plain})"
                slots.append(f'field<{kind}>("slot {name}.{plain}", offsetof({table}, {plain}));')
    tables = [target, "#define CINTERFACE", include, CPP, *known, "void tables() {", *slots, "}"]
    return {"facts.cpp": "\n".join(main) + "\n", "tables.cpp": "\n".join(tables) + "\n"}


# ---- Building and running ----------------------------------------------------------------------------------------------


def directx() -> Path:
    """The folder of "cargo xtask sdk", which cargo's configuration may put elsewhere."""
    if folder := os.environ.get("KE_DIRECTX_SDK"):
        return Path(folder)
    for above in ROOT.parents:
        config = above / ".cargo/config.toml"
        if config.is_file() and (
            folder := tomllib.loads(config.read_text("utf-8")).get("env", {}).get("KE_DIRECTX_SDK")
        ):
            return Path(folder)
    return ROOT / ".cache/directx"


def newest(folder: Path, pattern: str = "*") -> Path:
    versions = sorted(
        folder.glob(pattern), key=lambda p: [int(n) for n in re.findall(r"\d+", p.name)]
    )
    if not versions:
        raise Unsupported(f"nothing in {folder}")
    return versions[-1]


def run(command: list, **options) -> str:
    done = subprocess.run(
        list(map(str, command)), capture_output=True, text=True, errors="replace", **options
    )
    if done.returncode:
        output = (done.stdout + done.stderr).splitlines()
        errors = [line for line in output if re.search(r"\berror\b", line)] or output
        raise Unsupported("\n".join([f"{Path(command[0]).name} failed:", *errors[:20]]))
    return done.stdout


@functools.cache
def compiler() -> tuple[Path, dict[str, str]]:
    """The newest C++ compiler, and the environment in which it finds the headers of our runtime before those of the SDK."""
    needs = ["-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"]
    studio = run([VSWHERE, "-latest", "-products", "*", *needs, "-property", "installationPath"])
    tools = newest(Path(studio.strip()) / "VC/Tools/MSVC")
    sdk = newest(KITS / "Include", "10.*")
    include = [directx() / DIRECT3D, tools / "include"]
    include += [sdk / part for part in ("ucrt", "shared", "um", "winrt")]
    library = [
        tools / "lib/x64",
        *(KITS / "Lib" / sdk.name / part / "x64" for part in ("ucrt", "um")),
    ]
    environment = os.environ | {
        "INCLUDE": ";".join(map(str, include)),
        "LIB": ";".join(map(str, library)),
        "VSLANG": "1033",  # messages in English
    }
    return tools / "bin/Hostx64/x64/cl.exe", environment


def fingerprint() -> str:
    """Stands for everything the comparison depends on: the bindings, these tools, and the compilers with their headers."""
    program, environment = compiler()
    digest = hashlib.sha256(f"{program};{environment['INCLUDE']}".encode())
    sources = [*(FORK / "src").rglob("*.rs"), *Path(__file__).parent.glob("*.py")]
    for path in [
        *sorted(sources),
        ROOT / "rust-toolchain.toml",
        *sorted((directx() / DIRECT3D).glob("*.h")),
    ]:
        digest.update(f"{path.name}:{path.stat().st_size}:".encode() + path.read_bytes())
    return digest.hexdigest()


def rust_facts(found: Declared) -> dict[str, str]:
    (WORK / "facts.rs").write_text(rust_program(found), "utf-8")
    # The crate has no dependencies, features or build script, so the compiler alone can build it.
    rustc = [
        CARGO / "bin/rustc.exe",
        "--edition",
        "2024",
        "--out-dir",
        WORK,
        "--cap-lints",
        "allow",
    ]
    run([*rustc, "--crate-name", "windows", "--crate-type", "rlib", FORK / "src/lib.rs"], cwd=ROOT)
    run([*rustc, "--extern", f"windows={WORK / 'libwindows.rlib'}", WORK / "facts.rs"], cwd=ROOT)
    return facts(run([WORK / "facts.exe"]))


def cpp_facts(found: Declared) -> tuple[dict[str, str], str]:
    """What the C++ program prints, and the compiler's report of all record layouts and included files."""
    for name, text in cpp_programs(found).items():
        (WORK / name).write_text(text, "utf-8")
    program, environment = compiler()
    build = functools.partial(run, cwd=WORK, env=environment)
    options = [program, "/nologo", "/std:c++20", "/permissive-", "/EHsc", "/W0", "/bigobj"]
    with ThreadPoolExecutor() as pool:
        # Two runs: in one the compiler writes the names of files into the middle of a layout.
        layouts = pool.submit(build, [*options, "/c", "/d1reportAllClassLayout", "facts.cpp"])
        included = pool.submit(build, [*options, "/Zs", "/showIncludes", "facts.cpp"])
        tables = pool.submit(build, [*options, "/c", "tables.cpp"])
        report, _ = layouts.result() + included.result(), tables.result()
    build([*options, "/Fe:headers.exe", "facts.obj", "tables.obj"])
    return facts(run([WORK / "headers.exe"])), report


def facts(output: str) -> dict[str, str]:
    return dict(line.split("\t", 1) for line in output.splitlines())


def fields_of(layouts: str, record: str) -> dict[str, int]:
    """The fields of a record in the compiler's report, those of unnamed records inside it too, and where they lie."""
    start = layouts.find(f"class {record}\tsize(")
    if start < 0:
        raise Unsupported(f"the compiler reports no layout of {record}")
    fields = {}
    for line in layouts[start:].splitlines()[2:]:
        if "+---" in line:
            break
        if found := re.fullmatch(r"\s*(\d+)\s*\| (?:.* )?(\w+)", line):
            fields[found[2]] = int(found[1])
    return fields


@functools.cache
def exports(library: Path) -> dict[str, str]:
    """The functions an import library offers and the DLL it finds each in."""
    data = library.read_bytes()
    found = {}
    at = 8
    while at < len(data):
        size = int(data[at + 48 : at + 58])
        member = data[at + 60 : at + 60 + size]
        if member[:4] == b"\0\0\xff\xff":
            name, dll = member[20:].split(b"\0")[:2]
            found[name.decode()] = dll.decode()
        at += 60 + size + size % 2
    return found


# What a wrapper may write for an argument.
PASSED = re.compile(
    r"(?:windows_core::(?:count|Interface::as_raw|PC?W?STR)\()?(?P<name>(?:r#)?\w+)(?:"
    r"(?P<length>\.len\(\)|\.as_deref\(\)\.map_or\(0, <\[_\]>::len\))"
    r"|(?P<address>\.as_(?:mut_)?ptr\(\)"
    r"|\.(?:as_deref_mut\(\)\.)?map_or\(core::ptr::null(?:_mut)?\(\), \|slice\| slice\.as_(?:mut_)?ptr\(\)\))"
    r"|\.0 as \w+|\.abi\(\)|\.into\(\)|\.unwrap_or_default\(\))?(?:\.cast\(\))?\)?"
)


class Declarations:
    """What the compiler forgets of a declaration and the headers' text has: names and annotations of parameters."""

    def __init__(self, found: Declared, report: str):
        self.interfaces = {"IUnknown", *found.interfaces}
        self.parameters = defaultdict(list)
        # Annotations have parentheses of their own, up to three inside each other.
        inside = r"[^()]"
        for _ in range(3):
            inside = rf"(?:[^()]|\({inside}*\))"
        methods = defaultdict(set)
        for call in found.calls:
            methods[ALIASES.get(call.owner, call.owner)].add(call.name)
        functions = methods.pop("", set())
        for path in {Path(p) for p in re.findall(r": +([A-Za-z]:.*\.h)\s*$", report, re.M)}:
            if path.parent.name not in ("um", "shared", "include"):
                continue
            text = path.read_text("utf-8", "replace")
            # psapi.h declares its functions by old names, which the preprocessor turns into the new ones.
            for old, new in re.findall(r"^#define\s+(\w+)\s+(K32\w+)", text, re.M):
                text = re.sub(rf"\b{old}\s*\(", f"{new}(", text)
            blocks = [("", {name for name in functions if name in text}, text)]
            for owner, names in methods.items():
                if body := re.search(
                    rf"\b{owner}\s*:\s*public\s+\w+\s*\{{(.*?)\n\s*\}};", text, re.S
                ):
                    blocks.append((owner, names, body[1]))
            for owner, names, block in blocks:
                block = re.sub(r"/\*.*?\*/|//[^\n]*", "", block, flags=re.S) if names else ""
                for name, parameters in re.findall(
                    rf"\b({'|'.join(names)})\s*\(({inside}*)\)", block
                ):
                    parameters = [" ".join(p.split()) for p in split(parameters)]
                    parameters = [] if parameters in (["void"], ["VOID"]) else parameters
                    self.parameters[owner, name].append(parameters)

    def wrong(self, call: Call, theirs: str) -> str | None:
        """The first declaration, if a wrapper fits none."""
        kinds = split(call_parts(theirs)[0])
        kinds = kinds[1:] if call.owner else kinds
        declared = self.parameters[ALIASES.get(call.owner, call.owner), call.name]
        if any(self.fits(call, kinds, parameters) for parameters in declared):
            return None
        return str(declared[:1])

    def fits(self, call: Call, kinds: list[str], parameters: list[str]) -> bool:
        """Whether every argument goes where one declaration wants it."""
        if not len(call.passed) == len(kinds) == len(parameters):
            return False
        named = [re.search(r"(\w+)(?: ?\[[^]]*\])?$", parameter) for parameter in parameters]
        named = [found[1].lower() if found else "" for found in named]
        lengths = {}
        for argument, name in zip(call.passed, named):
            if (length := PASSED.fullmatch(argument)) and length["length"]:
                lengths[length["name"]] = name
        for argument, kind, parameter, name in zip(call.passed, kinds, parameters, named):
            if argument == "&T::IID":
                if "iid" not in name or kind != "*const GUID":
                    return False
                continue
            if argument == "&mut result__":
                given = call.result
            elif not (passed := PASSED.fullmatch(argument)):
                return False
            elif passed["length"]:
                continue
            else:
                given = call.given[passed["name"]]
                plain = passed["name"].removeprefix("r#").lower()
                # Some declarations have no names. The crate counts those parameters.
                if plain not in (name, "result__") and not re.fullmatch(r"param\d+", plain):
                    return False
                if passed["address"] and not self.slice_fits(
                    given, parameter, lengths.pop(passed["name"], None)
                ):
                    return False
            ours = {
                ALIASES.get(word, word)
                for word in re.findall(r"\w+", given)
                if word in self.interfaces
            }
            if ours != set(re.findall(r"interface (\w+)", kind)):
                return False
            if (
                re.match(r"(?:Option<)?\*const ", given)
                and kind.startswith("*mut ")
                and not parameter.startswith(("_In_", "_Frees_"))
            ):
                return False
        # A length whose slice goes nowhere is as wrong as a slice without its length.
        return not lengths

    def slice_fits(self, given: str, parameter: str, length: str | None) -> bool:
        """Whether an address belongs to a parameter whose annotation names the one that got the length."""
        if array := re.search(r"; (\d+)\]", given):
            return re.search(rf"\[ ?{array[1]} ?\]$", parameter) is not None
        counted = re.search(r"_\w*(?:reads|writes|updates|count)\w*_\( ?\*?(\w+) ?\)", parameter)
        if not counted or counted[1].lower() != length:
            return False
        in_bytes = "bytes" in counted[0] or re.search(r"\bvoid\b", parameter) is not None
        return "[u8]" in given or not in_bytes


# ---- Comparing ---------------------------------------------------------------------------------------------------------


WIDTHS = {f"{sign}{bits}": bits for sign in "iu" for bits in (8, 16, 32, 64)} | {
    "long": 32,
    "ulong": 32,
}


class Comparison:
    """Whether a type as Rust prints it is the type that C++ prints."""

    def __init__(self, found: Declared):
        self.found = found
        self.loose = Counter()
        self.differs_in_const = False

    def same(self, ours: str, theirs: str) -> bool:
        ours = ours.strip()
        for wrapper in ("core::option::Option<", "core::mem::manually_drop::ManuallyDrop<"):
            if ours.startswith(wrapper):
                return self.same(ours[len(wrapper) : -1], theirs)
        if ours.startswith(("*const ", "*mut ")) and theirs.startswith(("*const ", "*mut ")):
            mine, inner = ours.split(" ", 1)
            its, target = theirs.split(" ", 1)
            if inner == "core::ffi::c_void" and not target.startswith("*"):
                # Interfaces cross as plain addresses.
                return target == "void" or target.startswith("interface ")
            # Taking a constant where C wants to write needs a reason. The other way round only asks more of our side.
            self.differs_in_const |= mine == "*const" and its == "*mut"
            return self.same(inner, target)
        if ours.startswith("[") and theirs.startswith("["):
            (element, count), (its, length) = flat(ours), flat(theirs)
            return count == length and self.same(element, its)
        if re.match(r'unsafe extern "(?:system|C)" fn\(', ours):
            parameters, result = call_parts(ours)
            return self.same_call(split(parameters), result or "()", theirs)
        simple = {
            "()": "void",
            "core::ffi::c_void": "void",
            "windows::core::error::HRESULT": "long",
            "windows::core::error::BOOL": "i32",
            "windows::core::interface::GUID": "GUID",
            "windows::core::string::PCWSTR": "*const u16",
            "windows::core::string::PCSTR": "*const char",
            "windows::core::string::PWSTR": "*mut u16",
            "isize": "i64",
            "usize": "u64",
        }
        if ours in simple:
            return (
                self.same(simple[ours], theirs)
                if simple[ours].startswith("*")
                else simple[ours] == theirs
            )
        if ours in ("windows::core::error::NTSTATUS", "windows::core::error::WIN32_ERROR"):
            # The headers write LSTATUS for the registry, and DWORD in the record of an exception.
            return theirs in ("long", "ulong")
        if ours in ("i8", "u8") and theirs == "char":
            return True
        if ours in ("i32", "u32"):
            return theirs in (ours, "long" if ours == "i32" else "ulong")
        name = ours.split("::")[-1]
        if name in self.found.newtypes:
            inner = self.found.newtypes[name][1]
            if inner.startswith("*"):
                return theirs in (f"*mut struct {ALIASES.get(name, name)}__", "*mut void")
            if is_enum(theirs, name):
                return inner in ("i32", "u32")
            if WIDTHS.get(theirs, 0) == WIDTHS[simple.get(inner, inner)]:
                self.loose["numbers in C that have a type of their own here"] += 1
                return True
            return False
        if name in self.found.interfaces or ours == "windows::core::interface::IUnknown":
            # A pointer to a const interface can't be one we own or clone: such a field should be a plain address here.
            return theirs == f"*mut interface {ALIASES.get(name, name)}"
        return ours == theirs or (ours.startswith("windows::Win32::") and name == theirs)

    def same_call(self, ours: list[str], result: str, theirs: str) -> bool:
        if not theirs.startswith("fn("):
            return False
        parameters, its = call_parts(theirs)
        parameters = split(parameters)
        if result == "()" and its.startswith("*mut ") and parameters[1:2] == [its]:
            # Methods return records through an address that comes after the object. The C headers also return it.
            its = "void"
        return (
            len(ours) == len(parameters)
            and all(map(self.same, ours, parameters))
            and self.same(result, its)
        )


def call_parts(text: str) -> tuple[str, str]:
    """The parameters and the result of a function type. The result can be a function type again."""
    start = text.index("fn(") + 3
    depth = 1
    end = start
    while depth:
        depth += (text[end] == "(") - (text[end] == ")")
        end += 1
    return text[start : end - 1], text[end:].removeprefix(" -> ")


def is_enum(theirs: str, name: str) -> bool:
    """Whether a C type is the enum of this name. Older ones have a tag such as _NAME and the name in a typedef."""
    return theirs in (f"enum {name}", f"enum _{name}", f"enum tag{name}")


def flat(array: str) -> tuple[str, int]:
    """The element and the length of an array, or of arrays in an array, which take the same memory."""
    count = 1
    while array.startswith("["):
        array, length = array[1:-1].rsplit("; ", 1)
        count *= int(length)
    return array, count


def compare() -> None:
    """Raises Unsupported with every difference, or prints how much agrees."""
    WORK.mkdir(parents=True, exist_ok=True)
    stamp = WORK / "agreed.txt"
    state = fingerprint()
    if stamp.is_file() and (last := stamp.read_text("utf-8")).startswith(state):
        print(last.removeprefix(state).strip())
        return
    found = declared()
    with ThreadPoolExecutor() as pool:
        ours, theirs = pool.submit(rust_facts, found), pool.submit(cpp_facts, found)
        ours, (theirs, layouts) = ours.result(), theirs.result()
    comparison = Comparison(found)
    declarations = Declarations(found, layouts)
    wrong = [
        f"{name} has no fields"
        for name, (_, fields) in found.records.items()
        if not fields and name not in OPAQUE
    ]
    counts = Counter()
    for key, mine in ours.items():
        kind, name = key.rsplit(" ", 1)
        its = theirs.get(key)
        comparison.differs_in_const = False
        if kind in ("field", "slot"):
            if its is None and "._bitfield" in name:
                continue
            offset, mine = mine.split(" ", 1)
            place, its = (its or "none none").split(" ", 1)
            unused = kind == "slot" and mine == "usize"
            right = offset == place and (unused or comparison.same(mine, its))
            mine, its = f"{offset} {mine}", f"{place} {its}"
        elif kind in ("callback", "function"):
            right = comparison.same(mine, its or "")
        elif kind == "constant type":
            right = its is None or not its.startswith("enum ") or is_enum(its, mine)
        elif kind == "const" and theirs.get(f"constant type {name}", "") in (
            "i32",
            "u32",
            "long",
            "ulong",
        ):
            # The same 32 bits may be a signed number on one side and an unsigned one on the other.
            right = its is not None and (int(mine) - int(its)) % 2**32 == 0
        else:
            right = mine == its
        if kind in ("field", "callback") and comparison.differs_in_const and name not in READ_ONLY:
            right = False
        counts[kind] += 1
        if not right:
            wrong.append(f"{key}\n    ours:    {mine}\n    header:  {its}")
    for name in found.records:
        if is_unnamed(found, name) or name in OPAQUE:
            continue
        # Every byte of ours that starts a field, so that a field we lack can't hide in what looks like padding.
        places = {ours[f"field {name}.{path}"].split(" ")[0] for _, path in leaves(found, name)}
        for theirs_name, offset in fields_of(
            layouts, theirs[f"class {name}"].split(" ")[-1]
        ).items():
            counts["fields of the headers"] += 1
            if str(offset) not in places:
                wrong.append(
                    f"field {name}.{theirs_name}\n    ours:    none\n    header:  {offset}"
                )
    for name, (_, dll, _) in found.imports.items():
        library = newest(KITS / "Lib", "10.*") / "um/x64" / f"{Path(dll).stem}.lib"
        its = exports(library).get(name) if library.is_file() else None
        if dll == "combase.dll" and exports(library.with_name("ole32.lib")).get(name):
            # It does the work for ole32.dll and has no import library of its own.
            its = dll
        if dll == "xinput1_4.dll":
            its = exports(library.with_name("xinput.lib")).get(name)
        counts["library"] += 1
        # The program would not start if the library of this Windows lacked the function.
        if (
            not its
            or its.lower() != dll.lower()
            or not hasattr(ctypes.WinDLL(dll, winmode=SYSTEM32), name)
        ):
            wrong.append(f"library of {name}\n    ours:    {dll}\n    import library:  {its}")
    for call in found.calls:
        counts["call"] += 1
        if (
            its := declarations.wrong(call, theirs[call.fact()].split(" ", bool(call.owner))[-1])
        ) is not None:
            wrong.append(
                f"call of {call.owner}.{call.name}({', '.join(call.passed)}) -> {call.result}\n    header:  {its}"
            )
    if wrong:
        raise Unsupported("the bindings differ from the headers:\n" + "\n".join(wrong))
    agreed = [
        f"agree with Microsoft's headers: {', '.join(f'{n} {kind}' for kind, n in counts.items())}"
    ]
    agreed += [f"    {n} {note}" for note, n in comparison.loose.items()]
    stamp.write_text("\n".join([state, *agreed]), "utf-8")
    print("\n".join(agreed))


if __name__ == "__main__":
    try:
        compare()
    except Unsupported as error:
        sys.exit(f"headers.py: {error}")
