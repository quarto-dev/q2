import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from fixture import ENV, ROOT, TREES, commit, git, make_q1, make_seed, write

PREFIXES = [t if t.startswith("tests/") else f"src/resources/{t}" for t in TREES]


def run(script, *args, env=None, cwd=None):
    r = subprocess.run(["python3", "-I", str(ROOT / "scripts" / script), *map(str, args)],
                       capture_output=True, text=True, env=dict(ENV, **(env or {})), cwd=cwd)
    assert "Traceback" not in r.stderr, r.stderr
    return r.returncode, r.stdout + r.stderr, r.stdout


class Release(unittest.TestCase):
    """A seeded repo with a bare remote, published with scripts/publish-splits."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.repo = make_seed(self.tmp, make_q1(self.tmp))
        git(self.repo, "switch", "-q", "-c", "main")
        self.remote = self.tmp / "remote.git"
        git(self.tmp, "init", "-q", "--bare", str(self.remote))
        self.n = 0

    def release(self, tag, content=None):
        if content:
            commit(self.repo, f"Change for {tag}\n", {f"{t}/a.lua": content for t in TREES})
        git(self.repo, "tag", tag)
        git(self.repo, "push", "-q", str(self.remote), "main", f"refs/tags/{tag}")
        return self.publish("--release", tag)

    def publish(self, *args):
        self.n += 1
        return run("publish-splits", "--repo", self.repo, "--remote", self.remote,
                   "--out", self.tmp / f"splits{self.n}", *args)

    def refs(self, pattern):
        return dict(reversed(l.split("\t")) for l in
                    git(self.repo, "ls-remote", str(self.remote), pattern).splitlines())

    def test_main_push_publishes_branches_only(self):
        git(self.repo, "push", "-q", str(self.remote), "main")
        code, out, _ = self.publish()
        self.assertEqual(code, 0, out)
        self.assertEqual(len(self.refs("refs/heads/split/*")), 6)
        self.assertEqual(self.refs("refs/tags/split/*"), {})

    def test_release_publishes_six_tags_and_a_rerun_is_accepted(self):
        code, out, _ = self.release("v0.1.0", "one\n")
        self.assertEqual(code, 0, out)
        self.assertEqual(sorted(self.refs("refs/tags/split/v0.1.0/*")),
                         sorted(f"refs/tags/split/v0.1.0/{t}" for t in TREES))
        self.assertEqual(self.refs("refs/heads/split/*"), {})
        self.assertEqual(self.publish("--release", "v0.1.0")[0], 0)

    def test_next_release_appends_and_checks_the_previous_one(self):
        self.release("v0.1.0", "one\n")
        code, out, _ = self.release("v0.1.1", "two\n")
        self.assertEqual(code, 0, out)

    def test_moved_published_tag_fails(self):
        self.release("v0.1.0", "one\n")
        ref = "refs/tags/split/v0.1.0/filters"
        git(self.remote, "update-ref", ref, git(self.remote, "rev-parse", f"{ref}~1"))
        code, out, _ = self.release("v0.1.1", "two\n")
        self.assertNotEqual(code, 0)
        self.assertIn("split/v0.1.0/filters", out)
        self.assertEqual(self.refs("refs/tags/split/v0.1.1/*"), {})

    def test_half_published_release_fails(self):
        self.release("v0.1.0", "one\n")
        git(self.remote, "update-ref", "-d", "refs/tags/split/v0.1.0/filters")
        code, out, _ = self.release("v0.1.1", "two\n")
        self.assertNotEqual(code, 0)
        self.assertIn("lacks", out)

    def manifest(self, tag):
        out = self.tmp / f"splits{self.n}"
        code, text, stdout = run("make-manifest", "--repo", self.repo, "--release", tag,
                                 "--splits", out)
        self.assertEqual(code, 0, text)
        return json.loads(stdout)

    def test_manifest(self):
        self.release("v0.1.0", "one\n")
        m = self.manifest("v0.1.0")
        head = git(self.repo, "rev-parse", "v0.1.0")
        self.assertEqual((m["schema"], m["release"], m["commit"]), (1, "v0.1.0", head))
        self.assertEqual(m["root_tree"], git(self.repo, "rev-parse", "v0.1.0^{tree}"))
        self.assertEqual(sorted(m["trees"]), sorted(TREES))
        for tree, entry in m["trees"].items():
            self.assertEqual(entry["tree"], git(self.repo, "rev-parse", f"v0.1.0:{tree}"))
            self.assertEqual(entry["split"],
                             self.refs(f"refs/tags/split/v0.1.0/{tree}")
                             [f"refs/tags/split/v0.1.0/{tree}"])


class VerifyQ1Subtrees(Release):
    """A quarto-cli stand-in that takes the split tags as squashed subtrees."""

    def setUp(self):
        super().setUp()
        self.manifests = {}
        for tag, content in (("v0.1.0", "one\n"), ("v0.2.0", "two\n")):
            code, out, _ = self.release(tag, content)
            self.assertEqual(code, 0, out)
            path = self.tmp / f"{tag}.json"
            path.write_text(json.dumps(self.manifest(tag)))
            self.manifests[tag] = path
        self.q1 = self.tmp / "consumer"
        self.q1.mkdir()
        git(self.q1, "init", "-q", "-b", "main")
        commit(self.q1, "start\n", {"x": "x\n"})

    def take(self, tag, verb, trees=TREES):
        for tree in trees:
            prefix = PREFIXES[TREES.index(tree)]
            git(self.q1, "subtree", verb, "--squash", "-q", "--prefix", prefix,
                str(self.remote), f"refs/tags/split/{tag}/{tree}")

    def verify(self, tag):
        code, out, _ = run("verify-q1-subtrees", "--manifest", self.manifests[tag],
                           "--q1", self.q1)
        return code, out

    def test_add_then_pull_passes(self):
        self.take("v0.1.0", "add")
        self.assertEqual(self.verify("v0.1.0")[0], 0)
        self.take("v0.2.0", "pull")
        code, out = self.verify("v0.2.0")
        self.assertEqual(code, 0, out)

    def test_pull_of_one_row_only_fails(self):
        self.take("v0.1.0", "add")
        self.take("v0.2.0", "pull", ["filters"])
        code, out = self.verify("v0.2.0")
        self.assertEqual(code, 1, out)
        self.assertIn("formats/pdf/pandoc", out)

    def test_rollback_to_an_older_release_fails(self):
        self.take("v0.2.0", "add")
        self.take("v0.1.0", "pull")
        code, out = self.verify("v0.1.0")
        self.assertEqual(code, 1, out)
        self.assertIn("does not descend", out)

    def test_changed_tree_fails(self):
        self.take("v0.1.0", "add")
        commit(self.q1, "local edit\n", {"src/resources/filters/a.lua": "edit\n"})
        code, out = self.verify("v0.1.0")
        self.assertEqual(code, 1, out)
        self.assertIn("filters", out)


for name in [n for n in vars(Release) if n.startswith("test_")]:
    setattr(VerifyQ1Subtrees, name, None)

STUB = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
state = Path(os.environ["GH_STATE"])
data = json.loads(state.read_text()) if state.exists() else {"labels": [], "issues": [], "log": []}
a = sys.argv[1:]
def opt(name): return a[a.index(name) + 1] if name in a else None
def body(): return Path(opt("--body-file")).read_text()
data["log"].append(" ".join(a[:2]))
if a[:2] == ["label", "create"]:
    data["labels"].append(a[2])
elif a[:2] == ["issue", "list"]:
    print(json.dumps([i for i in data["issues"] if i["open"]]))
elif a[:2] == ["issue", "create"]:
    assert opt("--label") in data["labels"]
    data["issues"].append({"number": len(data["issues"]) + 1, "open": True, "body": body(), "comments": []})
elif a[:2] == ["issue", "comment"]:
    data["issues"][int(a[2]) - 1]["comments"].append({"body": body()})
elif a[:2] == ["issue", "close"]:
    data["issues"][int(a[2]) - 1]["open"] = False
state.write_text(json.dumps(data))
"""


@unittest.skipIf(os.name == "nt", "the gh stub is a shebang script")
class RollingIssue(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        write(self.tmp, "bin/gh", STUB)
        (self.tmp / "bin/gh").chmod(0o755)

    def step(self, code, text):
        (self.tmp / "report").write_text(text)
        rc, out, _ = run("rolling-issue", "--code", code, "--report", self.tmp / "report",
                         env={"PATH": f"{self.tmp / 'bin'}{os.pathsep}{os.environ['PATH']}",
                              "GH_STATE": str(self.tmp / "state.json")})
        self.assertEqual(rc, 0, out)
        state = self.tmp / "state.json"
        return json.loads(state.read_text()) if state.exists() else {"issues": []}

    def test_sequence(self):
        d = self.step(0, "CLEAN: 0\n")
        self.assertEqual(d["issues"], [])
        d = self.step(1, "FAILING: aaa one\ncounts 1\n")
        self.assertEqual(len(d["issues"]), 1)
        d = self.step(1, "FAILING: aaa one\ncounts 2\n")
        self.assertEqual(d["issues"][0]["comments"], [])
        d = self.step(1, "FAILING: bbb two\n")
        self.assertEqual(len(d["issues"][0]["comments"]), 1)
        d = self.step(1, "FAILING: bbb two\nmore\n")
        self.assertEqual(len(d["issues"][0]["comments"]), 1)
        d = self.step(0, "CLEAN: 2\n")
        self.assertFalse(d["issues"][0]["open"])

    def test_infrastructure_failure_leaves_the_issue_alone(self):
        self.assertEqual(self.step(3, "infrastructure failure\n")["issues"], [])

    def test_param_guard_says_recapture(self):
        d = self.step(4, "CLEAN: 1\n")
        self.assertTrue(d["issues"][0]["body"].startswith("recapture"))


if __name__ == "__main__":
    unittest.main()
