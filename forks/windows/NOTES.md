# windows: the bindings our crates use

A cut-down replacement for Microsoft's crate `windows` and the crates it pulls in. The paths are the same:
`windows::Win32::Graphics::Direct3D12::...`, `windows::core::{Interface, PCWSTR, w}`. There are no cargo features: a crate
says `windows.workspace = true` and nothing more.

## Using something new

1. Write the code as if the whole crate were there, with the names and signatures of `windows` 0.101
   ([reference](https://microsoft.github.io/windows-docs-rs/)).
2. `python tools/windows/bindings.py`. It scans our crates for the names they use, follows what those need, and writes
   `src/Win32`. Takes seconds.
3. Commit `forks/windows` with your change. If a rebase conflicts in `src/Win32`, take either side and run the tool again.

A method that no crate calls has no wrapper, and its slot in the table is a plain number. If the tool stops with "needs X:
write it by hand", the type belongs in `src/core`.

## Origin

| | |
|---|---|
| Source | https://github.com/microsoft/windows-rs at `ac9f713f12ba61f08ad93636c7b5d602988b8320` |
| Package | `windows` 0.101.0 from crates.io, SHA-256 `fa86febe1d5f623619e56067e9c6f84c368cf94f9f36df738875a0dc5affd752` |
| Licence | MIT or Apache-2.0, texts beside this file |

- `src/Win32` is written by `tools/windows/bindings.py` from that package. No code is copied: the tool takes names, types and
  numbers apart and writes them again from a few shapes, and stops at anything of another shape.
- `src/core` is written by us after reading windows-core, windows-result, windows-strings and windows-link 0.101.0.
