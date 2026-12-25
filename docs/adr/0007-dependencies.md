# ADR 0007 — Our own code instead of outside crates

Status: accepted (2026-12-25). Changes [ADR 0004](0004-rust-engine-direct3d12.md), [ADR
0005](0005-game-architecture.md) and [ADR 0006](0006-content-tools-and-remastered-world.md) where they name crates or say
where `unsafe` is allowed.

## Context

Any package on crates.io can be taken over. Its build script and its macros then run with full access on the PC of
everybody who builds the engine, and its code ends up on every player's PC. A small engine already pulled in 92 packages,
most of them for things we use one per cent of.

## Decision

1. **`Cargo.lock` names no package from a registry.** That covers normal, development and build dependencies and macros. A
   test in `xtask` fails when one appears; until the last one is replaced it holds a list of what is left.
2. **What we need, we write,** fitted to our use:

   | Need | Where |
   |---|---|
   | vectors, rotations, matrices | `ke-math` |
   | log | `ke-log` |
   | worker threads, scoped tasks | `ke-jobs` |
   | description of types, JSON, binary form, derive macro | `ke-reflect`, `ke-reflect-derive` |
   | MCP server, command line | `ke-tools` |
   | window, input, controllers, sound device, folders, watching files | `ke-platform` |
   | code pages, SHA-256, archives, textures | `ke-formats` |
   | MP3, mixer, reverberation | `ke-audio` |
   | movies | `ke-movie` |
   | meshlets | `ke-assets` |

3. **A fork is the exception,** for code that makes no sense to write again. It lives in `forks/<name>`, cut down to what we
   use. Before it is used, somebody reads every line that stays, looking for harm and for faults, and it is profiled and
   optimised. Its `NOTES.md` names origin, version, checksum and licence, what was read, what was removed, and what got
   faster, with numbers. The first fork is Microsoft's `windows` crate: generated bindings of Direct3D and Win32, reduced to
   the calls we make and checked against Microsoft's headers.
4. **`unsafe`** is allowed in `ke-gpu`, `ke-platform`, `ke-jobs`, forks and `*-sys` crates, behind safe interfaces, and nowhere
   else.
5. **C and C++ libraries** stay the exceptions of ADR 0004: DirectStorage and AMD's FSR SDK, each pinned by version and
   hash. FFmpeg's Bink decoder is no longer one: `ke-movie` decodes the movies of both games as the original's own library
   does, picture for picture. meshoptimizer isn't needed for the original's small meshes: our own code cuts them into
   meshlets. Stage R4 decides again for geometry with continuous detail.
6. **Tools are not part of the engine.** The Rust toolchain, DirectX packages and GitHub's own actions are pinned; no other
   actions run.
7. Crates that the other ADRs name for later (AccessKit for screen readers, Rapier for physics) fall under the same rule:
   ours, or a fork.

## Consequences

- More to write and to test. In return the engine builds without a network, quickly, and everything in it can be read here.
- The launcher in `launcher/` has a workspace of its own and still uses GPUI with its many packages. TODO.md holds the
  question of what replaces it.
