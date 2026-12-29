#!/usr/bin/env python3
"""Fail when the TeX packages of a TinyTeX tree changed between two points in time.

CI (`.github/workflows/test-suite.yml`) takes a snapshot before the Rust tests and checks
after them. On push and PR runs no test may install a package: an install can make q2 rebuild
every TeX format, and a test that compiles at that moment reads a half-written format and
fails with "Could not undump" (bd-zcrh49hm). It also puts the CTAN mirror on the PR path.

Usage:
  check-tex-tree.py snapshot TREE FILE   record the installed packages of TREE in FILE
  check-tex-tree.py check TREE FILE      compare TREE with FILE

Exit status: 0 unchanged, 1 changed, 2 usage error or unreadable tree or snapshot.
"""

import json
import pathlib
import sys


def packages(tree: pathlib.Path) -> dict[str, str]:
    """Package name to revision, from the tree's package database."""
    found: dict[str, str] = {}
    name = None
    db = tree / "tlpkg" / "texlive.tlpdb"
    for line in db.read_text(encoding="utf-8", errors="replace").splitlines():
        if line.startswith("name "):
            name = line[len("name ") :]
            found[name] = ""
        elif not line:
            name = None
        elif name and line.startswith("revision "):
            found[name] = line[len("revision ") :]
    if not found:
        raise ValueError(f"no packages in {db}")
    return found


def log_lines(tree: pathlib.Path) -> list[str]:
    """tlmgr's own log: one timestamped line per action."""
    log = tree / "texmf-var" / "web2c" / "tlmgr.log"
    try:
        return log.read_text(encoding="utf-8", errors="replace").splitlines()
    except FileNotFoundError:
        return []


def check(tree: pathlib.Path, snapshot: pathlib.Path) -> int:
    saved = json.loads(snapshot.read_text(encoding="utf-8"))
    before, after = saved["packages"], packages(tree)
    changes = [f"installed: {n}" for n in sorted(after.keys() - before.keys())]
    changes += [f"removed: {n}" for n in sorted(before.keys() - after.keys())]
    changes += [
        f"updated: {n} ({before[n]} -> {after[n]})"
        for n in sorted(before.keys() & after.keys())
        if before[n] != after[n]
    ]
    if not changes:
        print(f"check-tex-tree: no TeX package changed ({len(after)} installed)")
        return 0
    print("::error::a test changed the shared TeX tree; see this step's log for the packages")
    for change in changes:
        print(f"  {change}")
    print(
        "Tests outside a `tex_mutates_tree` module must not install TeX packages: add the\n"
        "installed names to .github/tinytex-packages.txt (dev-docs/tex.md)."
    )
    print("What tlmgr did (match the times with the test log to find the test):")
    for line in log_lines(tree)[saved["log_lines"] :]:
        if "] command: " not in line:
            print(f"  {line}")
    return 1


def main() -> int:
    if len(sys.argv) != 4 or sys.argv[1] not in ("snapshot", "check"):
        print(__doc__, file=sys.stderr)
        return 2
    tree, snapshot = pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3])
    try:
        if sys.argv[1] == "check":
            return check(tree, snapshot)
        data = {"packages": packages(tree), "log_lines": len(log_lines(tree))}
        snapshot.write_text(json.dumps(data), encoding="utf-8")
        return 0
    except (OSError, ValueError, KeyError) as e:
        print(f"::error::check-tex-tree: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
