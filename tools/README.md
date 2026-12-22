# Tools

Local, read-only-against-the-game tooling for the KotOR interoperability program.
Nothing here redistributes game assets or decompiled code. Generated data goes under
`artifacts/` and is gitignored.

## Built here

| Tool | Purpose | Usage |
|---|---|---|
| `inventory/kotor_inventory.py` | KEY/BIFF/RIM inventory, per-BIF reconciliation, manifest hashes | see below |
| `inventory/resource_probe.py` | Reads payload magic per resource type; produces the verified type table | `python tools/inventory/resource_probe.py --game-dir <install>` |
| `inventory/pe_summary.py` | PE32 headers, sections, imports, hashes for provenance | `python tools/inventory/pe_summary.py <exe>` |
| `inventory/kotor_types.py` | Observed resource type table with confidence and evidence | imported by the inventory tool |
| `ghidra/ExportFunctionInventory.java` | Exports every Ghidra function to JSONL (optionally pseudocode) | see Ghidra section |
| `analysis/extract_actions.py` | Extracts `nwscript.nss`, parses hex + decimal table writes, writes the complete 772/772 action map and dispatcher metadata | `python tools/analysis/extract_actions.py --game-dir <install>` |
| `formats/tlk.py` | TLK V3.0 reader/validator (49,265 entries verified) | `python tools/formats/tlk.py <dialog.tlk> --check` |
| `formats/gff.py` | Read-only GFF V3.2 probe: structs/fields/lists, single-field struct rule, structural checks; validates IFO/GIT/ARE | `python tools/formats/gff.py <file.git> --check --root --entries` |
| `formats/two_da.py` | 2DA V2.b/V2.0 parser; validates all 209 shipped tables | `python tools/formats/validate_two_da.py --game-dir <install>` |
| `formats/test_gff_types.py` | Synthetic GFF tests (all types, malformed inputs, slot ordering) | `python -m unittest discover -s tools/formats -p test_gff_types.py -v` |
| `resources/kotor_archive.py` | ERF/MOD/SAV, RIM, BIFF and KEY readers; deterministic fixture writers | imported by save/VFS tools |
| `resources/kotor_gff_write.py` | GFF V3.2 writer and semantic re-serializer | `python tools/resources/kotor_gff_write.py roundtrip IN.gff OUT.gff` |
| `resources/kotor_save.py` | Save-folder parser/validator and structural writer; refuses writes inside an install | `python tools/resources/kotor_save.py validate "<slot>"` |
| `resources/kotor_vfs.py` | Five-pass VFS resolver with traces and shadowed hits | `python tools/resources/kotor_vfs.py resolve <install> <resref> <type>` |
| `resources/build_dynamic_probes.py`, `resources/vfs_measure.py` | Build expected-lookup manifests and compare Frida hook logs | see `docs/recon/08_VFS_DYNAMIC.md` |
| `tests/run_all.py` | Runs the tools/tests and tools/vm/tests suites and writes a JSON report | `KOTOR_GAME_DIR=<install> python tools/tests/run_all.py` |
| `mod/kotor_windowed_1280.py` | Clean-room 1280×720 windowed patch for a user-owned 1.0.3.0 `swkotor.exe`: resolution validation, tooltip and HUD 720 branches; apply/revert/check with hash guard | `python tools/mod/kotor_windowed_1280.py --exe <swkotor.exe> --check` |
| `geometry/probe.py` | Parse m01aa LYT/WOK/MDL/PTH/IFO/GIT and print check values | `KOTOR_AREA_DIR=<flat-area-dir> python tools/geometry/probe.py` |
| `geometry/preview.py` | Top-down SVG/JSON/Markdown preview with 45 self-checks | `KOTOR_AREA_DIR=<dir> KOTOR_PREVIEW_OUT=<out> python tools/geometry/preview.py` |
| `harness/offscreen.py` | Legacy window-parking helper; does not establish isolation | See dynamic harness safety; not required for an approved foreground test |
| `harness/install_guard.py` | Legacy auto-restoring config watcher | Do not run; use read-only sentinel checks instead |
| `install/install_validate.py` | Read-only install detection/validation without the executable | `KOTOR_GAME_DIR=<install> python tools/install/install_validate.py` |
| `install/cache_profile.py` | Build/verify an external content-addressed dataset cache profile | `python tools/install/cache_profile.py build --out artifacts/cache/profile.json` |
| `evidence/ledger.py` | SQLite artifact/function/action/resource/claim ledger and coverage view | `python tools/evidence/ledger.py init` then `status` |
| `inventory/resource_coverage.py` | Sprint 1 G1 ledger: every shipped resource typed/hashed/validated, zero unhandled types | `python tools/inventory/resource_coverage.py --game-dir <install>` |
| `formats/validate_all.py` | Sprint 1 format matrix driver: all parsers + byte-identical round-trips (GFF/2DA/TLK/ERF/RIM/BIF/KEY) | `python tools/formats/validate_all.py --game-dir <install>` |
| `formats/lyt.py`, `wok.py`, `bwm.py`, `pth.py`, `vis.py`, `mdl.py` | LYT/WOK/BWM/PTH/VIS/MDL-MDX readers (wire layouts per `docs/recon/15`, `19`) | imported; see `docs/recon/18_FORMAT_MATRIX.md` |
| `formats/tpc.py`, `txi.py`, `dds.py`, `tga.py`, `ssf.py`, `lip.py`, `gui.py`, `bik.py`, `wav.py`, `mp3.py` | Texture/audio/movie/GUI container readers + validators | same |
| `formats/two_da_ascii.py`, `formats/tlk_write.py` | 2DA V2.b (incl. NUL variant) byte-identical writer + ASCII V2.0 writer; TLK V3.0 writer | `docs/recon/18_FORMAT_MATRIX.md` |
| `mapcompile/` | Sprint 1 map compiler: 117-area loader + hard-fail validator (R1–R6) + frozen coordinate contract; `--profile retail` for shipped triage, `--profile strict` as the new-content gate | `python -m tools.mapcompile.compile --profile retail --game-dir <install>`; `docs/recon/19_MAP_COMPILE.md` |
| `scripts/` | NCS codec, action table/usage, decompile status, NSS pairing corpus ledger | `docs/recon/20_SCRIPT_CORPUS.md` |
| `resources/kotor_save_parity.py` | Retail save byte-parity layer: verbatim re-encode + fully byte-identical from-scratch writer (GFF row/fidx layout) | `docs/recon/21_SAVE_BYTEPARITY.md` |
| `harness/sprint1_probes.py`, `sprint1_dynamic_run.py`, `sprint1_hooks.js` | Consent-gated dynamic probe harness (one owned game instance; install sentinels); `SP1_HARDWARE=1` / `SP1_PROFILE` select a non-Mesa profile copy | `docs/recon/22_DYNAMIC_P1.md` |
| `harness/thumb_shim.py` | Clean-room F4 save-thumbnail shim: nearest-neighbour resampler + 24-bpp TGA writer, matched by the Frida hook replacing `0x45dad0` | `python tools/harness/thumb_shim.py --out <Screen.tga>` |
| `scripts/residuals.py` | Machine-readable Sprint-1 residual disposition: G1 closed, P3/P4/P5 ownership for compiler-limited recompiles, unused actions, live runs, thumbnail, minimap | `python -m tools.scripts.residuals --corpus ... --usage ... --out ...` |
| `viewer/` | Tools-side textured area renderer + `.gui` screen renderer (pure-Python PNG) | `docs/recon/24_VIEWER.md` |

```bash
python tools/inventory/kotor_inventory.py \
  --game-dir "<KOTOR_INSTALL>" \
  --out artifacts/inventory.json
```

## Dynamic harness safety

Keep the game windowed (`FullScreen=0`), with an explicit profile-local working directory and one
owned instance. Preserve downloaded/original saves; create a new test slot rather than overwriting.

**Display consent:** without explicit foreground permission, verify isolated virtual-screen execution
before launching. Parking at `-32000` on the interactive desktop is not isolation. If the user
explicitly authorizes a focused main-screen test, normal game-window activation/restoration/focus
(including `SetForegroundWindow`) and normal UI input are allowed for that test; no virtual screen
or offscreen launcher is required. Do not repeatedly reclaim focus.

Capture only the identified game window, never the whole desktop or unrelated apps. Check that a
capture belongs to that window; do not substitute an occluded desktop-region screenshot. Prefer the
normal game UI before speculative input/native-call instrumentation.

`harness/offscreen.py` is a legacy helper, not a proof of isolation; its interactive fallback and
process-name-wide parking/watch modes must not be used for an unattended isolation claim.
`harness/install_guard.py` automatically overwrites changed settings and must not be used for these
runs. Monitor installation hashes read-only and stop on drift; control only identity-verified owned
processes. Historical offscreen instructions do not override the user's current display consent.

## Ghidra

- Installed: Ghidra 12.1.4 at `<GHIDRA_INSTALL>` (Ghidra 12.1.4 PUBLIC used in this program).
- **Pinned JDK 21:** Temurin `21.0.12.1+1` at `tools/jdk21/jdk-21.0.12.1+1`
  (`java.exe` verified; gitignored). Archive SHA-256
  `f9d6e191ab098c0d416e7d588a24420a8621cd2f4720dab2459b8b7b2d2d8b4e`. Use it for reproducible
  headless runs; the initial import used JDK 25.
- Fresh project (artifact of record): `artifacts/ghidra/kotor.gpr`.
- The older Ghidra program with a `.bind` section and SHA-256 `34e6d971…` is a different build and
  is discarded.

Export after analysis:

```bash
cd "<GHIDRA_INSTALL>/support"
./analyzeHeadless.bat "<PROJECT_ROOT>/artifacts/ghidra" kotor \
  -process swkotor.exe -noanalysis \
  -scriptPath "<PROJECT_ROOT>/tools/ghidra" \
  -postScript ExportFunctionInventory.java \
  "<PROJECT_ROOT>/artifacts/ghidra/functions.jsonl"

# add --decompile as the second script argument for pseudocode + hashes
```

### Action coverage pass

`DefineActionHandlers.java` defines the dispatcher and the 440 `LAB_` action-handler targets on a
**copy** of the project, decompiles them, and writes `coverage.json`, `audit.tsv`, and
`new_functions.jsonl`. `VerifyActionHandlers.java` reopens the copy and re-checks entries, names,
comments, bodies, terminal instructions, and sample pseudocode. `ProbeActionHandlers.java` is the
read-only audit helper.

Result: 440 handlers + dispatcher created and decompiled (441/441, 0 failures). The copy has 9,057
internal functions (8,616 baseline + 441) plus 350 external imports (9,407 total function-manager
count). The original project and baseline export remain untouched.

A second pass (`RenameActionHandlers.java` / `VerifyRenamedHandlers.java`, also in this directory)
renamed the remaining 125 pre-existing `FUN_` handler targets to `ACT_<id>_<name>` and attached
shared-action comments. Validation: 565/565 targets named once, 772/772 actions mapped, dispatcher
present, 8,616 baseline functions retained, and 125/125 re-decompiled with matching hashes.

Java scripts are compiled into a shared cache; use one JDK per cache (a class compiled by JDK 25
cannot load under JDK 21). The pinned analysis runtime is JDK 21, but an existing JDK 25-compiled
script must be recompiled or run under JDK 25.

### v4 full export

`artifacts/lanes/engine-semantics/export-v4/` (untracked) is one read-only headless pass on a
verified copy of the closed classification project. It exports all 10,849 internal functions
(10,849 decompiled, 0 failures) plus 350 external symbols, with assembly, body, and pseudocode
SHA-256 per row; bodies total 3,101,994 B and 924,820 instructions. `manifest.json` pins the
Ghidra/JDK/script hashes and the source/copy trees; `reconciliation.md` records 0 missing/extra/
duplicate/exact-range-overlap rows and the four stale classification size fields. The evidence
ledger imports the v4 IDs at 10,849/10,849 coverage (441 duplicate handler rows were verified
in-body and removed after a database backup).

Upgrade target: Ghidra 12.2 once verified (CVE-2026-100503 affects ≤12.1.4).

## Hydralysis + Hydra Engine (shared warm analysis engine)

Since 2026-12-17 the agents (Claude Code, Devin, Vibe) use **Hydralysis 0.10.0**, one executable at
`C:/dev-overflow/hydra/bin/hydralysis.exe` (**22 tools**, catalog epoch **8**), with Hydra Engine 12.3-hydra.8 from
`C:/dev-overflow/hydra/backends`. Their MCP entries set `HYDRALYSIS_ROOT` to `tools/hydra-root` and
`HYDRALYSIS_CONFIG` to `tools/hydra-root/hydralysis.local.json`, which names that engine. Verify with those two
variables set: `hydralysis.exe backend inspect` reports `ready: true`.

The 0.8.0 Python install below stays because `tools/harness/s4_trace_*.py` import its `hydralysis` package. It was
updated 2026-11-02 (`docs/recon/40_HYDRA_UPGRADE.md` records the before/after and the Sprint 0–3 impact check):

- **Hydralysis v0.8.0** (`github.com/RusticStack/Hydralysis`, tag `v0.8.0`, commit `838c9bf`,
  MIT): checkout at `tools/hydralysis/` (gitignored), editable-installed into `tools/.venv/`
  (gitignored). CLI/MCP: `tools/.venv/Scripts/hydralysis.exe` (**21 tools**, including the new
  semantic `trace` tool; `rusticre` alias also installed). MCP catalog epoch **5** — restart
  the MCP harness once to load the new catalog.
- **Hydra Engine 12.3-hydra.6** (`github.com/RusticStack/hydra-engine`, tag `v12.3-hydra.6`,
  Apache-2.0, Ghidra 12.3 DEV fork, headless only): installed by `hydralysis backend install`
  into `tools/hydra-root/backends/hydra-12.3-hydra.6` (engine) and
  `.../hydra-client-12.3-hydra.6` (Python client), SHA-256-verified against the release
  `SHA256SUMS` before extraction. JDK: Eclipse Adoptium `jdk-25.0.4.101-hotspot` (found by
  `backend install`; JDK 25+ required).
- Data root (engines, daemon state, jobs, evidence): `tools/hydra-root/` (gitignored), pinned in
  `%LOCALAPPDATA%\Hydralysis\hydralysis.local.json` via `python -m hydralysis.environment init`,
  so every harness launch resolves the same root; also set as `HYDRALYSIS_ROOT` in the MCP env.
- Vibe MCP server `hydralysis` (now the 0.10.0 executable, stdio `hydralysis.exe mcp`, tools
  `mcp__hydralysis__*`) in `~/.vibe/config.toml`; skill `hydralysis` installed at
  `~/.vibe/skills/hydralysis/SKILL.md` from the checkout.

Verify:

```bash
tools/.venv/Scripts/hydralysis.exe backend inspect        # ready: true, engine 12.3-hydra.6 pinned
tools/.venv/Scripts/hydralysis.exe backend status         # daemon running, protocol 3
tools/.venv/Scripts/hydralysis.exe call backend --args '{"action":"status"}'
```

Notes: Hydralysis runs Hydra Engine only; the ambient `GHIDRA_INSTALL_DIR` (stock Ghidra 12.1.4)
is ignored and reported under `ignored` by `backend inspect`. The new semantic trace tool is
`hydralysis call trace --args '{"action":"status"}'` on the CLI (MCP tool `trace`); it needs a
build-bound trace profile and a runtime capture or an imported TRACE-1 JSONL, and it reports
coverage gaps rather than treating absence as proof. The stock-Ghidra project of record
remains `artifacts/ghidra/kotor.gpr`; adopt it in place with
`hydralysis prepare --adopt artifacts/ghidra --exe <install>/swkotor.exe --target kotor` when a
warm target is needed (a Hydra-saved project cannot be reopened by Ghidra ≤12.2). The data root is
on NTFS, so `fork_project` copies instead of block-cloning (warning `root_not_cow`).

## Planned external toolchain (licenses matter)

| Tool | Use | License / rule |
|---|---|---|
| [Kaitai Struct](https://kaitai.io/) + [OpenKOTOR/bioware-kaitai-formats](https://github.com/OpenKOTOR/bioware-kaitai-formats) | Format specifications and generated parsers | MIT; attribution required |
| [PyKotor](https://github.com/OpenKOTOR/PyKotor) | Test oracle / CLI extraction | LGPL-3.0+; do not copy into the engine |
| [xoreos-tools](https://github.com/xoreos/xoreos-tools) | Independent parser/NCS oracle | GPL-3.0; external process only |
| [kotorblender](https://github.com/seedhartha/kotorblender) | MDL/MDX/LYT/PTH asset authoring | GPL-3.0; external tool |
| DeNCS / NCSDecomp | NCS decompiler (best current source coverage) | BSL 1.1; offline oracle only, never shipped |
| xoreos-tools `ncsdis` / PyKotor | NCS disassembly, VM validation, compile | GPL-3.0 / LGPL-3.0+; external tools |
| FFmpeg | Bink 1 decode for movies | LGPL/GPL build; dynamic external use |
| SDL3 | Platform, window, input, audio | zlib |
| Vulkan SDK + VMA + glslang/SPIRV-Cross | Primary RHI and shader toolchain | Apache-2.0 / MIT |
| Dear ImGui | Debug/inspection UI | MIT |
| SQLite | Evidence/coverage store | Public domain |
| Frida, MinHook, x32dbg, apitrace, Mesa | Dynamic analysis, hooks, GL capture | LGPL / BSD / MIT; analysis only. RenderDoc is not usable for this legacy GL path; use a 32-bit apitrace build and Mesa llvmpipe as reference |
| CMake, Ninja, Python, vcpkg | Build/tooling | permissive |

Rules:
- Prefer MIT/Apache components in shipping code; GPL/LGPL tools run as external binaries for
  validation only and are never linked into the engine.
- No game assets, dialogue text, extracted meshes, or decompiled pseudocode are committed.
- Every external tool version is pinned in `docs/TOOLCHAIN.md` with source URL and hash.
