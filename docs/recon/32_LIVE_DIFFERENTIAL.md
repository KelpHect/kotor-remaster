# 32 - ExecuteCode and action dispatch on the live game

Build SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6`.

| item | address | observed |
|---|---|---|
| `ExecuteCode` | `0x005d2bd0` | thiscall `(vm, int* ip, byte* program, int length)`; VM fields `+0x1ac` SP, `+0x1b0` BP, `+0x1b8` type array, `+0x1bc` value array |
| action dispatcher | `0x0052c0d0` | action-table vtable `0x007450e4` slot `+8`; calls `handler(id, arg)` or returns `-2002` |
| VM vtable | `0x0074c4fc` | first live `ExecuteCode` object; one virtual slot `0x005d4c10` |
| action-table initializer | `0x0054c960` | allocates `0xC10` = 772 x 4 and writes the table |
| queued-command runner | `0x005d45d0` | pushes a script frame, stores the command arguments and calls `0x005d4270`, which calls `ExecuteCode` |

- The program pointer the engine passes excludes the 13-byte NCS header, and action IPs are relative to the body.
- String cells are `{char* data; int length}`, with the NUL terminator counted in the length.
- An action's return takes 3 cells for a vector, none for void and 1 for everything else.
- `SAVEBP` sets `BP = stack size - 1` (the pushed saved-BP cell): the first live action showed `SP=191, BP=190`.
- String comparison is case-insensitive (`"carth"` equals `"Carth"`).

`tools/harness/live_hooks.js` captures each program, its entry IP, stack and BP, and every action's stack before and
after. `tools/vm/live_diff.py` replays a capture in the Python VM and compares action id, IP, SP, BP and stack depth:

```bash
python tools/vm/live_diff.py --events <events.jsonl> --specs <action_specs.json> --out <diff.json>
```
