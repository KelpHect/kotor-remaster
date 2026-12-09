#!/usr/bin/env python3
"""One-time whole-tree reformat: clang-format over engine/ and ruff format over the Python, in a single commit.

    python engine/scripts/reformat_all.py --measure    # read-only: how many lines would change, per language
    python engine/scripts/reformat_all.py --apply      # format, commit, record the commit in .git-blame-ignore-revs

Run `--apply` once, after the lane merge train has landed, on a branch cut from the merged tree. It rewrites about a
tenth of all lines, so every branch still open will conflict with it; that is why it refuses to run
  - on master / main / lane/integration (use a branch and merge it),
  - with a dirty working tree,
  - while any other lane/* branch still has commits that are not in HEAD
(each refusal has an override: --allow-shared, --allow-unmerged).

The reformat commit gets a second, tiny commit that appends its hash to .git-blame-ignore-revs. After this,
`git config blame.ignoreRevsFile .git-blame-ignore-revs` makes `git blame` look through the reformat (GitHub reads
the file by itself). Only formatting changes: ruff lint fixes (import order, pyupgrade) stay out of this commit.
"""

from __future__ import annotations

import argparse
import difflib
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import format as fmt  # noqa: E402  (engine/scripts/format.py: shared tool discovery and exclude lists)

REPO = fmt.REPO
IGNORE_FILE = REPO / ".git-blame-ignore-revs"
TRAILER = "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
SHARED = {"master", "main", "lane/integration"}


def git(*args: str, check: bool = True) -> str:
    r = fmt.run(["git", *args])
    if check and r.returncode != 0:
        sys.exit(f"reformat_all: git {' '.join(args)} failed: {r.stderr.strip()}")
    return r.stdout.strip()


def tracked_files() -> tuple[list[str], list[str]]:
    names = git("ls-files").splitlines()
    cpp = [
        n
        for n in names
        if n.startswith("engine/")
        and n.endswith(fmt.CPP_SUFFIXES)
        and not fmt.excluded(n, fmt.CPP_EXCLUDE)
    ]
    py = [n for n in names if n.endswith(".py") and n.startswith(fmt.PY_ROOTS)]
    return cpp, py


def changed_lines(old: str, new: str) -> tuple[int, int]:
    """(existing lines rewritten or removed, lines of diff on the larger side). The second counts an exploded dict as
    many lines; the first counts it as the few it replaces, which is what `git blame` and merge conflicts see."""
    a, b = old.splitlines(), new.splitlines()
    old_side = larger = 0
    for tag, i1, i2, j1, j2 in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
        if tag != "equal":
            old_side += i2 - i1
            larger += max(i2 - i1, j2 - j1)
    return old_side, larger


def formatted(tool_cmd: list[str], path: str) -> tuple[str, str]:
    src = (REPO / path).read_bytes()
    r = subprocess.run(tool_cmd, cwd=REPO, input=src, capture_output=True)
    return src.decode("utf-8", "replace"), r.stdout.decode("utf-8", "replace")


def measure(cpp: list[str], py: list[str], cf: str, ruff: str) -> None:
    from concurrent.futures import ThreadPoolExecutor

    def cpp_one(f: str) -> tuple[int, int, int]:
        old, new = formatted([cf, f"--assume-filename={f}"], f)
        return (len(old.splitlines()), *changed_lines(old, new))

    def py_one(f: str) -> tuple[int, int, int]:
        old, new = formatted([ruff, "format", "--force-exclude", "--stdin-filename", f, "-"], f)
        return (len(old.splitlines()), *changed_lines(old, new))

    for label, files, fn in (("C++", cpp, cpp_one), ("Python", py, py_one)):
        with ThreadPoolExecutor(8) as ex:
            rows = list(ex.map(fn, files))
        total = sum(r[0] for r in rows)
        rewritten = sum(r[1] for r in rows)
        larger = sum(r[2] for r in rows)
        touched = sum(1 for r in rows if r[1])
        print(
            f"{label}: {rewritten} of {total} existing lines rewritten ({100 * rewritten / total:.2f}%), "
            f"{larger} lines of diff ({100 * larger / total:.2f}%), {touched} of {len(files)} files"
        )


def preflight(allow_shared: bool, allow_unmerged: bool) -> None:
    branch = git("rev-parse", "--abbrev-ref", "HEAD")
    if branch in SHARED and not allow_shared:
        sys.exit(
            f"reformat_all: refusing to run on shared branch {branch!r}; cut a branch (or --allow-shared)"
        )
    if git("status", "--porcelain", "--untracked-files=no"):
        sys.exit("reformat_all: working tree has uncommitted changes")
    if not allow_unmerged:
        open_lanes = [
            b.strip(" *+")
            for b in git("branch", "--no-merged", "HEAD", "--list", "lane/*").splitlines()
            if b.strip(" *+") != branch
        ]
        if open_lanes:
            shown = ", ".join(open_lanes[:8]) + (" ..." if len(open_lanes) > 8 else "")
            sys.exit(
                f"reformat_all: {len(open_lanes)} lane branch(es) are not merged into HEAD ({shown}); "
                "they would all conflict. Land the merge train first, or --allow-unmerged."
            )


def apply(cpp: list[str], py: list[str], cf: str, ruff: str) -> None:
    if cpp:
        for i in range(0, len(cpp), 40):
            fmt.run([cf, "-i", *cpp[i : i + 40]])
    if py:
        r = fmt.run([ruff, "format", "--force-exclude", *py])
        if r.returncode != 0:
            sys.exit(f"reformat_all: ruff format failed: {r.stderr.strip()}")
    changed = git("diff", "--name-only").splitlines()
    if not changed:
        print("reformat_all: nothing to format")
        return
    git("add", "--", *changed)
    message = (
        "Format the whole tree with clang-format and ruff format\n\n"
        "One-time mechanical reformat (engine/.clang-format, ruff.toml); no behavior change.\n"
        "Hash recorded in .git-blame-ignore-revs.\n\n" + TRAILER
    )
    git("commit", "-m", message)
    sha = git("rev-parse", "HEAD")
    header = (
        "# Commits git blame should look through. Enable with:\n"
        "#   git config blame.ignoreRevsFile .git-blame-ignore-revs\n"
    )
    text = IGNORE_FILE.read_text(encoding="utf-8") if IGNORE_FILE.exists() else header
    if sha not in text:
        IGNORE_FILE.write_text(
            text.rstrip("\n") + f"\n# whole-tree clang-format + ruff format\n{sha}\n",
            encoding="utf-8",
        )
    git("add", "--", ".git-blame-ignore-revs")
    git("commit", "-m", f"Record the reformat commit in .git-blame-ignore-revs\n\n{TRAILER}")
    print(f"reformat_all: formatted {len(changed)} files in {sha}")


def main() -> int:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--measure",
        action="store_true",
        help="read-only: report the share of lines that would change",
    )
    mode.add_argument("--apply", action="store_true", help="format everything and commit")
    ap.add_argument(
        "--allow-shared", action="store_true", help="allow master / main / lane/integration"
    )
    ap.add_argument(
        "--allow-unmerged", action="store_true", help="allow other unmerged lane/* branches"
    )
    args = ap.parse_args()

    cf = fmt.find_tool("clang-format", fmt.llvm_dirs())
    ruff = fmt.find_tool("ruff", [])
    if not cf or not ruff:
        print("reformat_all: clang-format and ruff are both required", file=sys.stderr)
        return 2
    cpp, py = tracked_files()
    if args.measure:
        measure(cpp, py, cf, ruff)
        return 0
    preflight(args.allow_shared, args.allow_unmerged)
    apply(cpp, py, cf, ruff)
    return 0


if __name__ == "__main__":
    sys.exit(main())
