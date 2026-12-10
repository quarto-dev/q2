#!/usr/bin/env python3
"""Checks for list_targets.sh (housekeeping's --report-others listing). Run directly:
python3 -I -B test_list_targets.py (no network, no gh)."""
import json
import os
import subprocess
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "list_targets.sh")


def run(root):
    p = subprocess.run(["bash", SCRIPT, root, os.path.join(root, ".worktrees", "autofix")],
                       capture_output=True, text=True)
    assert p.returncode == 0, (p.returncode, p.stderr)
    return json.loads(p.stdout)


with tempfile.TemporaryDirectory() as tmp:
    root = os.path.realpath(tmp)

    # A fresh clone: no target/ anywhere. This used to exit 1 under pipefail
    # and abort the whole sweep.
    assert run(root) == [], run(root)

    # Worktrees without target/ are skipped too.
    os.makedirs(os.path.join(root, ".worktrees", "autofix"))
    os.makedirs(os.path.join(root, ".worktrees", "issue-7"))
    assert run(root) == []

    # Existing target/ dirs are listed, but never the autofix worktree's own.
    for d in ("target", ".worktrees/issue-7/target", ".worktrees/autofix/target"):
        os.makedirs(os.path.join(root, d))
    paths = sorted(e["path"] for e in run(root))
    assert paths == [".worktrees/issue-7/target", "target"], paths
    assert all(isinstance(e["gb"], int) for e in run(root))

print("ok")
