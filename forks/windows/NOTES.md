# windows: the bindings our crates use

A cut-down replacement for Microsoft's crate `windows` and the crates it pulls in. The paths are the same:
`windows::Win32::Graphics::Direct3D12::...`, `windows::core::{Interface, PCWSTR, w}`. It has no dependencies, no
build script, no procedural macros and no cargo features: a crate says `windows.workspace = true` and nothing more.

## Using something new

1. Write the code as if the whole crate were there, with the names and signatures of `windows` 0.101
   ([reference](https://microsoft.github.io/windows-docs-rs/)).
2. Run `python tools/windows/bindings.py`. It scans our crates for the names they use, follows what those need, writes
   `src/Win32`, and compares the result with Microsoft's headers. It takes about ten seconds.
3. Commit `forks/windows` together with your change. If a rebase conflicts in `src/Win32`, take either side and run the
   tool again.

What the tool may say:

- *needs X: write it by hand in forks/windows/src/core*: a string or result type nobody used before. Add it beside its
  relatives in `src/core`, with what you need of it.
- *the published crate has no windows::...*: check the name. If it is newer than the crate (Direct3D 12 after SDK version
  614), add it to `overrides/` in the crate's own shape; copy an item of the same kind from there or from the crate's source.
- *the bindings differ from the headers*: believe the headers and correct the item through `overrides/`.
- *zero is not valid for every field*, for a record that we only pass as a null pointer: add its name to `OPAQUE` in
  `tools/windows/published.py`, and only the name is written.
- a C++ error about an unknown name: the header that declares it is missing from `HEADERS` in `tools/windows/headers.py`.

A method that no crate calls has no wrapper, and its slot in the table is a plain number.

## Origin

| | |
|---|---|
| Source | https://github.com/microsoft/windows-rs, tag 101, `ac9f713f12ba61f08ad93636c7b5d602988b8320` |
| Package | `windows` 0.101.0 from crates.io, SHA-256 `fa86febe1d5f623619e56067e9c6f84c368cf94f9f36df738875a0dc5affd752` |
| Licence | MIT or Apache-2.0, texts beside this file |

- `src/Win32` is written by the tool from that package, which it takes from cargo's download folder or fetches again, and
  refuses with another hash. No code is copied: the tool takes names, types and numbers apart, writes them again from a few
  shapes, and stops at anything of another shape.
- `src/core` is written by us after reading Microsoft's windows-core, windows-result, windows-strings and windows-link.
- `overrides/` holds the items where the header of our Direct3D runtime (SDK version 621) knows better than the crate (614).

## Audit, 25 December 2026

By the agent that wrote the fork. A second agent then read `src/core`, the tools and a good part of `src/Win32` on its own. It
found no wrong binding, ten ways in which the comparison could have missed one, and four contracts in `src/core` that said too
little. All are closed.

- **The package is Microsoft's.** Every source file of windows, windows-core, windows-result, windows-strings and
  windows-link equals the repository at the commit that the package names. The commit is signed and lies in the history of
  Microsoft's own master.
- **Read completely:** windows-link, windows-result, windows-strings, and of windows-core the files that interfaces, parameters,
  ids and generated code rest on. Not read, because nothing of them stays: what serves the
  Windows Runtime, objects written in Rust and the two crates of procedural macros.
- **Every item agrees with the headers.** `tools/windows/headers.py` compares size, alignment and every field of each record;
  id, ancestors and table of each interface with place and types of each method; every constant; types and library of each
  function; and that each wrapper hands every argument to the parameter of that name, slices with their lengths. It runs
  with every run of the tool and on GitHub. `tools/windows/test_headers.py` plants 26 faults and expects a report of each; run
  it after a change to the comparison.
- **Beyond what we use,** the same comparison ran over all 3,643 items of Direct3D 12 and DXGI with a wrapper for every
  method: only version numbers differ, and three pointers that C forgot to call constant.

`overrides/` holds the interface for DirectX dump files, which is newer than the crate, and corrects three records:

- `D3D12_UNORDERED_ACCESS_VIEW_DESC` has 48 bytes in the runtime we ship and 40 in the crate, so the runtime could read past
  its end.
- `D3D12_DRED_ALLOCATION_NODE1::pObject` was an interface that safe code could clone. In the list of freed allocations it is
  the address of an object that is gone. It is a plain address now.
- `D3D12_AUTO_BREADCRUMB_NODE1` had the same trap in its command list and queue, which the program may have released.

## What is different from the crate

- An error is its code alone: four bytes, as large as what Windows returns. The crate also asks OLE for an error object after
  each failure, which Direct3D, DXGI and Win32 don't provide, so it could only pick up one that an earlier call left behind.
- An error is never "the operation completed successfully". A call that fails without a reason gives `E_FAIL`, one that
  succeeds and returns no object gives `E_POINTER`.
- Records that hold an interface can't be cloned or compared: the crate's clone either adds a reference that nobody gives back
  or copies the pointer uncounted. Interfaces can't be compared either, which could panic.
- Only interfaces of Direct3D 12 and DXGI are `Send` and `Sync`, and only if all their parents are.
- What a failed call leaves in an interface's place is never released.
- The compiler checks that each table begins with the parent's and that the ancestors belong to each other.
- `HSTRING` is an owned string for `PCWSTR` parameters, not the string handle of the Windows Runtime.
- An error with a code of the system core (`0xD...`) prints only the code; the crate asks ntdll for a text.
- Gone: the Windows Runtime, implementing interfaces in Rust, `BSTR`, weak and agile references, error objects.

## Unsafe

`src/core` states a reason at each `unsafe`. In `src/Win32` it stands for the call itself, whose caller promises what
Microsoft's documentation asks for, and nothing else: conversions, null values and defaults there are safe code or use one of
the macros in `src/core/macros.rs`.

## Size and speed

Measured with alternating runs of the same commit with the published crate and with the fork, on a PC that other work kept
busy, so processor time says more than the clock. Development builds unless it says otherwise.

| | published crate | fork |
|---|---|---|
| packages from crates.io | 17 | 0 |
| source that is compiled for the bindings | 59,100 generated lines and 17 crates | 4,000 generated and 750 written lines |
| ke-gpu and ke-platform from scratch, processor time | 113.9 s | 14.3 s (0.12 to 0.13 of it) |
| the same on the clock | 74.7 s | 22.0 s |
| the whole workspace from scratch, processor time / clock | 172.9 / 81.1 s | 55.5 / 24.0 s |
| check after a change in ke-gpu, processor time | 0.48 s | 0.38 s |
| build of ke-engine after a change in ke-gpu, processor time | 4.5 s | 4.3 s |
| compiled bindings | 25.9 MB | 2.4 MB |
| build folder, development / release | 157 / 105 MB | 93 / 19 MB |
| `ke-engine.exe`, development / release | 508 / 443 KB | 484 / 413 KB |
| a call that returns a value | jumps through a function of the crate | the bare call: load the object's table, jump |
| a call with a result, release | 2.4 ns | 2.0 ns |
| a call with a slice, release | 1.6 ns | 1.1 ns |
| a call with an interface, development | 1.8 ns | 0.8 ns |

What made the difference: only what we use is compiled; every wrapper is inlined into its caller, so nothing of
`src/Win32` is compiled on its own; an error fits in a register; the table's address is read in a way that needs no checks in
development builds. What is left is the compiler checking the declarations, about 2 s of processor time. Fewer derived traits
would shorten that, but crates rely on them.
