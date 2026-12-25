# 40 - Two analysis projects for swkotor.exe

For build SHA-256 `0290889e0cea6ebc00021c1bdb945704fc4c45afaf7fcebabb0e82ba674437e6` (image base `0x400000`) the two
Ghidra projects define different function sets:

| target | internal functions | where |
|---|---:|---|
| `kotor` (stock adopted project) | 8,616 | `artifacts/ghidra/kotor.gpr` |
| `kotor-v4` | 10,849 | `artifacts/lanes/engine-semantics/export-v4/project` |

The 2,233 entries only `kotor-v4` has are pointer-created entry points (1,005 vtable methods, 440 action handlers,
15 thunks, CRT and other engine code), not missing bytes. A query for one of them, such as the dispatcher `0x0052c0d0`
or the supermodel query `0x00484d20`, has to run on `kotor-v4`.
