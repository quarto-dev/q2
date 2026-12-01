#!/usr/bin/env python3
"""Tests for epic-lanes.py, run against scratch git repositories.

    python3 -I epic-lanes-test.py

The tests exercise the script as the agents do: a subprocess, with cwd in a worker worktree.
"""
import importlib.util
import os
import subprocess
import sys
import tempfile
import shutil
import time
import unittest
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "epic-lanes.py")
REL = "plans"  # the epic directory inside the scratch repository

spec = importlib.util.spec_from_file_location("epic_lanes", SCRIPT)
el = importlib.util.module_from_spec(spec)
spec.loader.exec_module(el)

CONFIG = """[epic]
name = "demo"
integration_branch = "feature/demo"
integration_workspace = "workspace-2"
branch_prefix = "plan/demo-"
{extra}
[[workers]]
workspace = "workspace-3"
[[workers]]
workspace = "workspace-4"

[chains]
{chains}

[gates]
plan = ["cargo test", "cargo clippy"]
block = ["cargo xtask verify"]
{tail}"""

TAIL = """
[classify]
ignore = ["notes/"]
couples = [["web", "a"]]

[classify.groups]
a = ["crates/a/"]
b = ["crates/b/"]
web = ["web/"]

[[rebase_notices]]
paths = ["web/"]
except = ["web/changelog.md"]
message = "Fix the commit hashes in web/changelog.md."
"""

# id: (depends-on, lane, files)
PLANS = {
    "1.1": ([], "B", []),
    "1.2": (["1.1"], "B", []),
    "2.1": ([], "A", []),
    "3.2": (["1.2", "2.1"], "B", []),
    "10.4": ("all", "A", []),
}
CHAINS = 'hot = ["2.1", "1.2"]'
NAMES = {"1.1": "01.1-a", "1.2": "01.2-b", "2.1": "02.1-c", "3.2": "03.2-d", "10.4": "10.4-e"}


def sh(*args, cwd, check=True):
    p = subprocess.run(args, cwd=cwd, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise AssertionError("%s failed: %s%s" % (args, p.stdout, p.stderr))
    return p


def plan_text(pid, deps, lane, files, status="draft  # x", body="body\n"):
    d = "all" if deps == "all" else "[" + ", ".join('"%s"' % x for x in deps) + "]"
    lines = ["---", "title: p%s" % pid, "status: %s" % status, 'id: "%s"' % pid, "depends-on: %s" % d]
    if lane:
        lines.append("lane: %s" % lane)
    if files:
        lines.append("files: [%s]" % ", ".join(files))
    return "\n".join(lines) + "\n---\n\n" + body


class Base(unittest.TestCase):
    plans = PLANS
    chains = CHAINS
    extra = ""
    tail = TAIL
    names = NAMES
    workspaces = (2, 3, 4)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        t = os.path.realpath(self.tmp.name)
        self.main = os.path.join(t, "main")
        os.makedirs(self.main)
        sh("git", "init", "-q", "-b", "feature/demo", cwd=self.main)
        sh("git", "config", "user.email", "t@example.com", cwd=self.main)
        sh("git", "config", "user.name", "t", cwd=self.main)
        self.write(self.main, REL + "/epic.toml", CONFIG.format(chains=self.chains, extra=self.extra, tail=self.tail))
        self.write(self.main, "crates/a/src/x.rs", "// x\n")
        self.write(self.main, "crates/a/src/y.rs", "// y\n")
        self.seed()
        sh("git", "add", "-A", cwd=self.main)
        sh("git", "commit", "-q", "-m", "init", cwd=self.main)
        sh("git", "switch", "-q", "--detach", cwd=self.main)
        self.wt = {}
        for n in self.workspaces:
            p = os.path.join(t, "workspace-%d" % n)
            if n == 2:
                sh("git", "worktree", "add", "-q", p, "feature/demo", cwd=self.main)
            else:
                sh("git", "worktree", "add", "-q", "--detach", p, "feature/demo", cwd=self.main)
            self.wt[n] = p
        self.epic = os.path.join(self.wt[2], REL)

    def seed(self):
        for pid, (deps, lane, files) in self.plans.items():
            self.write(self.main, "%s/%s.md" % (REL, self.names[pid]), plan_text(pid, deps, lane, files))

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, root, rel, text):
        p = os.path.join(root, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)

    def run_el(self, n, *args):
        return subprocess.run([sys.executable, "-I", SCRIPT, "--dir", self.epic, *args], cwd=self.wt[n],
                              capture_output=True, text=True)

    def lock(self):
        return os.path.join(sh("git", "rev-parse", "--path-format=absolute", "--git-common-dir", cwd=self.main).stdout.strip(),
                            "epic-lanes-demo-land.lock")

    def front(self, name):
        with open(os.path.join(self.epic, name)) as f:
            return el.parse_front(f.read())

    def finish_plan(self, n, pid, area="crates/a/src"):
        """Commit work (a file under `area`) plus status: done on the plan branch checked out in workspace-n."""
        w = self.wt[n]
        self.write(w, "%s/work-%s.txt" % (area, pid), "work\n")
        path = "%s/%s.md" % (REL, self.names[pid])
        with open(os.path.join(w, path)) as f:
            text = f.read()
        self.write(w, path, text.replace("status: draft  # x", "status: done"))
        sh("git", "add", "-A", cwd=w)
        sh("git", "commit", "-q", "-m", "plan %s" % pid, cwd=w)

    def land(self, n, pid, area="crates/a/src"):
        self.assertEqual(self.run_el(n, "claim", pid).returncode, 0)
        self.finish_plan(n, pid, area)
        r = self.run_el(n, "land")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("LANDED %s" % pid, r.stdout)


class FrontMatterTests(unittest.TestCase):
    def test_parse_scalars_lists_comments_and_block_lists(self):
        fm = el.parse_front('---\ntitle: \'x: y\'\nstatus: done  # why\nid: "3.10"\n'
                            'depends-on: ["3.2", 3.4]\nfiles:\n  - a/b.rs\n  - c/d.rs\nlane: B\n---\nbody\n')
        self.assertEqual(fm["title"], "x: y")
        self.assertEqual(fm["status"], "done")
        self.assertEqual(fm["id"], "3.10")
        self.assertEqual(fm["depends-on"], ["3.2", "3.4"])
        self.assertEqual(fm["files"], ["a/b.rs", "c/d.rs"])
        self.assertEqual(fm["lane"], "B")

    def test_set_front_replaces_inserts_and_quotes(self):
        t = '---\nstatus: draft\nfiles:\n  - a\n  - b\n---\n\nbody\n'
        t = el.set_front(t, "files", ["x", "y"])
        t = el.set_front(t, "id", "3.10")
        t = el.set_front(t, "depends-on", [])
        t = el.set_front(t, "depends-on", "all")
        fm = el.parse_front(t)
        self.assertEqual(fm["files"], ["x", "y"])
        self.assertEqual(fm["id"], "3.10")
        self.assertEqual(fm["depends-on"], "all")
        self.assertTrue(t.endswith("---\n\nbody\n"))
        self.assertEqual(el.parse_front(el.set_front("no front matter\n", "id", "1.1"))["id"], "1.1")

    def test_ids_and_natural_order(self):
        self.assertEqual(el.norm_id("03.6"), "3.6")
        self.assertEqual(el.norm_id("10.4"), "10.4")
        self.assertEqual(el.norm_id("06.5a"), "6.5a")
        self.assertEqual(sorted(["10.1", "6.5b", "6.5a", "3.2"], key=el.natural), ["3.2", "6.5a", "6.5b", "10.1"])


class Tests(Base):
    def test_check_passes(self):
        r = self.run_el(3, "check")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("5 plans", r.stdout)

    def test_check_finds_chain_cycle_unknown_dep_and_bad_lane(self):
        self.write(self.wt[2], REL + "/epic.toml", CONFIG.format(chains='hot = ["3.2", "1.1"]', extra="", tail=TAIL))
        r = self.run_el(3, "check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("cycle", r.stdout)
        self.write(self.wt[2], REL + "/02.1-c.md", plan_text("2.1", ["9.9"], "Q", []))
        sh("git", "commit", "-qam", "bad", cwd=self.wt[2])
        r = self.run_el(3, "check")
        self.assertIn("unknown plan 9.9", r.stdout)
        self.assertIn("lane Q", r.stdout)

    def test_next_prefers_own_lane_then_steals_and_resumes_orphans(self):
        self.assertTrue(self.run_el(3, "next").stdout.startswith("CLAIM 2.1"))   # lane A hint
        self.assertTrue(self.run_el(4, "next").stdout.startswith("CLAIM 1.1"))   # lane B hint
        sh("git", "branch", "plan/demo-2.1", "feature/demo", cwd=self.main)
        sh("git", "branch", "plan/demo-1.1", "feature/demo", cwd=self.main)
        self.assertTrue(self.run_el(3, "next").stdout.startswith("RESUME 1.1"))  # orphans first, lowest level
        sh("git", "branch", "-D", "plan/demo-1.1", cwd=self.main)
        sh("git", "branch", "-D", "plan/demo-2.1", cwd=self.main)

    def test_steal_when_own_lane_is_empty(self):
        self.write(self.wt[2], REL + "/02.1-c.md", plan_text("2.1", [], "B", []))
        sh("git", "commit", "-qam", "2.1 moves to lane B", cwd=self.wt[2])
        out = self.run_el(3, "next").stdout                                         # worker A: no lane-A plan ready
        self.assertTrue(out.startswith("STEAL 1.1"), out)

    def test_unknown_workspace_is_lane_less(self):
        w = os.path.join(os.path.dirname(self.wt[2]), "elsewhere")
        sh("git", "worktree", "add", "-q", "--detach", w, "feature/demo", cwd=self.main)
        r = subprocess.run([sys.executable, "-I", SCRIPT, "--dir", self.epic, "next"], cwd=w, capture_output=True, text=True)
        self.assertTrue(r.stdout.startswith("CLAIM 1.1 (no lane"), r.stdout)       # lowest level, natural order

    def test_claim_is_exclusive_and_gated(self):
        r = self.run_el(3, "claim", "2.1")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sh("git", "branch", "--show-current", cwd=self.wt[3]).stdout.strip(), "plan/demo-2.1")
        r2 = self.run_el(4, "claim", "2.1")
        self.assertEqual(r2.returncode, 3, r2.stderr)
        self.assertIn("in-progress", r2.stderr)
        r3 = self.run_el(4, "claim", "3.2")
        self.assertEqual(r3.returncode, 2, r3.stderr)
        self.assertIn("waiting on", r3.stderr)
        self.assertEqual(self.run_el(4, "claim", "1.2").returncode, 2)             # 1.1 not done, chain behind 2.1

    def test_land_requires_done_then_fast_forwards_and_commits_the_views(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        sh("git", "commit", "-q", "--allow-empty", "-m", "wip", cwd=self.wt[3])
        r = self.run_el(3, "land")
        self.assertEqual(r.returncode, 1)
        self.assertIn("status: done", r.stderr)
        self.finish_plan(3, "2.1")
        r = self.run_el(3, "land")                                                  # one call: nothing came in, so it lands
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("LANDED 2.1", r.stdout)
        self.assertIn("views redrawn", r.stdout)
        tip = sh("git", "rev-parse", "feature/demo", cwd=self.main).stdout.strip()
        self.assertEqual(sh("git", "rev-parse", "HEAD", cwd=self.wt[2]).stdout.strip(), tip)
        self.assertEqual(sh("git", "rev-parse", "HEAD", cwd=self.wt[3]).stdout.strip(), tip)
        self.assertEqual(sh("git", "branch", "--show-current", cwd=self.wt[3]).stdout.strip(), "")   # detached
        self.assertEqual(sh("git", "branch", "--list", "plan/demo-2.1", cwd=self.main).stdout.strip(), "")
        changed = sh("git", "show", "--name-only", "--format=%s", "HEAD", cwd=self.wt[2]).stdout.split()
        self.assertEqual(changed[:2], ["plan", "2.1"])                              # the views are in the LAST commit
        self.assertIn(REL + "/dag.svg", changed)
        self.assertIn(REL + "/status.md", changed)
        self.assertFalse(os.path.exists(self.lock()))                               # the lock is held only inside `land`
        with open(os.path.join(self.epic, "dag.svg")) as f:
            self.assertIn('fill="#c8e6c9" stroke="#1565c0"', f.read())              # 2.1: done, lane A (drawn by dot)

    def test_land_lands_over_independent_commits_without_a_regate(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1", "crates/a/src")
        self.finish_plan(4, "1.1", "crates/b/src")                                  # groups a and b are unrelated
        r = self.run_el(3, "land")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        r4 = self.run_el(4, "land")
        self.assertEqual(r4.returncode, 0, r4.stdout + r4.stderr)
        self.assertIn("LANDED 1.1", r4.stdout)
        self.assertIn("gate is still valid", r4.stdout)
        self.assertEqual(sh("git", "log", "--oneline", "--merges", cwd=self.wt[2]).stdout.strip(), "")
        with open(os.path.join(self.epic, "status.md")) as f:
            md = f.read()
        self.assertRegex(md, r"\| 2\.1 \| p2\.1 \| A \| 1 \| done \|")
        self.assertRegex(md, r"\| 1\.1 \| p1\.1 \| B \| 1 \| done \|")
        self.assertIn("2 of 5 plans done", md)                                      # views redrawn over A's views: no conflict

    def test_land_exits_6_when_incoming_commits_touch_the_gate_then_lands_on_the_rerun(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1", "crates/a/src")
        self.finish_plan(4, "1.1", "crates/a/src")                                  # the same group
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        r = self.run_el(4, "land")
        self.assertEqual(r.returncode, 6, r.stdout + r.stderr)
        self.assertIn("REBASED 1.1", r.stdout)
        self.assertIn("RETRY", r.stdout)
        self.assertIn("a", r.stdout.split("touch ")[1].split(",")[0].split("which")[0])
        self.assertFalse(os.path.exists(self.lock()))                               # nothing stays locked
        self.assertEqual(sh("git", "branch", "--show-current", cwd=self.wt[4]).stdout.strip(), "plan/demo-1.1")
        r = self.run_el(4, "land")                                                  # after the agent reran its gate
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("LANDED 1.1", r.stdout)

    def test_unknown_paths_fail_closed_and_notes_never_matter(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1", "elsewhere")                                     # in no group: `other`
        self.finish_plan(4, "1.1", "crates/b/src")
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        self.assertEqual(self.run_el(4, "land").returncode, 6)                      # unknown incoming path: affecting
        self.assertEqual(self.run_el(4, "land").returncode, 0)
        self.assertEqual(self.run_el(3, "claim", "1.2").returncode, 0)
        self.finish_plan(3, "1.2", "notes")
        self.assertEqual(self.run_el(3, "land").returncode, 0)

    def test_a_rebase_notice_exits_6_after_an_independent_rebase(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1", "crates/b/src")
        self.finish_plan(4, "1.1", "web")                                           # group web touches no b
        self.write(self.wt[4], "web/changelog.md", "x\n")
        sh("git", "add", "-A", cwd=self.wt[4])
        sh("git", "commit", "-qm", "changelog", cwd=self.wt[4])
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        r = self.run_el(4, "land")
        self.assertEqual(r.returncode, 6, r.stdout + r.stderr)
        self.assertIn("commit hashes", r.stdout)
        self.assertEqual(self.run_el(4, "land").returncode, 0)

    def test_a_couple_makes_web_and_a_affect_each_other(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1", "crates/a/src")
        self.finish_plan(4, "1.1", "web")
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        r = self.run_el(4, "land")
        self.assertEqual(r.returncode, 6, r.stdout + r.stderr)                      # couples = [["web", "a"]]
        self.assertIn("RETRY: the incoming commits touch a", r.stdout)

    def test_a_conflict_exits_5_and_releases_the_lock(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        for n, pid in ((3, "2.1"), (4, "1.1")):
            self.write(self.wt[n], "crates/a/src/x.rs", "// changed by %s\n" % pid)
            self.finish_plan(n, pid)
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        r = self.run_el(4, "land")
        self.assertEqual(r.returncode, 5, r.stdout + r.stderr)
        self.assertFalse(os.path.exists(self.lock()))
        self.assertEqual(self.run_el(4, "land").returncode, 4)                      # a rebase is still in progress
        self.assertEqual(self.run_el(4, "land", "--abort").returncode, 0)

    def test_the_lock_waits_then_gives_up_and_reclaims_a_dead_or_expired_holder(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        lock = self.lock()
        os.makedirs(lock)
        with open(os.path.join(lock, "holder"), "w") as f:                          # a live holder (this process), fresh lease
            f.write("plan/demo-9\n%f\n%d\n" % (time.time(), os.getpid()))
        env = dict(os.environ, EPIC_LANES_LOCK_WAIT="1")
        r = subprocess.run([sys.executable, "-I", SCRIPT, "--dir", self.epic, "land"], cwd=self.wt[3],
                           capture_output=True, text=True, env=env)
        self.assertEqual(r.returncode, 3, r.stdout + r.stderr)
        self.assertIn("plan/demo-9", r.stderr)
        with open(os.path.join(lock, "holder"), "w") as f:                          # a dead holder
            dead = subprocess.Popen([sys.executable, "-c", "pass"])
            dead.wait()
            f.write("plan/demo-9\n%f\n%d\n" % (time.time(), dead.pid))
        r = subprocess.run([sys.executable, "-I", SCRIPT, "--dir", self.epic, "land"], cwd=self.wt[3],
                           capture_output=True, text=True, env=env)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_an_expired_lease_is_reclaimed(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        lock = self.lock()
        os.makedirs(lock)
        with open(os.path.join(lock, "holder"), "w") as f:
            f.write("plan/demo-9\n%f\n%d\n" % (time.time() - 3600, os.getpid()))
        r = self.run_el(3, "land")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_abort_after_a_conflict_leaves_the_orphan_resumable(self):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        self.assertEqual(self.run_el(3, "land", "--abort").returncode, 0)
        sh("git", "switch", "-q", "--detach", "feature/demo", cwd=self.wt[3])
        self.assertTrue(self.run_el(4, "next").stdout.startswith("RESUME 2.1"))
        self.assertEqual(self.run_el(4, "claim", "2.1", "--resume").returncode, 0)

    def test_without_dot_a_landing_still_lands_and_doctor_says_why(self):
        bare = tempfile.mkdtemp()
        os.symlink(shutil.which("git"), os.path.join(bare, "git"))
        env = dict(os.environ, PATH=bare)                                           # git only: no dot
        def el_bare(n, *a):
            return subprocess.run([sys.executable, "-I", SCRIPT, "--dir", self.epic, *a], cwd=self.wt[n],
                                  capture_output=True, text=True, env=env)
        r = el_bare(3, "doctor")
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertIn("Graphviz `dot` is not on PATH", r.stdout)
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        r = el_bare(3, "land")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("LANDED 2.1", r.stdout)
        self.assertIn("dag.svg not redrawn", r.stderr)
        self.assertEqual(sh("git", "status", "--porcelain", "--untracked-files=no", cwd=self.wt[2]).stdout.strip(), "")
        with open(os.path.join(self.epic, "status.md")) as f:
            self.assertIn("done", f.read())                                         # status.md is still drawn
        self.assertEqual(el_bare(3, "views").returncode, 1)

    def test_doctor_notes_a_missing_classify_section(self):
        self.write(self.wt[2], REL + "/epic.toml", CONFIG.format(chains="", extra="", tail=""))
        sh("git", "add", "-A", cwd=self.wt[2])
        sh("git", "commit", "-qm", "no classify", cwd=self.wt[2])
        r = self.run_el(3, "doctor")
        self.assertEqual(r.returncode, 0, r.stdout)
        self.assertIn("NOTE: no [classify]", r.stdout)
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1")
        self.finish_plan(4, "1.1")
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        self.assertEqual(self.run_el(4, "land").returncode, 6)                      # everything counts: fail closed

    def test_classify_rejects_bad_config(self):
        self.write(self.wt[2], REL + "/epic.toml", CONFIG.format(chains="", extra="", tail='[classify]\ngraph = "npm"\n'))
        r = self.run_el(3, "check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("graph", r.stderr)

    def test_hot_file_chain_unblocks_after_earlier_plan_done(self):
        self.land(3, "2.1")
        self.land(4, "1.1")
        self.assertEqual(self.run_el(4, "claim", "1.2").returncode, 0)
        self.assertEqual(self.run_el(3, "claim", "3.2").returncode, 2)

    def test_untracked_files_do_not_block_claim_but_a_dirty_integration_blocks_land(self):
        self.write(self.wt[3], "untracked.txt", "x")
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        self.write(self.wt[2], REL + "/01.1-a.md", "changed\n")
        r = self.run_el(3, "land")
        self.assertEqual(r.returncode, 1)
        self.assertIn("uncommitted", r.stderr)

    def test_gate_lists_commands_and_the_group_boundary(self):
        r = self.run_el(3, "gate", "1.2")
        self.assertIn("cargo test", r.stdout)
        self.assertNotIn("GROUP BOUNDARY", r.stdout)                                # 1.1 of group 1 is not done
        r = self.run_el(3, "gate", "3.2")
        self.assertIn("GROUP BOUNDARY", r.stdout)                                   # 3.2 is alone in group 3
        self.assertIn("cargo xtask verify", r.stdout)
        self.assertEqual(self.run_el(3, "gate", "9.9").returncode, 1)

    def test_prompts_name_workspace_lane_and_protocol(self):
        r = self.run_el(3, "prompts")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("--- lane A (workspace-3) ---", r.stdout)
        self.assertIn("--- lane B (workspace-4) ---", r.stdout)
        self.assertIn("You are lane A in %s" % self.wt[3], r.stdout)
        self.assertIn(os.path.join(self.wt[2], REL, "worker-protocol.md"), r.stdout)
        self.assertIn("`cd`", r.stdout)

    def test_protocol_renders_every_placeholder_and_refuses_to_overwrite(self):
        r = self.run_el(2, "protocol")
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(os.path.join(self.epic, "worker-protocol.md")) as f:
            text = f.read()
        self.assertNotIn("{{", text)
        self.assertIn("| Lane A | `workspace-3`", text)
        self.assertIn("plan/demo-3.2", text)
        self.assertIn("cargo clippy", text)
        self.assertIn("project-rules", text)
        self.assertEqual(self.run_el(2, "protocol").returncode, 1)
        self.assertEqual(self.run_el(2, "protocol", "--force").returncode, 0)

    def test_doctor_flags_a_worker_on_a_plan_branch(self):
        self.assertEqual(self.run_el(3, "doctor").returncode, 0)
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        r = self.run_el(4, "doctor")
        self.assertEqual(r.returncode, 1)
        self.assertIn("workspace-3 is on a plan branch", r.stdout)

    @unittest.skipUnless(shutil.which("dot"), "Graphviz dot is not installed")
    def test_views_draw_every_plan_with_state_lane_and_worker(self):
        self.assertEqual(self.run_el(3, "claim", "1.1").returncode, 0)
        out = os.path.join(self.tmp.name, "views")
        r = self.run_el(3, "views", "--out", out)
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(os.path.join(out, "dag.svg")) as f:
            svg = f.read()
        root = ET.fromstring(svg)
        ns = "{http://www.w3.org/2000/svg}"
        nodes = {g.find(ns + "title").text: g for g in root.iter(ns + "g") if g.get("class") == "node"}
        edges = [g.find(ns + "title").text for g in root.iter(ns + "g") if g.get("class") == "edge"]
        self.assertEqual(sorted(nodes), sorted(NAMES))                              # every plan is drawn
        self.assertEqual(len(edges), 3)                                             # the closeout draws no edges
        self.assertIn('fill="#ffe082" stroke="#c62828"', svg)                       # 1.1 in progress, lane B
        self.assertIn('fill="#bbdefb" stroke="#1565c0"', svg)                       # 2.1 ready, lane A
        self.assertEqual([x.text for x in nodes["1.1"].iter(ns + "text")], ["1.1", "w3"])   # the worker doing 1.1
        alltext = " ".join("".join(root.itertext()).split())
        self.assertIn("lanes: A=workspace-3, B=workspace-4", alltext)
        self.assertIn("1 ready", alltext)
        self.assertNotIn("Generated by graphviz", svg)                              # the version comment would churn diffs


class CargoGraphTests(Base):
    """[classify] graph = "cargo": crates become groups, related through their dependency closure."""
    tail = '[classify]\ngraph = "cargo"\n'

    def seed(self):
        super().seed()
        self.write(self.main, "Cargo.toml", '[workspace]\nmembers = ["crates/*"]\nresolver = "2"\n')
        for name, dep in (("a", ""), ("b", 'a = { path = "../a" }\n'), ("c", "")):
            self.write(self.main, "crates/%s/Cargo.toml" % name,
                       '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\n%s' % (name, dep))
            self.write(self.main, "crates/%s/src/lib.rs" % name, "")

    def pair(self, area_mine, area_theirs):
        self.assertEqual(self.run_el(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_el(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1", area_theirs)
        self.finish_plan(4, "1.1", area_mine)
        self.assertEqual(self.run_el(3, "land").returncode, 0)
        return self.run_el(4, "land")

    def test_a_dependent_crate_is_affected_by_a_change_in_its_dependency(self):
        r = self.pair("crates/b/src", "crates/a/src")                               # b depends on a
        self.assertEqual(r.returncode, 6, r.stdout + r.stderr)
        self.assertIn("crate:a", r.stdout)

    def test_an_unrelated_crate_is_independent(self):
        r = self.pair("crates/c/src", "crates/a/src")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("gate is still valid", r.stdout)


class IntakeTests(Base):
    """Plans written before anyone thought about scheduling: no front matter ids, prose dependencies."""
    PROSE = {
        "01.1-a": ("Every dependency is a whole completed plan: nothing.", "Edits `crates/a/src/x.rs` and `y.rs` and `plan/demo-1.1`."),
        "01.2-b": ("Every dependency is a whole completed plan: [1.1](01.1-a.md).", "Edits `crates/a/src/x.rs`."),
        "02.1-c": ("Every dependency is a whole completed plan: nothing.", "Edits `crates/a/src/x.rs` and `other/z.rs`."),
        "03.2-d": ("Every dependency is a whole completed plan: [1.2](01.2-b.md), [2.1](02.1-c.md).", ""),
        "10.4-e": ("Every dependency is a whole completed plan: everything.", ""),
    }

    def seed(self):
        for stem, (dep, body) in self.PROSE.items():
            self.write(self.main, "%s/%s.md" % (REL, stem),
                       "---\ntitle: p%s\nstatus: draft\n---\n\n## Depends on\n\n%s\n\n## Scope\n\n%s\n" % (stem, dep, body))
        self.write(self.main, REL + "/index.md", "---\ntitle: index\n---\n\nnot a plan\n")

    def commit(self):
        sh("git", "add", "-A", cwd=self.wt[2])
        sh("git", "commit", "-qm", "intake", cwd=self.wt[2])

    def test_intake_derives_ids_dependencies_and_files(self):
        r = self.run_el(2, "intake")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("5 plans, 5 file(s) would change", r.stdout)
        self.assertEqual(self.front("01.1-a.md"), {"title": "p01.1-a", "status": "draft"})  # dry run writes nothing
        self.assertEqual(self.run_el(2, "intake", "--apply").returncode, 0)
        self.commit()
        plans = self.front("03.2-d.md")
        self.assertEqual(plans["id"], "3.2")
        self.assertEqual(plans["depends-on"], ["1.2", "2.1"])
        self.assertEqual(self.front("10.4-e.md")["depends-on"], "all")
        f11 = self.front("01.1-a.md")["files"]
        # the path, the bare name resolved by uniqueness; not the branch name, not a path with no root here
        self.assertEqual(sorted(f11), ["crates/a/src/x.rs", "crates/a/src/y.rs"])
        self.assertEqual(self.front("02.1-c.md")["files"], ["crates/a/src/x.rs"])
        r = self.run_el(2, "check")
        self.assertEqual(r.returncode, 0, r.stdout)
        self.assertIn("5 plans", r.stdout)
        self.assertEqual(self.run_el(2, "intake").returncode, 0)                    # idempotent
        self.assertIn("0 file(s) would change", self.run_el(2, "intake").stdout)

    def test_intake_leaves_an_explanatory_dependency_section_to_the_agent(self):
        long_ = ("Every dependency is a whole completed plan: Gordon doing a human step. Its visibility is a gate in "
                 "[plan 1.1](01.1-a.md), not here: the repository is public and pins a revision of the other repository, "
                 "so it must be public before the tag that this one pins.")
        self.write(self.wt[2], REL + "/03.2-d.md",
                   "---\ntitle: p\nstatus: draft\n---\n\n## Depends on\n\n%s\n\n## Scope\n\nx\n" % long_)
        self.commit()
        r = self.run_el(2, "intake", "--apply")
        self.assertEqual(r.returncode, 1)
        self.assertIn("3.2: the `## Depends on` section mixes links with explanation", r.stdout)
        self.assertNotIn("depends-on", self.front("03.2-d.md"))

    def test_intake_reports_a_cycle_and_an_unknown_dependency(self):
        self.write(self.wt[2], REL + "/01.1-a.md",
                   "---\ntitle: p\n---\n\n## Depends on\n\nEvery dependency is a whole completed plan: [3.2](03.2-d.md), [9.9](99.9-z.md).\n")
        self.commit()
        r = self.run_el(2, "intake")
        self.assertEqual(r.returncode, 1)
        self.assertIn("cycle", r.stdout)
        self.assertIn("unknown plan 9.9", r.stdout)

    def test_intake_notes_oversized_plans(self):
        self.write(self.wt[2], REL + "/01.1-a.md",
                   "---\ntitle: p\n---\n\n## Depends on\n\nnothing\n\n## Checklist\n\n" + "- [ ] item\n" * 45)
        self.commit()
        self.assertIn("45 checklist items", self.run_el(2, "intake").stdout)


class SchedulingTests(Base):
    # a wide layer then a join: a1..a4 are independent, z needs all four, y needs only a1
    plans = {"a1": ([], None, ["crates/a/src/x.rs"]), "a2": ([], None, ["crates/a/src/x.rs"]),
             "a3": ([], None, []), "a4": ([], None, []), "z": (["a1", "a2", "a3", "a4"], None, []),
             "y": (["a1"], None, [])}
    names = {k: "0%s-%s" % (i, k) for i, k in enumerate(plans)}
    chains = ""

    def test_chains_proposes_unordered_plans_that_share_a_file(self):
        r = self.run_el(2, "chains")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn('x-rs = ["a1", "a2"]', r.stdout)

    def test_chains_leaves_out_plans_that_dependencies_already_order(self):
        # y edits x.rs too, but it depends on both a1 and a2: it needs no chain, they do
        self.write(self.wt[2], REL + "/05-y.md", plan_text("y", ["a1", "a2"], None, ["crates/a/src/x.rs"]))
        sh("git", "commit", "-qam", "y edits x.rs too", cwd=self.wt[2])
        r = self.run_el(2, "chains")
        self.assertIn('x-rs = ["a1", "a2"]', r.stdout)
        self.assertNotIn('"y"', r.stdout)

    def test_chains_says_so_when_nothing_overlaps(self):
        self.write(self.wt[2], REL + "/01-a2.md", plan_text("a2", [], None, ["crates/a/src/y.rs"]))
        sh("git", "commit", "-qam", "a2 moves off x.rs", cwd=self.wt[2])
        self.assertIn("no hot-file overlap", self.run_el(2, "chains").stdout)

    def test_schedule_reports_bottlenecks_and_what_another_worker_buys(self):
        r = self.run_el(2, "schedule", "--workers", "2")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("6 plans left (6 units of work), 2 worker(s)", r.stdout)
        self.assertIn("critical path: 2 units", r.stdout)                           # a plan, then z or y
        self.assertIn("with 3 workers: finish", r.stdout)
        self.assertIn("lane A:", r.stdout)
        self.assertIn("lane B:", r.stdout)
        # with 4 workers the wide layer runs at once: finish 2 (a1..a4, then z and y together)
        r4 = self.run_el(2, "schedule", "--workers", "4")
        self.assertIn("simulated finish 2", r4.stdout)

    def test_schedule_apply_writes_lane_hints_that_check_accepts(self):
        r = self.run_el(2, "schedule", "--workers", "2", "--apply")
        self.assertEqual(r.returncode, 0, r.stderr)
        for stem in self.names.values():
            fm = self.front(stem + ".md")
            self.assertIn(fm["lane"], ("A", "B"))
        sh("git", "commit", "-qam", "lanes", cwd=self.wt[2])
        self.assertEqual(self.run_el(3, "check").returncode, 0)

    def test_schedule_skips_done_plans(self):
        self.write(self.wt[2], REL + "/00-a1.md", plan_text("a1", [], None, [], status="done"))
        sh("git", "commit", "-qam", "a1 done", cwd=self.wt[2])
        self.assertIn("5 plans left", self.run_el(2, "schedule", "--workers", "2").stdout)

    def test_critical_path_priority_orders_next(self):
        # a4 heads a long chain (a4 -> w, size 3): level order still starts with a1, critical-path order with a4
        self.write(self.wt[2], REL + "/09-w.md", el.set_front(plan_text("w", ["a4"], None, []), "size", 3))
        sh("git", "add", "-A", cwd=self.wt[2])
        sh("git", "commit", "-qm", "w", cwd=self.wt[2])
        self.assertTrue(self.run_el(3, "next").stdout.startswith("CLAIM a1"))
        self.write(self.wt[2], REL + "/epic.toml", CONFIG.format(chains="", extra='priority = "critical-path"', tail=TAIL))
        out = self.run_el(3, "next").stdout
        self.assertTrue(out.startswith("CLAIM a4"), out)


if __name__ == "__main__":
    unittest.main()
