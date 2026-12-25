import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from fixture import CHECK, ENV, ROOT, commit, copy, git, make_config, write
from q1toy import make_pair, pins_commit, q1_commit

IMPORT = ROOT / "scripts" / "import-from-q1"


class ImportFromQ1(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.q1, self.repo = make_pair(self.tmp)
        self.config = make_config(self.tmp)

    def run_import(self, *args, env=None):
        r = subprocess.run(
            ["python3", "-I", str(IMPORT), "--repo", str(self.repo), "--q1", str(self.q1), *args],
            capture_output=True, text=True, env=dict(ENV, **(env or {})))
        self.assertNotIn("Traceback", r.stderr)
        return r.returncode, r.stdout + r.stderr

    def branch(self, name="import/next"):
        git(self.repo, "switch", "-q", "-c", name)

    def check(self):
        return subprocess.run(
            ["python3", "-I", str(CHECK), "--imports", "--repo", str(self.repo),
             "--q1", str(self.q1), "--config-dir", str(self.config)],
            capture_output=True, text=True, env=ENV)

    def release(self, tag="v1.1.0"):
        git(self.q1, "tag", tag)

    def two_commits(self):
        a = q1_commit(self.q1, "One (#7), thanks @person\n\nbody\n---\nmore\n",
                      "filters/a.lua", "a3\n")
        commit(self.q1, "Mixed\n", {"src/x.ts": "1\n", "src/resources/pandoc/datadir/a.lua": "p\n"})
        self.release()
        return a

    def test_clean_import_applies_rewrites_and_advances_the_pin(self):
        a = self.two_commits()
        self.branch()
        code, out = self.run_import()
        self.assertEqual(code, 0, out)
        log = git(self.repo, "log", "-3", "--reverse", "--format=%B%x00").split("\0")
        self.assertEqual(
            log[0].strip(),
            "One (quarto-cli#7), thanks person\n\nbody\n---\nmore\n\n"
            f"Quarto-CLI-Commit: quarto-dev/quarto-cli@{a}")
        self.assertIn("Quarto-CLI-Import-To:", log[2])
        self.assertNotIn("Quarto-CLI-Commit:", log[2])
        self.assertEqual(pins_commit(self.repo), git(self.q1, "rev-parse", "v1.1.0"))
        self.assertIn('describe = "v1.1.0"', (self.repo / "PINS.toml").read_text())
        self.assertEqual((self.repo / "filters/a.lua").read_text(), "a3\n")
        self.assertFalse((self.repo / "src").exists())
        self.assertIn("src/x.ts", out)  # dropped file of a mixed commit
        r = self.check()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_default_to_is_the_latest_release_tag(self):
        self.two_commits()
        q1_commit(self.q1, "Unreleased\n", "filters/a.lua", "a4\n")
        self.branch()
        self.assertEqual(self.run_import()[0], 0)
        self.assertEqual((self.repo / "filters/a.lua").read_text(), "a3\n")

    def test_on_main_creates_the_import_branch(self):
        self.two_commits()
        code, out = self.run_import()
        self.assertEqual(code, 0, out)
        short = git(self.q1, "rev-parse", "--short=9", "v1.1.0")
        self.assertEqual(git(self.repo, "branch", "--show-current"), f"import/{short}")

    def test_refuses_dirty_tree(self):
        self.two_commits()
        self.branch()
        write(self.repo, "README.md", "dirty\n")
        code, out = self.run_import()
        self.assertEqual(code, 2, out)
        self.assertIn("refused:", out)

    def test_refuses_other_branch_but_dry_run_does_not(self):
        self.two_commits()
        self.branch("topic")
        code, out = self.run_import()
        self.assertEqual(code, 2, out)
        self.assertIn("topic", out)
        self.assertEqual(self.run_import("--dry-run")[0], 0)

    def test_refuses_evil_merge(self):
        git(self.q1, "switch", "-q", "-c", "evil")
        q1_commit(self.q1, "side\n", "filters/b.lua", "side\n")
        git(self.q1, "switch", "-q", "main")
        q1_commit(self.q1, "main\n", "filters/c.lua", "main\n")
        git(self.q1, "merge", "-q", "--no-ff", "--no-commit", "evil")
        write(self.q1, "src/resources/filters/a.lua", "resolved by hand\n")
        git(self.q1, "add", "-A")
        git(self.q1, "commit", "-q", "-m", "evil merge")
        self.release()
        code, out = self.run_import("--dry-run")
        self.assertEqual(code, 2, out)
        self.assertIn("merge", out)

    def conflict(self):
        q1_commit(self.q1, "First\n", "filters/b.lua", "b2\n")
        bad = q1_commit(self.q1, "Theirs\n", "filters/a.lua", "theirs\n")
        q1_commit(self.q1, "Third\n", "filters/c.lua", "c2\n")
        self.release()
        self.branch()
        commit(self.repo, "Seam\n", {"filters/a.lua": "ours\n"})
        return bad

    def test_stops_at_first_conflict_then_continue(self):
        bad = self.conflict()
        code, out = self.run_import()
        self.assertEqual(code, 1, out)
        self.assertEqual(out.splitlines()[0], f"FAILING: {bad} Theirs")
        self.assertIn(f"patch for {bad}", out)
        self.assertEqual((self.repo / "filters/c.lua").read_text(), "c\n")
        write(self.repo, "filters/a.lua", "both\n")
        git(self.repo, "add", "filters/a.lua")
        code, out = self.run_import("--continue")
        self.assertEqual(code, 0, out)
        self.assertEqual((self.repo / "filters/c.lua").read_text(), "c2\n")
        self.assertIn(f"@{bad}", git(self.repo, "log", "-3", "--format=%B"))
        r = self.check()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_abort_restores_the_branch(self):
        self.conflict()
        head = git(self.repo, "rev-parse", "HEAD")
        self.run_import()
        code, out = self.run_import("--abort")
        self.assertEqual(code, 0, out)
        self.assertEqual(git(self.repo, "rev-parse", "HEAD"), head)
        self.assertEqual(git(self.repo, "status", "--porcelain"), "")

    def test_dry_run_reports_and_writes_nothing(self):
        q1_commit(self.q1, "Params\n", "filters/main.lua",
                  'import("./a.lua")\nimport("./b.lua")\nlocal y = param("beta")\n')
        commit(self.q1, "Bump\n", {"configuration": "export PANDOC=3.14\n",
                                   "src/resources/filters/b.lua": "z\n"})
        self.release()
        head = git(self.repo, "rev-parse", "HEAD")
        code, out = self.run_import("--dry-run")
        self.assertEqual(code, 0, out)
        self.assertIn("pandoc pin", out)
        self.assertIn("+ param beta", out)
        self.assertIn("- param alpha", out)
        self.assertIn('+ import ./b.lua', out)
        self.assertEqual(git(self.repo, "rev-parse", "HEAD"), head)
        self.assertEqual(len(git(self.repo, "worktree", "list").splitlines()), 1)

    def test_dry_run_keep_worktree(self):
        self.two_commits()
        kept = self.tmp / "kept"
        code, out = self.run_import("--dry-run", "--keep-worktree", str(kept))
        self.assertEqual(code, 0, out)
        self.assertEqual((kept / "filters/a.lua").read_text(), "a3\n")

    def test_dry_run_conflict(self):
        bad = self.conflict()
        code, out = self.run_import("--dry-run")
        self.assertEqual(code, 1, out)
        self.assertEqual(out.splitlines()[0], f"FAILING: {bad} Theirs")

    def test_infrastructure_failure(self):
        r = subprocess.run(
            ["python3", "-I", str(IMPORT), "--repo", str(self.repo), "--dry-run",
             "--q1", str(self.tmp / "nowhere")], capture_output=True, text=True, env=ENV)
        self.assertEqual(r.returncode, 3, r.stdout + r.stderr)
        self.assertIn("infrastructure failure", r.stdout + r.stderr)

    def test_ci_commits_as_the_actions_bot(self):
        self.two_commits()
        env = {"GITHUB_ACTIONS": "true", "GIT_COMMITTER_NAME": "", "GIT_COMMITTER_EMAIL": ""}
        self.branch()
        self.assertEqual(self.run_import(env=env)[0], 0)
        self.assertEqual(set(git(self.repo, "log", "-3", "--format=%ce").split()),
                         {"41898282+github-actions[bot]@users.noreply.github.com"})

    def test_nothing_to_import_advances_nothing(self):
        self.branch()
        code, out = self.run_import("--to", "v1.0.0")
        self.assertEqual(code, 0, out)
        self.assertIn("nothing to import", out)


class CheckImports(ImportFromQ1):
    """Mutations of an imported branch; each names the rule that must fire."""

    def imported(self):
        self.two_commits()
        self.branch()
        self.assertEqual(self.run_import()[0], 0)

    def rules(self):
        r = self.check()
        self.assertNotIn("Traceback", r.stderr)
        rules = {l.split()[1].rstrip(":") for l in r.stdout.splitlines() if l.startswith("FAIL ")}
        self.assertEqual(r.returncode != 0, bool(rules), r.stdout + r.stderr)
        return rules

    def commits(self):
        return git(self.repo, "rev-list", "--reverse", "HEAD~3..HEAD").split()

    def replay(self, order, messages={}, extra={}):
        """Rebuild the import from the given commits, with altered messages."""
        cs = self.commits()
        git(self.repo, "reset", "-q", "--hard", "HEAD~3")
        for i in order:
            git(self.repo, "cherry-pick", cs[i])
            if i in messages or i in extra:
                msg = git(self.repo, "log", "-1", "--format=%B")
                msg = messages.get(i, lambda m: m)(msg)
                for path, content in extra.get(i, {}).items():
                    write(self.repo, path, content)
                git(self.repo, "add", "-A")
                git(self.repo, "commit", "-q", "--amend", "-F", "-", input=msg + "\n")

    def test_replayed_import_passes(self):
        self.imported()
        self.replay([0, 1, 2])
        self.assertEqual(self.rules(), set())

    def test_two_trailers_on_one_patch(self):
        self.imported()
        self.replay([0, 1, 2], {0: lambda m: m + "\n" + m.splitlines()[-1]})
        self.assertIn("trailer", self.rules())

    def test_patches_swapped(self):
        self.imported()
        self.replay([1, 0, 2])
        self.assertIn("import-ids", self.rules())

    def test_trailer_outside_the_range(self):
        self.imported()
        old = git(self.q1, "rev-parse", "v1.0.0")
        self.replay([0, 1, 2], {0: lambda m: m.rsplit("@", 1)[0] + "@" + old})
        self.assertIn("import-ids", self.rules())

    def test_import_to_differs_from_pins(self):
        self.imported()
        old = git(self.q1, "rev-parse", "v1.0.0")
        self.replay([0, 1, 2], {2: lambda m: m.rsplit("@", 1)[0] + "@" + old})
        self.assertIn("pin-value", self.rules())

    def test_pin_advance_edits_readme(self):
        self.imported()
        self.replay([0, 1, 2], extra={2: {"README.md": "x\n"}})
        self.assertIn("pin-paths", self.rules())

    def test_bare_ref_in_import_message(self):
        self.imported()
        self.replay([0, 1, 2], {0: lambda m: "See #9\n\n" + m})
        self.assertIn("bare-ref", self.rules())

    def test_squash_shaped_commit(self):
        self.imported()
        messages = [git(self.repo, "log", "-1", "--format=%B", c) for c in self.commits()]
        git(self.repo, "reset", "-q", "--soft", "HEAD~3")
        git(self.repo, "commit", "-q", "-F", "-", input="\n\n".join(messages))
        self.assertIn("trailer", self.rules())

    def test_forged_trailer_on_repo_native_commit(self):
        self.imported()
        a = git(self.q1, "rev-parse", "v1.1.0")
        commit(self.repo, f"Mine\n\nQuarto-CLI-Commit: quarto-dev/quarto-cli@{a}\n",
               {"README.md": "mine\n"})
        self.assertIn("import-paths", self.rules())

    def test_repo_native_commit_may_cite_this_repo(self):
        self.imported()
        commit(self.repo, "Fix #3\n", {"README.md": "mine\n"})
        self.assertEqual(self.rules(), set())

    def test_repo_native_handle(self):
        self.imported()
        commit(self.repo, "Thanks @someoneelse\n", {"README.md": "mine\n"})
        self.assertIn("at-handle", self.rules())


# CheckImports reuses the fixture only, not the import tests.
for name in [n for n in vars(ImportFromQ1) if n.startswith("test_")]:
    setattr(CheckImports, name, None)

if __name__ == "__main__":
    unittest.main()
