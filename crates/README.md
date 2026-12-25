# The Rust engine

[ADR 0004](../docs/adr/0004-rust-engine-direct3d12.md) has the table of crates, [ADR 0005](../docs/adr/0005-game-architecture.md)
the game side and [ADR 0006](../docs/adr/0006-content-tools-and-remastered-world.md) content and tools.

## Build and test

```bat
cargo xtask sdk
cargo nextest run --workspace
cargo nextest run --workspace --run-ignored all
```

The first command fetches the DirectX packages. The second runs every test that needs no game files; GitHub runs the same
ones for every push. The third adds the tests that read the games. They need `KOTOR_INSTALL` and `KOTOR2_INSTALL` set to the
two install folders, which are only read.

## Rules

- A crate depends only on crates below it in the table of ADR 0004.
- `unsafe` belongs in `ke-gpu` and in the `*-sys` crates.
- A test that reads a game is marked `#[ignore = "needs KOTOR_INSTALL"]` (or `KOTOR2_INSTALL`), so that a run without the
  games says what it left out.
- Test files are made in code. Game data, texts of the games, saves, pictures and decompiled code never enter the
  repository.
- A rule taken from the original names the executable and the address where it was read: `K1 0x00563200`. Without an
  address it is an assumption, and the comment says so.
- In `ke-game`, `ke-rules` and `ke-script` the result depends only on the starting state, the inputs and the random seeds:
  no clock, no threads, no order of a hash map, 32-bit floats.
