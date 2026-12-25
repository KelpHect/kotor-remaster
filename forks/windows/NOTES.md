# windows: the bindings our crates use

A cut-down replacement for Microsoft's crate `windows` and the crates it pulls in. The paths are the same:
`windows::Win32::Graphics::Direct3D12::...`, `windows::core::{Interface, PCWSTR, w}`. It has no dependencies, build
script, macros of the kind that run at build time, or cargo features: a crate says `windows.workspace = true` and nothing
more.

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
  `tools/windows/bindings.py`, and only the name is written.
- a C++ error about an unknown name: the header that declares it is missing from `HEADERS` in `tools/windows/headers.py`.

A method that no crate calls has no wrapper, and its slot in the table is a plain number.

## Origin

| | |
|---|---|
| Source | https://github.com/microsoft/windows-rs, tag 101, `ac9f713f12ba61f08ad93636c7b5d602988b8320` |
| Package | `windows` 0.101.0 from crates.io, SHA-256 `fa86febe1d5f623619e56067e9c6f84c368cf94f9f36df738875a0dc5affd752` |
| Licence | MIT or Apache-2.0, texts beside this file |

- `src/Win32` is written by the tool from that package. No code is copied: the tool takes names, types and numbers apart,
  writes them again from a few shapes, and stops at anything of another shape.
- `src/core` is written by us after reading windows-core, windows-result, windows-strings and windows-link 0.101.0.
