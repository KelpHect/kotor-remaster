# The simulation

One call of `step` brings a `World` forward by 1/60 s. [ADR 0005](../../docs/adr/0005-game-architecture.md) has the
reasons for its shape. The order of everything within a step is the original's server loop (K1 `0x004babb0`,
`0x004b0b70`); `turn.rs` and `event.rs` hold it.

## Words

| Word | Means |
|---|---|
| action | a function that scripts call, such as `GetDistanceBetween`. `ke_script::Action` lists them |
| handler | the Rust function that does what an action asks for |
| task | an entry of an object's queue. Scripts call it an action too: `ActionWait` adds one |
| event | something that happens to an object at a set time: a delayed piece of a script, a signal, its end |
| signal | an event that an object hears of and answers with its own script |
| hook | an occasion for such a script, such as the heartbeat |
| turn | what an object does on its own in a step |

## Parts of the world

`World` (`world.rs`) only lists the parts. Each one is plain data in the module of its family. A function takes the parts
it needs: `fn enter(objects: &mut Objects, party: &Party)`. Only code that runs scripts takes the whole `Ctx`.

| Family | Files | State |
|---|---|---|
| objects | `object/` | `Objects`, with the orders by tag, type and place |
| area and module | `area.rs` | `Area`, `Module` |
| time and order | `clock.rs`, `turn.rs`, `event.rs`, `task.rs` | `Clock`, `Turns`, `Events`, `Object::tasks` |
| awareness | `ai/` | `Creature::routine` |
| party | `party.rs` | `Party` |
| campaign variables | `globals.rs` | `Globals` |
| random numbers | `random.rs` | `Streams` |

`Content` is what the files of the game say. It is in memory before a step needs it and never changes during one.
`Output` is what a step tells the rest of the program.

## How to

**Change two objects.** Look at both, decide, then write. `object/mod.rs` has an example that compiles.

**Add a handler.** Write an ordinary function and register it in the same file. The parameters are the action's:

```rust
table.add(Action::GetDistanceBetween, get_distance_between);

fn get_distance_between(ctx: &mut Ctx<'_>, a: ObjectId, b: ObjectId) -> f32 { … }
```

A test compares every handler with the declaration of its action in both games. `table.k1` and `table.k2` take handlers
that differ. A parameter that only K2 has is an `Option`. A result of `Option` or `Result<_, Fault>` works too: `None` is
the original's empty answer, a fault ends the script. An object that is gone is no fault; the original gives a default.

**Add a field.** Put it into the struct of its family. An object's tag, type and position can only be changed through
`Objects`, because its lists depend on them.

**Add a family.** A module with its state, its rules and a `register` for its handlers; one line in `World` and one in
`register` of `lib.rs`.

**Add a command.** A variant of `ke_frame::Command` and its line in `step.rs`.

**Add a type of content.** Implement `Resource` for it.

**Write a test.** `tests/common` builds worlds and scripts in code: place objects, give them hooks, make steps and compare
which scripts ran. A test with the files of a game is marked `#[ignore = "needs KOTOR_INSTALL"]`.

## Rules

- No clock, no threads, no `HashMap`, no order that depends on an address. Random numbers come from the stream of the
  family.
- A rule from the original names the address where it was read. Without one it is an assumption, and the comment says so.
- State is plain data: no references, no closures, no shared cells.
