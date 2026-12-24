import subprocess
import tempfile
import unittest

from fixture import (CHECK, ENV, commit, copy, git, make_config, make_q1,
                     make_seed, write)

TRAILER = "Quarto-CLI-Commit: quarto-dev/quarto-cli@"


class CheckHistory(unittest.TestCase):
    """Each mutation rewrites the seeded tip (or adds a ref) and names the rule
    that must fire, so a mutation cannot pass for an unrelated reason."""

    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.tmp = cls._tmp.name
        cls.q1 = make_q1(cls.tmp)
        cls.seed = make_seed(cls.tmp, cls.q1)
        cls.config = make_config(cls.tmp)
        cls.n = 0

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def repo(self):
        type(self).n += 1
        return copy(self.seed, self.tmp, f"m{self.n}")

    def check(self, repo):
        r = subprocess.run(
            ["python3", "-I", str(CHECK), "--repo", str(repo), "--q1", str(self.q1),
             "--config-dir", str(self.config)],
            capture_output=True, text=True, env=ENV)
        rules = {line.split()[1].rstrip(":") for line in r.stdout.splitlines()
                 if line.startswith("FAIL ")}
        self.assertEqual(r.returncode != 0, bool(rules), r.stdout + r.stderr)
        self.assertNotIn("Traceback", r.stderr)
        return rules

    def message(self, repo):
        return git(repo, "log", "-1", "--format=%B", "q1/base") + "\n"

    def amend(self, repo, message=None, env=None):
        """Rewrite the seeded tip from the index and move q1/base to it."""
        git(repo, "add", "-A")
        args = ["commit", "-q", "--amend", "--allow-empty", "--cleanup=verbatim"]
        args += ["-F", "-"] if message is not None else ["--no-edit"]
        git(repo, *args, env=env, input=message)
        git(repo, "tag", "-f", "q1/base")

    def with_line(self, line, before_trailer=True):
        repo = self.repo()
        head, _, tail = self.message(repo).rpartition(TRAILER)
        if before_trailer:
            msg = f"{line}\n\n{head}{TRAILER}{tail}"
        else:
            msg = f"{head}{TRAILER}{tail.strip()}\n\n{line}\n"
        self.amend(repo, msg)
        return self.check(repo)

    def test_clean_seed_passes(self):
        self.assertEqual(self.check(self.seed), set())

    def test_rewrite_left_allowed_forms(self):
        log = git(self.seed, "log", "--format=%B", "q1/base")
        self.assertIn("bad argument #1 to", log)
        self.assertIn("fixes quarto-cli#2", log)
        self.assertIn("repo#3", log)

    def test_allowed_additions_pass(self):
        for line in ["Fixes quarto-cli#4", "argument #1", "thanks @allowed",
                     "Co-authored-by: B <b@example.org>", r"use \@ifundefined", "&#123;"]:
            with self.subTest(line):
                self.assertEqual(self.with_line(line), set())

    # --- messages
    def test_bare_ref(self):
        self.assertIn("bare-ref", self.with_line("See #12"))

    def test_bare_ref_in_markdown_link(self):
        self.assertIn("bare-ref", self.with_line("[#3](x)"))

    def test_closing_keyword(self):
        self.assertIn("closing-keyword", self.with_line("fixes #12"))

    def test_closing_keyword_colon(self):
        self.assertIn("closing-keyword", self.with_line("Closes: owner/repo#3"))

    def test_qualified_ref(self):
        self.assertIn("qualified-ref", self.with_line("see owner/repo#5"))

    def test_issue_url(self):
        self.assertIn("issue-url", self.with_line("https://github.com/o/r/issues/5"))

    def test_pull_url(self):
        self.assertIn("issue-url", self.with_line("(https://github.com/o/r/pull/5)"))

    def test_handle(self):
        self.assertIn("at-handle", self.with_line("thanks @stranger"))

    def test_bare_ref_after_trailer(self):
        self.assertIn("bare-ref", self.with_line("#12", before_trailer=False))

    def test_handle_after_trailer(self):
        self.assertIn("at-handle", self.with_line("@stranger", before_trailer=False))

    def test_url_after_trailer(self):
        self.assertIn("issue-url", self.with_line(
            "https://github.com/o/r/issues/5", before_trailer=False))

    # --- trailers
    def retrail(self, make):
        repo = self.repo()
        head, _, tail = self.message(repo).rpartition(TRAILER)
        self.amend(repo, make(head, tail.strip()))
        return self.check(repo)

    def test_trailer_missing(self):
        self.assertIn("trailer", self.retrail(lambda h, i: h))

    def test_trailer_duplicated(self):
        self.assertIn("trailer", self.retrail(
            lambda h, i: f"{h}{TRAILER}{i}\n{TRAILER}{i}\n"))

    def test_trailer_short_id(self):
        self.assertIn("trailer", self.retrail(lambda h, i: f"{h}{TRAILER}{i[:12]}\n"))

    def test_trailer_wrong_repo(self):
        self.assertIn("trailer", self.retrail(
            lambda h, i: f"{h}Quarto-CLI-Commit: other/repo@{i}\n"))

    def parent_message(self, rev):
        return git(self.seed, "log", "-1", "--format=%B", rev) + "\n"

    def test_trailer_id_of_unrelated_commit(self):
        unrelated = git(self.q1, "rev-parse", "HEAD~1")
        repo = self.repo()
        git(repo, "commit", "-q", "--allow-empty", "-m", f"extra\n\n{TRAILER}{unrelated}")
        git(repo, "tag", "-f", "q1/base")
        # The base is read from the tip's trailer, so restore the real tip last.
        git(repo, "commit", "-q", "--allow-empty", "-F", "-", input=self.message(self.seed))
        git(repo, "tag", "-f", "q1/base")
        self.assertIn("trailer-ids", self.check(repo))

    def test_trailer_id_missing(self):
        repo = self.repo()
        git(repo, "rebase", "-q", "--rebase-merges", "--onto", "q1/base~1^1", "q1/base~1", "base")
        git(repo, "tag", "-f", "q1/base")
        self.assertIn("trailer-ids", self.check(repo))

    def test_trailer_merge_points_at_non_merge(self):
        repo = self.repo()
        msg = self.message(repo)
        other = git(self.q1, "rev-parse", "HEAD~1")
        side = git(repo, "rev-parse", "q1/base~1^2")
        tree = git(repo, "rev-parse", "q1/base^{tree}")
        merge = git(repo, "commit-tree", tree, "-p", "q1/base~1", "-p", side, "-m",
                    f"m\n\n{TRAILER}{other}")
        tip = git(repo, "commit-tree", tree, "-p", merge, "-F", "-", input=msg)
        git(repo, "tag", "-f", "q1/base", tip)
        self.assertIn("trailer-merge", self.check(repo))

    # --- authors, blobs, tree
    def amend_env(self, env):
        repo = self.repo()
        self.amend(repo, self.message(repo), env=env)
        return repo

    def test_new_committer_email(self):
        repo = self.amend_env({"GIT_COMMITTER_EMAIL": "new@example.com"})
        self.assertIn("emails", self.check(repo))

    def test_new_author_email(self):
        repo = self.repo()
        git(repo, "commit", "-q", "--amend", "--no-edit", "--author=N <n@example.com>")
        git(repo, "tag", "-f", "q1/base")
        self.assertIn("emails", self.check(repo))

    def test_mailmapped_email_disappears(self):
        cfg = self.config / "emails.txt"
        before = cfg.read_text()
        self.addCleanup(cfg.write_text, before)
        cfg.write_text(before + "gone@example.com\n")
        self.assertIn("emails", self.check(self.seed))

    def add_files(self, files):
        repo = self.repo()
        for path, content in files.items():
            write(repo, path, content)
        self.amend(repo)
        return self.check(repo)

    def test_large_blob(self):
        self.assertIn("blob-size", self.add_files({"filters/big.bin": b"x" * 1_100_000}))

    def test_path_outside_trees(self):
        self.assertIn("paths", self.add_files({"README.md": "hi\n"}))

    def test_path_outside_trees_removed_later(self):
        repo = self.repo()
        msg = self.message(repo)
        write(repo, "stray.txt", "x\n")
        self.amend(repo, msg)
        stray = git(repo, "rev-parse", "HEAD")
        (repo / "stray.txt").unlink()
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "-F", "-", input=msg)
        git(repo, "tag", "-f", "q1/base")
        self.assertTrue(stray)
        self.assertIn("paths", self.check(repo))

    def test_base_tree_differs(self):
        self.assertIn("base-tree", self.add_files({"filters/a.lua": "tampered\n"}))

    def test_symlink(self):
        repo = self.repo()
        (repo / "filters" / "link").symlink_to("a.lua")
        self.amend(repo)
        self.assertIn("symlink-submodule", self.check(repo))

    def test_submodule(self):
        repo = self.repo()
        head = git(repo, "rev-parse", "HEAD")
        git(repo, "update-index", "--add", "--cacheinfo", f"160000,{head},filters/sub")
        git(repo, "commit", "-q", "--amend", "--no-edit")
        git(repo, "tag", "-f", "q1/base")
        self.assertIn("symlink-submodule", self.check(repo))

    def test_cr_in_tip(self):
        self.assertIn("cr", self.add_files({"filters/crlf.lua": b"a\r\nb\r\n"}))

    def test_secret_key_id(self):
        key = "AKIA" + "ABCDEFGHIJKLMNOP"
        self.assertIn("secret", self.add_files({"filters/s.lua": f"k = '{key}'\n"}))

    def test_secret_private_key(self):
        line = "-----BEGIN " + "RSA PRIVATE KEY-----\n"
        self.assertIn("secret", self.add_files({"filters/k.pem": line}))

    # --- tags
    def tag(self, name, rev="q1/base"):
        repo = self.repo()
        git(repo, "tag", name, rev)
        return repo

    def test_release_tag_on_seeded_commit(self):
        self.assertIn("tags", self.check(self.tag("v0.1.0")))

    def test_q1_shaped_tag_on_seeded_commit(self):
        self.assertIn("tags", self.check(self.tag("v1.11.6", "q1/base~1")))

    def test_stray_tag(self):
        self.assertIn("tags", self.check(self.tag("release-1.2")))

    def test_malformed_split_tag(self):
        self.assertIn("tags", self.check(self.tag("split/filters")))

    def test_repo_native_commits_and_tags_pass(self):
        repo = self.repo()
        commit(repo, "Add README (#1)\n", {"README.md": "hi\n"})
        git(repo, "tag", "v0.1.0")
        git(repo, "tag", "split/v0.1.0/filters")
        git(repo, "tag", "split/v0.1.0/formats/pdf/pandoc")
        self.assertEqual(self.check(repo), set())

    def test_missing_base_tag(self):
        repo = self.repo()
        git(repo, "tag", "-d", "q1/base")
        self.assertIn("base-tag", self.check(repo))


if __name__ == "__main__":
    unittest.main()
