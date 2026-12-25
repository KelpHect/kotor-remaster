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

from published import FORK, ROOT, Path_, Unsupported, bracket, split

WORK = ROOT / "target" / "windows-headers"
VSWHERE = Path(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe")
KITS = Path(r"C:\Program Files (x86)\Windows Kits\10")
DIRECT3D = "microsoft.direct3d.d3d12/build/native/include"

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
    "Win32/System/Threading": ["avrt.h"],
    "Win32/UI/HiDpi": ["shellscalingapi.h"],
    "Win32/UI/Input/XboxController": ["xinput.h"],
    "Win32/UI/Shell": ["shlobj.h"],
}

# Names that the headers define as another name for something else.
ALIASES = {"HMODULE": "HINSTANCE", "HCURSOR": "HICON", "ID3DBlob": "ID3D10Blob"}


# ---- What the bindings declare ----------------------------------------------------------------------------------------


@dataclass
class Declared:
    """The items of the written files, read back from their text."""

    consts: dict[str, tuple[Path_, str]] = field(default_factory=dict)
    newtypes: dict[str, tuple[Path_, str]] = field(default_factory=dict)
    records: dict[str, tuple[Path_, dict[str, str]]] = field(default_factory=dict)
    callbacks: dict[str, Path_] = field(default_factory=dict)
    interfaces: dict[str, Path_] = field(default_factory=dict)
    tables: dict[str, tuple[Path_, dict[str, str]]] = field(default_factory=dict)
    imports: dict[str, tuple[Path_, str, str]] = field(default_factory=dict)
    calls: list[tuple[str, dict[str, str], list[str]]] = field(default_factory=list)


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
        for name in re.findall(r"^windows_core::interface!\((\w+),", text, re.M):
            found.interfaces[name] = module
        for dll, abi, name, rest in re.findall(
            r'windows_core::import!\("([\w.-]+)" "(\w+)" fn (\w+)(\(.*\).*)\);', text
        ):
            found.imports[name] = module, dll, f'unsafe extern "{abi}" fn{rest.replace("_: ", "")}'
        for start in re.finditer(r"^ *pub unsafe fn ((?:r#)?\w+)(?:<[^>]*>)?\(", text, re.M):
            name = start[1]
            end = bracket(text, start.end() - 1)
            given = split(text[start.end() : end - 1])
            given = dict(p.removeprefix("mut ").split(": ", 1) for p in given if p != "&self")
            call = re.compile(
                rf"unsafe \{{ (?:\(windows_core::Interface::vtable\(self\)\.{name}\)|{name})\("
            ).search(text, end)
            passed = split(text[call.end() : bracket(text, call.end() - 1) - 1])
            found.calls.append(
                (name, given, [a for a in passed if a != "windows_core::Interface::as_raw(self)"])
            )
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
        elif kind == "windows_core::HRESULT":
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
        if is_unnamed(found, name) or is_opaque(found, name):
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
        if is_opaque(found, name):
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
    rustc = ["rustc", "--edition", "2024", "--out-dir", WORK, "--cap-lints", "allow"]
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
        report = pool.submit(
            build, [*options, "/c", "/d1reportAllClassLayout", "/showIncludes", "facts.cpp"]
        )
        tables = pool.submit(build, [*options, "/c", "tables.cpp"])
        report, _ = report.result(), tables.result()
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


def misplaced(calls: list[tuple[str, dict[str, str], list[str]]], report: str) -> Iterator[str]:
    """The slices whose address or count, and the ids that don't, go where the headers want them."""
    names = {
        name
        for name, _, passed in calls
        if any("count(" in a or "IID" in a or "as_ptr" in a for a in passed)
    }
    headers = {Path(path) for path in re.findall(r": +([A-Za-z]:.*\.h)\s*$", report, re.M)}
    # Annotations of parameters have parentheses of their own, up to three inside each other.
    inside = r"[^()]"
    for _ in range(3):
        inside = rf"(?:[^()]|\({inside}*\))"
    pattern = re.compile(rf"\b({'|'.join(names)})\s*\(({inside}*)\)")
    declared = defaultdict(list)
    for path in headers:
        text = re.sub(r"/\*.*?\*/|//[^\n]*", "", path.read_text("utf-8", "replace"), flags=re.S)
        for name, parameters in pattern.findall(text):
            declared[name].append([" ".join(p.split()) for p in split(parameters)])
    for name, given, passed in calls:
        if name in names and not any(fits(given, passed, theirs) for theirs in declared[name]):
            yield f"slices of {name}({', '.join(passed)})\n    header:  {declared[name][:2]}"


def fits(given: dict[str, str], passed: list[str], theirs: list[str]) -> bool:
    if len(passed) != len(theirs):
        return False
    named = [re.search(r"(\w+)(?: ?\[[^]]*\])?$", parameter) for parameter in theirs]
    for argument, parameter, name in zip(passed, theirs, named):
        if argument == "&T::IID" and not (name and "iid" in name[1].lower()):
            return False
        if not (
            start := re.match(
                r"(?:windows_core::\w+\()?((?:r#)?\w+)\.(?:as_(?:mut_)?ptr\(|map_or\(core::ptr)",
                argument,
            )
        ):
            continue
        kind = given[start[1]]
        if array := re.search(r"; (\d+)\]", kind):
            if not re.search(rf"\[ ?{array[1]} ?\]$", parameter):
                return False
            continue
        counted = re.search(r"_\w*(?:reads|writes|updates|count)\w*_\( ?\*?(\w+) ?\)", parameter)
        counts = [
            i for i, a in enumerate(passed) if a.startswith(f"windows_core::count({start[1]}.")
        ]
        if not counted or not all(named[i] and named[i][1] == counted[1] for i in counts):
            return False
        in_bytes = "bytes" in counted[0] or re.search(r"\bvoid\b", parameter) is not None
        if in_bytes and "[u8]" not in kind:
            return False
    return True


# ---- Comparing ---------------------------------------------------------------------------------------------------------


class Comparison:
    """Whether a type as Rust prints it is the type that C++ prints."""

    def __init__(self, found: Declared):
        self.found = found
        self.loose = Counter()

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
            if mine != its:
                self.loose["pointers that differ only in const"] += 1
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
            "windows::core::error::HRESULT": "i32",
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
        if ours in ("i8", "u8") and theirs == "char":
            return True
        name = ours.split("::")[-1]
        if name in self.found.newtypes:
            inner = self.found.newtypes[name][1]
            if inner.startswith("*"):
                return theirs in (f"*mut struct {ALIASES.get(name, name)}__", "*mut void")
            if is_enum(theirs, name):
                return True
            number = simple.get(inner, inner)
            if theirs[0] in "iu" and theirs[1:] == number[1:]:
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


def is_opaque(found: Declared, name: str) -> bool:
    """Whether only the name of a record was written, because we have nothing but null pointers to it."""
    return not found.records[name][1]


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
    wrong = []
    counts = Counter()
    for key, mine in ours.items():
        kind, name = key.rsplit(" ", 1)
        its = theirs.get(key)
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
        elif kind == "const" and re.fullmatch(r"-?\d+", mine) and re.fullmatch(r"-?\d+", its or ""):
            # Rust's number may be unsigned where C's is signed.
            right = (int(mine) - int(its)) % 2**32 == 0 and abs(int(mine) - int(its)) <= 2**32
        else:
            right = mine == its
        counts[kind] += 1
        if not right:
            wrong.append(f"{key}\n    ours:    {mine}\n    header:  {its}")
    for name in found.records:
        if is_unnamed(found, name) or is_opaque(found, name):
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
        counts["library"] += 1
        if not its or its.lower() != dll.lower():
            wrong.append(f"library of {name}\n    ours:    {dll}\n    import library:  {its}")
    wrong += misplaced(found.calls, layouts)
    counts["call"] = len(found.calls)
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
