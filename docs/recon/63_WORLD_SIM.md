# World simulation layer: the script host contract

Running every script to completion does not show that scripts change the world: an action the host does not handle
returns a typed default, so quest checks read 0.

## Rules

- Game content is loaded from the user's install at runtime. Never commit or embed game assets, dialogue text or
  decompiled code. Tags, resrefs and numeric indices are allowed in test fixtures to identify an object.
- Behaviour must cite evidence. Use `tools/analysis/re_lookup.py action <name>` and
  `artifacts/game-extract/nwscript.nss`. Where the binary is ambiguous, say so in a comment rather than inventing a
  rule.
- `ActionRuntime` with no host stays as is: the VM corpus regression oracle depends on it. Live behaviour goes in the
  host layer.

## Architecture

`GameSession::action` first consults the handler table (`engine/src/game/ScriptHost.h`). Each action family registers
its handlers from its own `Script*.cpp` file. Engine values (locations, effects, events, talents) are ids into an
`EngineStore`, 0 meaning invalid. The PC and every creature are actors with a position, facing and action queue.
Per-module state is captured on leave (`ModuleSnapshot`), reapplied on re-entry and saved.

## Not met

The done criterion for this layer is a `kotor_quest_playthrough` gate: a bot using only player-level inputs (move,
talk, choose, use, attack, equip, level up) starts a new game and reaches the end, asserting journal and plot globals
at each milestone. A teleport or direct state write fails it unless listed with a reason. No such gate exists;
[64_QUEST_TRACE.md](64_QUEST_TRACE.md) proves less than this.
