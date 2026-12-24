import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from fixture import ENV, SPLIT, TREES, commit, copy, git, make_q1, make_seed


class SplitTrees(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.tmp = Path(cls._tmp.name)
        cls.seed = make_seed(cls.tmp, make_q1(cls.tmp))
        commit(cls.seed, "Repo-native\n", {"README.md": "hi\n"})

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def split(self, repo, out, env=None):
        return subprocess.run(
            ["python3", "-I", str(SPLIT), "--repo", str(repo), "--out", str(out)],
            capture_output=True, text=True, env=env or ENV)

    def test_splits(self):
        outs = []
        for name in ("one", "two"):
            clone = self.tmp / f"clone-{name}"
            git(self.tmp, "clone", "-q", "--no-local", str(self.seed), str(clone))
            out = self.tmp / f"out-{name}"
            r = self.split(clone, out)
            self.assertEqual(r.returncode, 0, r.stderr)
            outs.append((out, r.stdout))
        self.assertEqual(outs[0][1], outs[1][1], "not deterministic")
        out, stdout = outs[0]
        listed = dict(line.split() for line in stdout.splitlines())
        self.assertEqual(set(listed), {f"split/{t}" for t in TREES})
        for tree in TREES:
            ref = f"refs/heads/split/{tree}"
            self.assertEqual(git(out, "rev-parse", ref), listed[f"split/{tree}"])
            self.assertEqual(git(out, "rev-parse", f"{ref}^{{tree}}"),
                             git(self.seed, "rev-parse", f"HEAD:{tree}"))
            self.assertEqual(len(git(out, "rev-list", "--max-parents=0", ref).split()), 1)
            git(out, "rev-parse", f"{ref}^")

    def test_source_repo_untouched(self):
        before = git(self.seed, "for-each-ref")
        r = self.split(self.seed, self.tmp / "out-untouched")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(git(self.seed, "for-each-ref"), before)

    def test_refuses_non_empty_out(self):
        out = self.tmp / "out-full"
        out.mkdir()
        (out / "x").write_text("x")
        self.assertNotEqual(self.split(self.seed, out).returncode, 0)

    def test_refuses_other_filter_repo_build(self):
        bin = self.tmp / "bin"
        bin.mkdir()
        fake = bin / "git-filter-repo"
        fake.write_text("#!/bin/sh\necho deadbeef0000\n")
        fake.chmod(0o755)
        env = dict(ENV, PATH=f"{bin}{os.pathsep}{ENV['PATH']}")
        out = self.tmp / "out-wrong"
        r = self.split(self.seed, out, env=env)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("a40bce548d2c", r.stderr)
        self.assertFalse(out.exists())


if __name__ == "__main__":
    unittest.main()
