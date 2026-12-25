# Recon 48 - action closures and OBJECT_SELF

Build `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

KotOR compiles an action argument as an inline closure, run later from a snapshot of the stack and BP:

```text
STORESTATE
JMP  over_the_body
<body>
RETN
over_the_body:
CONST <delay>          ; for DelayCommand
ACTION DelayCommand
```

`k_pend_time01` is a shipped example:

```text
0x2b STORESTATE 16
0x35 JMP 32
0x3b CONST 100
0x41 ACTION GetUserDefinedEventNumber
0x46 CPTOPSP -8
0x4e ACTION SignalEvent
0x53 RETN
0x55 CONST 10.0
0x5b ACTION DelayCommand
```

A closure body can itself hold a closure.

## What is kept

- `STORESTATE` has three operands: the distance to the body (0x10 in all 28,745 places of both games, over the
  instruction itself and the `JMP`), then the sizes of the global and of the local variables in bytes. The instruction
  only notes them (K1 0x005d2bd0).
- The copy is made when an action takes the closure from the stack, after the arguments above it (0x005d4380,
  0x005d28f0): the cells below the base pointer, then the cells on top. Two sizes of 0 stand for the whole stack; 1,548
  places have them. Scripts that start each other share one stack, so this copies the cells of the outer scripts too.
- A closure runs as a script of its own, with a new count of instructions (0x005d4ad0). It has no result.

## In a save

Closures wait in `Paramaters` (spelt so) of a creature's `ActionList` and in `EventData` of the `EventQueue`. Both games
write the same fields (K1 0x005d47a0 and 0x005d1d80, K2 0x00703370 and 0x006fed80) and read them back (K1 0x005d26f0, K2
0x00703530):

| Field | Type | Content |
|---|---|---|
| `CodeSize`, `Code` | INT, VOID | The whole script without the header of 13 bytes. A loaded game goes on with this copy. It reads the file by `Name` only when there is none (0x005d23e0). |
| `CRC`, `SecondaryPtr` | DWORD, INT | Always 0 |
| `InstructionPtr` | INT | Where the body starts, from the start of the code |
| `Name` | CExoString | The script |
| `StackSize` | INT | The size of the whole stack when the copy was made. Nothing reads it. |
| `Stack` | Struct | `BasePointer` (how many cells are global), `StackPointer` (how many there are), `TotalSize` (16 more) and the list `Stack` |

A cell has a `Type` (CHAR) and a `Value`: 3 INT, 4 FLOAT, 5 CExoString, 6 DWORD for an object. The types 16 effect, 17
event, 18 location and 19 talent have a struct `GameDefinedStrct` (spelt so) instead, whose id is the type - 16.

`crates/ke-script/src/save.rs` reads and writes all of it. 95 closures and 2,484 effects from six saves of the original
came back unchanged, except for `StackSize`, and the closures run from there to their end.

In NWScript object id 0 is `OBJECT_SELF` and `0x7F000000` is `OBJECT_INVALID`. `AssignCommand(target, closure)` runs
the closure with `target` as self.

The corpus runners keep `OBJECT_SELF` resolution and `ActionWait` continuations off (`ActionWait` blocks the script),
so that their results match the Python oracle. The game itself writes pending
timers and closures to its saves (`engine/src/game/WorldPersistence.cpp`).
