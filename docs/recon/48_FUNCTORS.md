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

In NWScript object id 0 is `OBJECT_SELF` and `0x7F000000` is `OBJECT_INVALID`. `AssignCommand(target, closure)` runs
the closure with `target` as self.

The corpus runners keep `OBJECT_SELF` resolution and `ActionWait` continuations off (`ActionWait` blocks the script),
so that their results match the Python oracle. The game itself writes pending
timers and closures to its saves (`engine/src/game/WorldPersistence.cpp`).
