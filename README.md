<p align="center">
  <img src="docs/brand/icon.png" width="128" height="128" alt="Pixel-art Revan mask framed by a dark hood with red rim lighting">
</p>

<h1 align="center">Clean-room Interoperability Engine</h1>

<p align="center"><b>An unofficial, clean-room engine that runs your own copy of Knights of the Old Republic.</b><br>
Reads a legally acquired install in place, no game assets shipped, no original executable required.</p>

<p align="center"><sub>Unofficial and non-commercial. Not affiliated with or endorsed by BioWare, Electronic Arts,<br>
Lucasfilm, or Disney. The names and the game belong to their owners.</sub></p>

<p align="center">
  <img src="docs/brand/banner.png" width="100%" alt="Unofficial Clean-room Engine: bold gold lettering over an original pixel-art Taris skyline, with Revan's hooded mask and a glowing red lightsaber">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-2A2A30?style=flat-square" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/C%2B%2B-23-1779E1?style=flat-square" alt="C++23">
  <img src="https://img.shields.io/badge/SDL-3-2A2A30?style=flat-square" alt="SDL3">
  <img src="https://img.shields.io/badge/Vulkan-1.4%20%2B%20GL%204.5-2A2A30?style=flat-square" alt="Vulkan 1.4 and OpenGL 4.5">
  <img src="https://img.shields.io/badge/license-not%20yet%20selected-2A2A30?style=flat-square" alt="License not yet selected">
</p>

## What it is

This is not a graphics mod or a wrapper around the original game: the engine replaces
the original executable with independently written code while leaving the game data
untouched. It implements the game's file formats, scripting, dialogue and gameplay
systems so the original content runs on a new runtime.

The goal is faithful KotOR gameplay, with an optional modern presentation path.

## Getting started

You need a legally acquired **KotOR 1.0.3.0** install (Steam or GOG). Build the engine,
then point it at the install:

```bat
cd engine
scripts\configure.bat msvc-release
scripts\build.bat msvc-release

build\msvc-release\kotor_engine.exe --install "D:\path\to\swkotor" --new-game
```

`--install` defaults to `KOTOR_INSTALL` or the Steam path if it finds one. Useful flags:
`--vulkan` / `--gl`, `--module <stem>`, `--third-person`, `--chargen`, `--playthrough`.
Full build, test and flag reference: [`engine/docs/BUILD.md`](engine/docs/BUILD.md).

### The Rust engine

The engine is being rewritten in Rust on Direct3D 12 ([why and how](docs/adr/0004-rust-engine-direct3d12.md)). It lives in
`crates/`, needs Rust and a DirectX 12 Ultimate graphics card, and doesn't run the game yet; everything below describes the
C++ engine in `engine/`.

```bat
cargo xtask sdk
cargo test --workspace
```

## What it does

- **Reads the real game data.** BIF/RIM/ERF archives, KEY index, TLK strings, GFF, 2DA,
  NCS scripts, MDL/MDX models, walkmeshes — resolved through a five-pass VFS with
  Override/mod precedence and TSLPatcher-style 2DA merges.
- **Runs the game.** A native NCS VM executes every shipped script; the d20 systems
  layer covers combat, Force powers, feats, skills, alignment, factions, merchants,
  encounters, companions and journal.
- **Presents it.** SDL3 platform with a Vulkan 1.4 primary renderer and an OpenGL 4.5
  reference backend; all 86 GUI screens, 61 Bink movies, viseme-driven facial rig and
  a 48 kHz four-bus audio mixer.
- **A Classic path and a Remaster path.** 1:1 original behavior (including seven
  documented classic-vs-fixed bug-parity quirks) or an optional modern presentation.
- **Loads your saves.** Reads and writes original K1 save slots, with staged writes and recovery on interrupted replacement.
  KotOR 2 areas load behind a profile gate.
- **Clean-room verified.** 10,849 functions decompiled, the full script corpus decoded,
  and a semantic differential run against recorded retail traces.

## Documentation

- [Campaign plan](plan.md) and [open work](TODO.md) — playability criteria and remaining routes
- [`docs/MASTER_PLAN.md`](docs/MASTER_PLAN.md) — scope, strategy and architecture
- [`docs/K1_PLAYABILITY.md`](docs/K1_PLAYABILITY.md) — current playable surface, stability checks and remaining gaps
- [`engine/docs/BUILD.md`](engine/docs/BUILD.md) — build, run and test
- [`docs/MODDING_API.md`](docs/MODDING_API.md) — mod package layout, load order and loader API
- [`tools/README.md`](tools/README.md) — the reverse-engineering tooling
- [`docs/adr/`](docs/adr/) — architecture decisions (runtime, coordinates, distribution, the Rust and Direct3D 12 rewrite)

## Legal and scope

This is an unofficial, non-commercial interoperability and research project. It is not
affiliated with or endorsed by BioWare, Electronic Arts, Lucasfilm, Disney, or any
platform holder. No game assets, extracted data, save files, or decompiled program text
are committed here. The header illustrations are original pixel art drawn for this
project with Agent Art, not extracted game assets or official branding. The depicted
characters and setting belong to their respective owners.

You must supply your own legally acquired game installation. The project does not
implement DRM, license checks, or ownership verification. External GPL/LGPL tools are
used as independent oracles or authoring tools only; their code is not linked into the
engine. A project license has not been selected yet; no license is granted until one is
added. Nothing in this repository is legal advice.

## Contributing

Evidence first: claims about the binary or formats must cite a build hash, an
address/offset, and tool/test evidence. Keep game-derived artifacts out of commits, and
keep implementation code independent of GPL prior-art source.
