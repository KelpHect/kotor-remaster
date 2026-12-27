# The Rust engine

[ADR 0004](../docs/adr/0004-rust-engine-direct3d12.md) has the table of crates, [ADR 0005](../docs/adr/0005-game-architecture.md)
the game side and [ADR 0006](../docs/adr/0006-content-tools-and-remastered-world.md) content and tools.

## Build and test

```bat
cargo xtask sdk
cargo nextest run --workspace
cargo nextest run --workspace --run-ignored all
```

Set `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld.exe` before the first build: the linker that comes with Rust takes a
fraction of the time that Microsoft's needs, and there are more than a hundred programs with tests to link.

The first command fetches the DirectX packages. The second runs every test that needs no game files; GitHub runs the same
ones for every push. The third adds the tests that read the games. They need `KOTOR_INSTALL` and `KOTOR2_INSTALL` set to the
two install folders, which are only read.

## Run

```bat
cargo run -p ke-engine
cargo run -p ke-engine -- --help
```

So far it finds the installed games, plays their first movies, opens the main menu with its options, and starts a new game in
the first module: the keys W and S walk, A and D turn the camera, Control lets the mouse turn it, F4 saves and F5 loads.
Settings, saved games, the log `engine.log` and everything else that it writes lie in `%LOCALAPPDATA%\kotor-remaster`, or in the folder of `--data`. When
the program fails, it leaves a folder in `crashes` beside the log: a report, after a failure in native code a small dump, and
after a hang of the graphics card a DirectX dump file for PIX.

- `--software --validate --hidden --frames 100` draws on the processor with every check on. New GPU work runs like this first.
- The last line of the log tells how evenly the frames came. With `--full-screen --cap 100 --frames 500` it also tells
  whether a variable refresh rate works: the display then refreshes every 10 ms, too.

## Look into the engine

`ke` gives commands to the engine and prints the answers as JSON. By itself it starts an engine without a window for each
call. One that stays keeps an open game between calls:

```bat
cargo build -p ke-engine -p ke-tools
target\debug\ke describe
start /b target\debug\ke-engine --serve --tools
target\debug\ke --running open C:\Games\swkotor end_m01aa
target\debug\ke --running advance 300
target\debug\ke --running parts world objects.all
target\debug\ke --running change world objects.all[30].hit_points 7
target\debug\ke --running undo
target\debug\ke --running quit
```

The screens work the same way, with a window (`ke-engine --tools`) or without one:

```bat
target\debug\ke --running screens
target\debug\ke --running press BTN_OPTIONS
target\debug\ke --running window_picture C:\Temp\options.png
```

With `--remaster` the engine draws the Remaster in place of the original's picture. What changes in the folder `content` shows
at once, whether a person edits a file or a tool gives a value:

```bat
start /b target\debug\ke-engine --tools --remaster
target\debug\ke --running enter manm26ac
target\debug\ke --running water
target\debug\ke --running change_water bodies[1].exposure 0.5
```

`ke describe NAME` describes a command, a target or a type with units and allowed values. `ke mcp` serves the same commands
to an agent. A new command is a function with a documentation comment in the `#[commands]` block of its part of the
engine; `ke_reflect::Commands` has an example.

## Rules

- A crate depends only on crates below it in the table of ADR 0004.
- `unsafe` belongs in the crates that [ADR 0007](../docs/adr/0007-dependencies.md) names.
- A Windows function, type or constant that no crate used before: write the code, then run
  `python tools/windows/bindings.py` ([notes](../forks/windows/NOTES.md)).
- A test that reads a game is marked `#[ignore = "needs KOTOR_INSTALL"]` (or `KOTOR2_INSTALL`), so that a run without the
  games says what it left out.
- Test files are made in code. Game data, texts of the games, saves, pictures and decompiled code never enter the
  repository.
- A rule taken from the original names the executable and the address where it was read: `K1 0x00563200`. Without an
  address it is an assumption, and the comment says so.
- In `ke-game`, `ke-rules` and `ke-script` the result depends only on the starting state, the inputs and the random seeds:
  no clock, no threads, no order of a hash map, 32-bit floats.
