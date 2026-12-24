"""`epic-lanes.py rebase` and `land` on plan branches that hold `git subtree` merges.

A plain `git rebase` (with or without `--rebase-merges`) replays a subtree merge
without its prefix, so files land at the repository root, often with exit 0.

Run: python3 -m unittest scripts/test_epic_lanes_subtree.py
"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("epic-lanes.py")
ENV = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
           GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com",
           GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.com")
TOML = """[epic]
name = "t"
integration_branch = "integ"
integration_workspace = "workspace-0"
branch_prefix = "plan/"
"""


class Epic:
    def __init__(self, root, vendored=True):
        self.root = Path(root).resolve()
        self.src = self.root / "src"
        self.iw = self.root / "workspace-0"
        self.ws = self.root / "workspace-1"
        for d in (self.src, self.iw):
            d.mkdir()
        self.git(self.src, "init", "-q", "-b", "main")
        self.commit(self.src, "f", "".join("%d\n" % i for i in range(9)))
        self.git(self.iw, "init", "-q", "-b", "integ")
        (self.iw / "epic").mkdir()
        (self.iw / "epic/epic.toml").write_text(TOML)
        (self.iw / "epic/p.md").write_text("---\nid: p\nstatus: done\n---\n")
        self.git(self.iw, "add", "-A")
        self.git(self.iw, "commit", "-qm", "base")
        if vendored:
            self.git(self.iw, "subtree", "add", "-q", "--prefix=sub/dir", str(self.src), "main", "--squash")
        self.git(self.iw, "worktree", "add", "-q", "-b", "plan/p", str(self.ws))

    def git(self, cwd, *args):
        p = subprocess.run(["git", *args], cwd=cwd, env=ENV, capture_output=True, text=True)
        if p.returncode != 0:
            raise AssertionError("git %s: %s%s" % (" ".join(args), p.stdout, p.stderr))
        return p.stdout.strip()

    def commit(self, cwd, name, text):
        (Path(cwd) / name).write_text(text)
        self.git(cwd, "add", "--", name)
        self.git(cwd, "commit", "-qm", "write " + name)

    def pull(self, cwd, verb="pull"):
        self.git(cwd, "subtree", verb, "-q", "--prefix=sub/dir", str(self.src), "main", "--squash")

    def epic(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), "--dir", str(self.ws / "epic"), *args],
                              cwd=self.ws, env=ENV, capture_output=True, text=True)

    def files(self, ref="HEAD"):
        out = self.git(self.ws, "ls-tree", "-r", "--name-only", ref)
        return sorted(f for f in out.splitlines() if not f.startswith("epic/"))


class SubtreeTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def pulled(self, vendored=True):
        """A plan branch that pulls a new file, with integration moved on."""
        e = Epic(self.tmp.name, vendored)
        if vendored:
            e.commit(e.src, "new", "n\n")
        e.commit(e.ws, "plan-work", "p\n")
        e.pull(e.ws, "pull" if vendored else "add")
        e.commit(e.ws, "after", "a\n")
        e.commit(e.iw, "other", "o\n")
        return e

    def assert_intact(self, e, ref, names):
        self.assertEqual(e.files(ref), sorted(["after", "other", "plan-work", *names]))
        self.assertEqual(e.git(e.ws, "log", "--merges", "--format=%H", "-1", ref) != "", True)

    def test_rebase_keeps_a_pull_under_its_prefix(self):
        e = self.pulled()
        p = e.epic("rebase")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assert_intact(e, "HEAD", ["sub/dir/f", "sub/dir/new"])
        e.git(e.ws, "merge-base", "--is-ancestor", "integ", "HEAD")
        # and the next pull still finds its base
        e.commit(e.src, "f", "changed\n")
        e.pull(e.ws)
        self.assertEqual((e.ws / "sub/dir/f").read_text(), "changed\n")

    def test_rebase_keeps_a_first_add_under_its_prefix(self):
        e = self.pulled(vendored=False)
        p = e.epic("rebase")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assert_intact(e, "HEAD", ["sub/dir/f"])

    def test_land_keeps_a_pull_under_its_prefix(self):
        e = self.pulled()
        p = e.epic("land")
        self.assertEqual(p.returncode, 6, p.stdout + p.stderr)
        p = e.epic("land")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assert_intact(e, "integ", ["sub/dir/f", "sub/dir/new"])

    def test_both_sides_pulling_is_reported(self):
        e = self.pulled()
        e.commit(e.src, "newer", "m\n")
        e.pull(e.iw)
        p = e.epic("rebase")
        self.assertEqual(p.returncode, 6, p.stdout + p.stderr)
        self.assertIn("sub/dir", p.stdout)
        self.assertEqual(e.files(), ["after", "other", "plan-work", "sub/dir/f", "sub/dir/new", "sub/dir/newer"])

    def test_a_conflict_in_the_subtree_stops_and_resumes(self):
        e = Epic(self.tmp.name)
        e.commit(e.src, "f", "theirs\n")
        e.pull(e.ws)
        e.commit(e.iw, "sub/dir/f", "ours\n")
        p = e.epic("rebase")
        self.assertEqual(p.returncode, 5, p.stdout + p.stderr)
        (e.ws / "sub/dir/f").write_text("both\n")
        e.git(e.ws, "add", "sub/dir/f")
        e.git(e.ws, "commit", "-qm", "resolved")
        e.git(e.ws, "rebase", "--continue")
        self.assertEqual(e.files(), ["sub/dir/f"])
        self.assertEqual((e.ws / "sub/dir/f").read_text(), "both\n")

    def test_another_kind_of_merge_is_refused_untouched(self):
        e = Epic(self.tmp.name)
        e.git(e.ws, "switch", "-qc", "side")
        e.commit(e.ws, "side", "s\n")
        e.git(e.ws, "switch", "-q", "plan/p")
        e.git(e.ws, "merge", "-q", "--no-ff", "side", "-m", "merge side")
        e.commit(e.iw, "other", "o\n")
        head = e.git(e.ws, "rev-parse", "HEAD")
        for cmd in ("rebase", "land"):
            p = e.epic(cmd)
            self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
            self.assertIn("not a subtree merge", p.stderr)
            self.assertEqual(e.git(e.ws, "rev-parse", "HEAD"), head)


if __name__ == "__main__":
    unittest.main()
