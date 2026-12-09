#!/usr/bin/env python3
"""Formatting and lint gate that only looks at lines you changed.

    python engine/scripts/format.py --check            # changed lines vs the merge-base with lane/integration
    python engine/scripts/format.py --check --base master
    python engine/scripts/format.py --fix              # reformat just those lines, in place
    python engine/scripts/format.py --check --only cpp # or: --only py

C++ (engine/**/*.cpp, *.h) goes through `git clang-format --diff <base>`, so engine/.clang-format applies to the
lines the branch touched and nothing else; the existing code is never reflowed, which keeps the unmerged lane
branches mergeable. Python (tools/, engine/scripts/) goes through `ruff format --range` per changed hunk, and
`ruff check` findings are reported only when they sit on a changed line. The config is ruff.toml at the repo root.

Exit status: 0 clean, 1 something to fix, 2 a tool or the base ref is missing, 77 (with --skip-if-missing) when
clang-format or ruff is not installed, which CTest reports as a skip.

The one-time whole-tree reformat is engine/scripts/reformat_all.py, run after the lane merge train has landed.
"""

from __future__ import annotations

import argparse
import fnmatch
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

REPO = Path(
    subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        cwd=Path(__file__).resolve().parent,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
)

BASE_CANDIDATES = ["lane/integration", "master", "origin/master"]
CPP_SUFFIXES = (".cpp", ".cc", ".h", ".hpp")
# Generated or vendored: never formatted. The SPIR-V headers are byte arrays emitted by glslang.
CPP_EXCLUDE = ["engine/third_party/*", "engine/build/*", "engine/src/render/Vulkan*Shaders.h"]
PY_ROOTS = ("tools/", "engine/scripts/", "docs/brand/")

SKIP = 77


def run(cmd: list[str]) -> subprocess.CompletedProcess:
    return subprocess.run(
        cmd, cwd=REPO, capture_output=True, text=True, encoding="utf-8", errors="replace"
    )


def find_tool(name: str, extra: list[str]) -> str | None:
    found = shutil.which(name)
    if found:
        return found
    exe = name + (".exe" if os.name == "nt" else "")
    home = Path.home()
    for d in [*extra, str(home / ".local" / "bin"), str(home / ".cargo" / "bin")]:
        p = Path(d) / exe
        if p.is_file():
            return str(p)
    return None


def llvm_dirs() -> list[str]:
    dirs = [os.environ.get("LLVM_DIR", ""), "/usr/lib/llvm/bin", "/opt/homebrew/opt/llvm/bin"]
    for env in ("ProgramFiles", "ProgramFiles(x86)"):
        if os.environ.get(env):
            dirs.append(str(Path(os.environ[env]) / "LLVM" / "bin"))
    return [d for d in dirs if d and Path(d).is_dir()]


def find_script(name: str) -> str | None:
    """git-clang-format is a Python script: a bare name on PATH, or beside clang-format in the LLVM bin directory."""
    for d in llvm_dirs():
        p = Path(d) / name
        if p.is_file():
            return str(p)
    found = shutil.which(name)
    return found


def resolve_base(requested: str | None) -> str:
    candidates = (
        [requested] if requested else [os.environ.get("KOTOR_FORMAT_BASE", ""), *BASE_CANDIDATES]
    )
    for ref in filter(None, candidates):
        if run(["git", "rev-parse", "--verify", "--quiet", ref + "^{commit}"]).returncode != 0:
            continue
        mb = run(["git", "merge-base", "HEAD", ref])
        if mb.returncode == 0 and mb.stdout.strip():
            return mb.stdout.strip()
    sys.exit(
        f"format.py: none of {[c for c in candidates if c]} resolves to a commit (use --base REF)"
    )


def excluded(path: str, patterns: list[str]) -> bool:
    return any(fnmatch.fnmatch(path, p) for p in patterns)


HUNK = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")


def changed_ranges(base: str) -> dict[str, list[tuple[int, int]]]:
    """Added or modified line ranges per file: base against the working tree, plus untracked files whole."""
    out: dict[str, list[tuple[int, int]]] = {}
    diff = run(
        ["git", "diff", "-U0", "--no-color", "--no-ext-diff", "--diff-filter=AMR", base, "--"]
    )
    current = None
    for line in diff.stdout.splitlines():
        if line.startswith("+++ "):
            current = line[6:] if line.startswith("+++ b/") else None
        elif current and (m := HUNK.match(line)):
            start, count = int(m.group(1)), int(m.group(2) if m.group(2) is not None else 1)
            if count:
                out.setdefault(current, []).append((start, start + count - 1))
    for rel in run(["git", "ls-files", "--others", "--exclude-standard"]).stdout.splitlines():
        path = REPO / rel
        text = path.read_text(encoding="utf-8", errors="replace") if path.is_file() else ""
        out.setdefault(rel, []).append((1, text.count("\n") + 1))
    return out


def merge(ranges: list[tuple[int, int]]) -> list[tuple[int, int]]:
    merged: list[tuple[int, int]] = []
    for a, b in sorted(ranges):
        if merged and a <= merged[-1][1] + 1:
            merged[-1] = (merged[-1][0], max(merged[-1][1], b))
        else:
            merged.append((a, b))
    return merged


def check_cpp(base: str, ranges: dict[str, list[tuple[int, int]]], fix: bool) -> int:
    files = sorted(
        f
        for f in ranges
        if f.startswith("engine/") and f.endswith(CPP_SUFFIXES) and not excluded(f, CPP_EXCLUDE)
    )
    if not files:
        print("format.py: no C++ lines changed")
        return 0
    cf = find_tool("clang-format", llvm_dirs())
    gcf = find_script("git-clang-format")
    if not cf or not gcf:
        print(
            "format.py: clang-format / git-clang-format not found (install LLVM or set LLVM_DIR)",
            file=sys.stderr,
        )
        return SKIP
    tracked = set(run(["git", "ls-files", "--", *files]).stdout.splitlines())
    status = 0
    if tracked:
        cmd = [sys.executable, gcf, "--binary", cf, "--extensions", "cpp,cc,h,hpp"]
        if fix:
            cmd.append("--force")  # the working-tree files usually carry unstaged edits
        cmd += [base, "--", *sorted(tracked)] if fix else ["--diff", base, "--", *sorted(tracked)]
        r = run(cmd)
        text = (r.stdout + r.stderr).strip()
        clean = "did not modify any files" in text or "no modified files to format" in text
        if not clean:
            print(text)
            status = 0 if fix else 1
    # Untracked new files have no base: format the whole file.
    for f in sorted(set(files) - tracked):
        if fix:
            run([cf, "-i", f])
        else:
            r = run([cf, "--dry-run", "--Werror", f])
            if r.returncode != 0:
                print(r.stderr.strip())
                status = 1
    return status


def check_python(ranges: dict[str, list[tuple[int, int]]], fix: bool) -> int:
    files = sorted(
        f for f in ranges if f.endswith(".py") and f.startswith(PY_ROOTS) and (REPO / f).is_file()
    )
    if not files:
        print("format.py: no Python lines changed")
        return 0
    ruff = find_tool("ruff", [])
    if not ruff:
        print("format.py: ruff not found (uv tool install ruff)", file=sys.stderr)
        return SKIP
    status = 0
    for f in files:
        # Bottom-up so an applied edit never shifts the spans still to do.
        for a, b in reversed(merge(ranges[f])):
            # ruff counts the end line as exclusive (column 1 of it), hence b + 1
            cmd = [ruff, "format", "--force-exclude", f"--range={a}-{b + 1}"]
            r = run([*cmd, f] if fix else [*cmd, "--diff", f])
            if r.returncode != 0:
                print((r.stdout + r.stderr).strip())
                status = 1
    r = run([ruff, "check", "--force-exclude", "--output-format=json", "--no-cache", *files])
    try:
        findings = json.loads(r.stdout or "[]")
    except json.JSONDecodeError:
        print(r.stdout + r.stderr)
        return 2
    for item in findings:
        rel = Path(item["filename"]).resolve().relative_to(REPO.resolve()).as_posix()
        row = item["location"]["row"]
        if any(a <= row <= b for a, b in ranges.get(rel, [])):
            print(f"{rel}:{row}:{item['location']['column']}: {item['code']} {item['message']}")
            status = 1
    return status


def main() -> int:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check", action="store_true", help="report what is mis-formatted on changed lines"
    )
    mode.add_argument("--fix", action="store_true", help="reformat changed lines in place")
    ap.add_argument(
        "--base",
        help="ref to diff against (default: merge-base with lane/integration, then master)",
    )
    ap.add_argument("--only", choices=["cpp", "py"], help="limit to one language")
    ap.add_argument(
        "--skip-if-missing",
        action="store_true",
        help="exit 77 (CTest skip) when a tool is not installed",
    )
    args = ap.parse_args()

    base = resolve_base(args.base)
    print(f"format.py: base {base[:12]}")
    ranges = changed_ranges(base)
    results = []
    if args.only != "py":
        results.append(check_cpp(base, ranges, args.fix))
    if args.only != "cpp":
        results.append(check_python(ranges, args.fix))
    if 1 in results:
        print(
            "format.py: run `python engine/scripts/format.py --fix` to apply, then re-check",
            file=sys.stderr,
        )
        return 1
    if 2 in results:
        return 2
    if SKIP in results:
        return SKIP if args.skip_if_missing else 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
