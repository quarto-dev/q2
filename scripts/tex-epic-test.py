#!/usr/bin/env python3
"""Tests for scripts/tex-epic.py, run against a scratch git repository.

    python3 -I scripts/tex-epic-test.py
"""
import os
import subprocess
import sys
import tempfile
import time
import unittest
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "tex-epic.py")

EPIC = """# epic

## Dependency index

```text
1.1: -    1.2: 1.1    2.1: -    3.2: 1.2, 2.1    10.4: every plan
```
"""
PROTOCOL = """# protocol

```text
# tex-epic:lanes
A: 2.1
B: 1.1 1.2
C: 3.2 10.4
```

```text
# tex-epic:chains
hot: 2.1 1.2
```
"""
PLAN_DIR = "claude-notes/plans/2026-11-18-tex-output-epic"
NAMES = {"1.1": "01.1-a", "1.2": "01.2-b", "2.1": "02.1-c", "3.2": "03.2-d", "10.4": "10.4-e"}


def sh(*args, cwd, check=True):
    p = subprocess.run(args, cwd=cwd, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise AssertionError("%s failed: %s%s" % (args, p.stdout, p.stderr))
    return p


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        t = self.tmp.name
        self.main = os.path.join(t, "main")
        os.makedirs(self.main)
        sh("git", "init", "-q", "-b", "feature/tex-output", cwd=self.main)
        sh("git", "config", "user.email", "t@example.com", cwd=self.main)
        sh("git", "config", "user.name", "t", cwd=self.main)
        os.makedirs(os.path.join(self.main, PLAN_DIR))
        self.write(self.main, "claude-notes/plans/2026-09-23-pandoc-hybrid-latex.md", EPIC)
        self.write(self.main, PLAN_DIR + "/worker-protocol.md", PROTOCOL)
        for pid, name in NAMES.items():
            self.write(self.main, "%s/%s.md" % (PLAN_DIR, name),
                       "---\ntitle: p%s\nstatus: draft  # x\n---\n\nbody\n" % pid)
        sh("git", "add", "-A", cwd=self.main)
        sh("git", "commit", "-q", "-m", "init", cwd=self.main)
        # the integration branch must live in a worktree named workspace-2
        sh("git", "switch", "-q", "--detach", cwd=self.main)
        self.wt = {}
        for n in (2, 3, 4):
            p = os.path.join(t, "workspace-%d" % n)
            if n == 2:
                sh("git", "worktree", "add", "-q", p, "feature/tex-output", cwd=self.main)
            else:
                sh("git", "worktree", "add", "-q", "--detach", p, "feature/tex-output", cwd=self.main)
            self.wt[n] = p

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, root, rel, text):
        p = os.path.join(root, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)

    def run_tex(self, n, *args, svg=None):
        # a landing redraws the DAG: never let a test write the real picture
        env = dict(os.environ, TEX_EPIC_DAG_SVG=svg or os.path.join(self.tmp.name, "dag.svg"))
        return subprocess.run([sys.executable, "-I", SCRIPT, *args], cwd=self.wt[n],
                              capture_output=True, text=True, env=env)

    def finish_plan(self, n, pid):
        """Commit work plus status: done on the plan branch checked out in workspace-n."""
        w = self.wt[n]
        self.write(w, "work-%s.txt" % pid, "work\n")
        path = "%s/%s.md" % (PLAN_DIR, NAMES[pid])
        with open(os.path.join(w, path)) as f:
            text = f.read()
        self.write(w, path, text.replace("status: draft  # x", "status: done"))
        sh("git", "add", "-A", cwd=w)
        sh("git", "commit", "-q", "-m", "plan %s" % pid, cwd=w)


class Tests(Base):
    def test_check_passes(self):
        r = self.run_tex(3, "check")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("5 plans", r.stdout)

    def test_check_finds_chain_cycle(self):
        self.write(self.wt[2], PLAN_DIR + "/worker-protocol.md",
                   PROTOCOL.replace("hot: 2.1 1.2", "hot: 3.2 1.1"))
        sh("git", "commit", "-qam", "bad chain", cwd=self.wt[2])
        r = self.run_tex(3, "check")
        self.assertEqual(r.returncode, 1)
        self.assertIn("cycle", r.stdout)

    def test_next_prefers_own_lane_then_steals(self):
        self.assertTrue(self.run_tex(3, "next").stdout.startswith("CLAIM 2.1"))   # lane A
        self.assertTrue(self.run_tex(4, "next").stdout.startswith("CLAIM 1.1"))   # lane B
        sh("git", "branch", "plan/tex-1.1", "feature/tex-output", cwd=self.main)
        sh("git", "branch", "plan/tex-2.1", "feature/tex-output", cwd=self.main)
        # both orphaned: resumed first, lowest level first
        self.assertTrue(self.run_tex(3, "next").stdout.startswith("RESUME 1.1"))

    def test_claim_is_exclusive_and_gated(self):
        r = self.run_tex(3, "claim", "2.1")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sh("git", "branch", "--show-current", cwd=self.wt[3]).stdout.strip(), "plan/tex-2.1")
        r2 = self.run_tex(4, "claim", "2.1")
        self.assertEqual(r2.returncode, 3, r2.stderr)
        self.assertIn("in-progress", r2.stderr)
        r3 = self.run_tex(4, "claim", "3.2")
        self.assertEqual(r3.returncode, 2, r3.stderr)          # blocked by dependencies
        self.assertIn("waiting on", r3.stderr)
        # 1.2 depends on 1.1 and is hot-file gated behind 2.1 (not done)
        self.assertEqual(self.run_tex(4, "claim", "1.2").returncode, 2)

    def test_land_requires_done_status_then_fast_forwards(self):
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        sh("git", "commit", "-q", "--allow-empty", "-m", "wip", cwd=self.wt[3])
        r = self.run_tex(3, "land")
        self.assertEqual(r.returncode, 1)
        self.assertIn("status: done", r.stderr)
        self.finish_plan(3, "2.1")
        r = self.run_tex(3, "land")                  # nothing came in: lands in one step
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("LANDED 2.1", r.stdout)
        self.assertFalse(os.path.exists(os.path.join(self.main, ".git", "tex-epic-land.lock")))
        tip = sh("git", "rev-parse", "feature/tex-output", cwd=self.main).stdout.strip()
        self.assertEqual(sh("git", "rev-parse", "HEAD", cwd=self.wt[2]).stdout.strip(), tip)
        self.assertTrue(os.path.exists(os.path.join(self.wt[2], "work-2.1.txt")))
        self.assertEqual(sh("git", "branch", "--list", "plan/tex-2.1", cwd=self.main).stdout.strip(), "")
        st = self.run_tex(3, "status").stdout
        self.assertIn("2.1   lane A  level 1  done", st)

    def test_overlapping_incoming_rebases_and_asks_for_a_regate(self):
        for n, pid in ((3, "2.1"), (4, "1.1")):
            self.assertEqual(self.run_tex(n, "claim", pid).returncode, 0)
            self.finish_plan(n, pid)                 # both edit top-level files: group "other"
        self.assertEqual(self.run_tex(3, "land").returncode, 0)
        r = self.run_tex(4, "land")
        self.assertEqual(r.returncode, 6, r.stderr)
        self.assertIn("REBASED 1.1", r.stdout)
        self.assertIn("1 integration commits came in", r.stdout)
        self.assertIn("RETRY", r.stdout)
        self.assertEqual(sh("git", "branch", "--show-current", cwd=self.wt[4]).stdout.strip(), "plan/tex-1.1")
        self.assertFalse(os.path.exists(os.path.join(self.main, ".git", "tex-epic-land.lock")))
        r = self.run_tex(4, "land")                  # the agent regated: now at the tip, lands
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("LANDED 1.1", r.stdout)
        self.assertEqual(sh("git", "log", "--oneline", "--merges", cwd=self.wt[2]).stdout.strip(), "")

    def test_independent_incoming_lands_without_a_regate(self):
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        self.assertEqual(self.run_tex(4, "claim", "1.1").returncode, 0)
        self.finish_plan(3, "2.1")
        w = self.wt[4]                               # 1.1 changes only a note under claude-notes/
        path = "%s/%s.md" % (PLAN_DIR, NAMES["1.1"])
        with open(os.path.join(w, path)) as f:
            text = f.read()
        self.write(w, path, text.replace("status: draft  # x", "status: done"))
        sh("git", "add", "-A", cwd=w)
        sh("git", "commit", "-q", "-m", "plan 1.1", cwd=w)
        # 2.1 lands a code-ish file (group other) while 1.1 only has notes: other still matters
        self.assertEqual(self.run_tex(3, "land").returncode, 0)
        r = self.run_tex(4, "land")
        self.assertEqual(r.returncode, 6, r.stderr)  # an unknown path is never assumed harmless
        # a notes-only incoming commit is independent of everything
        sh("git", "switch", "-q", "--detach", "feature/tex-output", cwd=self.wt[3])
        self.assertEqual(self.run_tex(3, "claim", "2.1", "--resume").returncode, 2)

    def test_notes_only_incoming_is_independent(self):
        self.assertEqual(self.run_tex(4, "claim", "1.1").returncode, 0)
        self.finish_plan(4, "1.1")
        iw = self.wt[2]                              # simulate a landed notes-only plan
        self.write(iw, "claude-notes/other-note.md", "n\n")
        sh("git", "add", "-A", cwd=iw)
        sh("git", "commit", "-q", "-m", "notes", cwd=iw)
        r = self.run_tex(4, "land")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("independent", r.stdout)
        self.assertIn("LANDED 1.1", r.stdout)

    def test_rebase_conflict_exits_5_and_releases_the_lock(self):
        self.assertEqual(self.run_tex(4, "claim", "1.1").returncode, 0)
        self.write(self.wt[4], "same.txt", "mine\n")
        sh("git", "add", "-A", cwd=self.wt[4])
        sh("git", "commit", "-q", "-m", "mine", cwd=self.wt[4])
        self.finish_plan(4, "1.1")
        self.write(self.wt[2], "same.txt", "theirs\n")
        sh("git", "add", "-A", cwd=self.wt[2])
        sh("git", "commit", "-q", "-m", "theirs", cwd=self.wt[2])
        r = self.run_tex(4, "land")
        self.assertEqual(r.returncode, 5, r.stderr)
        self.assertFalse(os.path.exists(os.path.join(self.main, ".git", "tex-epic-land.lock")))
        self.assertEqual(self.run_tex(4, "land").returncode, 4)   # rebase still in progress
        self.assertEqual(self.run_tex(4, "land", "--abort").returncode, 0)

    def test_lock_waits_then_reclaims_dead_or_expired_leases(self):
        lock = os.path.join(self.main, ".git", "tex-epic-land.lock")
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        os.makedirs(lock)                            # a live holder (this test process): wait, then exit 3
        with open(os.path.join(lock, "holder"), "w") as f:
            f.write("plan/tex-x\n%f\n%d\n" % (time.time(), os.getpid()))
        env = dict(os.environ, TEX_EPIC_LOCK_WAIT="2", TEX_EPIC_DAG_SVG=os.path.join(self.tmp.name, "d.svg"))
        r = subprocess.run([sys.executable, "-I", SCRIPT, "land"], cwd=self.wt[3], capture_output=True,
                           text=True, env=env)
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assertIn("plan/tex-x", r.stderr)
        with open(os.path.join(lock, "holder"), "w") as f:   # holder process gone: reclaimed at once
            f.write("plan/tex-x\n%f\n%d\n" % (time.time(), 2 ** 22 + 12345))
        self.assertEqual(self.run_tex(3, "land").returncode, 0)
        self.assertFalse(os.path.exists(lock))

    def test_expired_lease_is_reclaimed(self):
        lock = os.path.join(self.main, ".git", "tex-epic-land.lock")
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        os.makedirs(lock)
        with open(os.path.join(lock, "holder"), "w") as f:
            f.write("plan/tex-x\n%f\n%d\n" % (time.time() - 3600, os.getpid()))
        self.assertEqual(self.run_tex(3, "land").returncode, 0)

    def test_dag_draws_every_plan_with_state_and_lane(self):
        out = os.path.join(self.tmp.name, "out.svg")
        self.assertEqual(self.run_tex(3, "claim", "1.1").returncode, 0)
        r = self.run_tex(3, "dag", "--out", out)
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(out) as f:
            svg = f.read()
        ET.fromstring(svg)                                          # well-formed XML
        for pid in NAMES:
            self.assertIn(">%s</text>" % pid, svg)
        self.assertIn('fill="#ffe082" stroke="#c62828"', svg)       # 1.1: in progress, lane B
        self.assertIn('fill="#bbdefb" stroke="#1565c0"', svg)       # 2.1: ready, lane A
        self.assertIn('fill="#eeeeee" stroke="#2e7d32"', svg)       # 3.2: blocked, lane C
        self.assertEqual(svg.count("<path"), 3)                     # 1.2<-1.1, 3.2<-1.2, 3.2<-2.1; 10.4 has none
        self.assertIn("0 of 5 plans done", svg)

    def test_land_redraws_the_dag_and_survives_a_bad_path(self):
        out = os.path.join(self.tmp.name, "land.svg")
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        fin = self.run_tex(3, "land", svg=out)
        self.assertEqual(fin.returncode, 0, fin.stderr)
        self.assertIn("Redrew the plan DAG", fin.stdout)
        with open(out) as f:
            self.assertIn('fill="#c8e6c9" stroke="#1565c0"', f.read())  # 2.1: done, lane A
        # an unwritable path warns and still lands
        blocker = os.path.join(self.tmp.name, "blocker")
        open(blocker, "w").close()
        self.assertEqual(self.run_tex(4, "claim", "1.1").returncode, 0)
        self.finish_plan(4, "1.1")
        fin = self.run_tex(4, "land", svg=os.path.join(blocker, "x.svg"))
        self.assertEqual(fin.returncode, 0, fin.stderr)
        self.assertIn("LANDED 1.1", fin.stdout)
        self.assertIn("could not redraw", fin.stderr)

    def test_hot_file_chain_unblocks_after_earlier_plan_done(self):
        # finish 1.1 and 2.1 so that 1.2's dependency and chain are both satisfied
        for n, pid in ((3, "2.1"), (4, "1.1")):
            self.assertEqual(self.run_tex(n, "claim", pid).returncode, 0)
            self.finish_plan(n, pid)
            r = self.run_tex(n, "land")
            if r.returncode == 6:                    # the other plan's commit came in: regate, land again
                r = self.run_tex(n, "land")
            self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.run_tex(4, "claim", "1.2").returncode, 0)
        self.assertEqual(self.run_tex(3, "claim", "3.2").returncode, 2)   # needs 1.2 done

    def test_orphan_resume(self):
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        # the agent ends: its worktree leaves the plan branch, so the plan is orphaned
        sh("git", "switch", "-q", "--detach", "feature/tex-output", cwd=self.wt[3])
        self.assertTrue(self.run_tex(4, "next").stdout.startswith("RESUME 2.1"))
        self.assertEqual(self.run_tex(4, "claim", "2.1", "--resume").returncode, 0)

    def test_untracked_files_do_not_block_claim(self):
        self.write(self.wt[3], "untracked.txt", "x")
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)

    def test_dirty_integration_worktree_blocks_land(self):
        self.assertEqual(self.run_tex(3, "claim", "2.1").returncode, 0)
        self.finish_plan(3, "2.1")
        self.write(self.wt[2], PLAN_DIR + "/worker-protocol.md", "changed\n")
        r = self.run_tex(3, "land")
        self.assertEqual(r.returncode, 1)
        self.assertIn("uncommitted", r.stderr)


def load_module():
    import importlib.util
    spec = importlib.util.spec_from_file_location("tex_epic", SCRIPT)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


class OverlapTests(unittest.TestCase):
    """The classification that decides whether a landed commit can invalidate a gate."""

    def setUp(self):
        self.m = load_module()
        dirs = {"crates/core": "core", "crates/leaf": "leaf", "crates/app": "app", "crates/solo": "solo"}
        deps = {"core": set(), "leaf": {"core"}, "app": {"leaf"}, "solo": set()}
        self.g = (dirs, deps)

    def hit(self, mine, theirs):
        gr = self.m.groups_of
        return self.m.overlap(gr(mine, self.g), gr(theirs, self.g), self.g)

    def test_notes_never_overlap(self):
        self.assertEqual(self.hit(["crates/core/a.rs"], ["claude-notes/x.md"]), [])
        self.assertEqual(self.hit(["claude-notes/y.md"], ["crates/core/a.rs"]), [])

    def test_unrelated_crates_are_independent(self):
        self.assertEqual(self.hit(["crates/solo/a.rs"], ["crates/core/b.rs"]), [])

    def test_dependencies_and_dependents_overlap_both_ways(self):
        self.assertEqual(self.hit(["crates/leaf/a.rs"], ["crates/core/b.rs"]), ["crate:core"])
        self.assertEqual(self.hit(["crates/leaf/a.rs"], ["crates/app/b.rs"]), ["crate:app"])
        self.assertEqual(self.hit(["crates/core/a.rs"], ["crates/app/b.rs"]), ["crate:app"])

    def test_unknown_paths_always_matter(self):
        self.assertEqual(self.hit(["crates/solo/a.rs"], ["Cargo.lock"]), ["other"])
        self.assertEqual(self.hit(["Cargo.toml"], ["crates/core/b.rs"]), ["crate:core"])

    def test_web_and_docs_groups(self):
        self.assertEqual(self.hit(["hub-client/src/a.ts"], ["hub-client/src/b.ts"]), ["web"])
        self.assertEqual(self.hit(["crates/solo/a.rs"], ["hub-client/src/b.ts"]), ["web"])
        self.assertEqual(self.hit(["hub-client/src/a.ts"], ["crates/solo/b.rs"]), ["crate:solo"])
        self.assertEqual(self.hit(["docs/a.qmd"], ["docs/b.qmd"]), ["docs"])
        self.assertEqual(self.hit(["docs/a.qmd"], ["crates/core/b.rs"]), [])

    def test_no_cargo_graph_is_conservative(self):
        gr = self.m.groups_of
        self.assertEqual(gr(["crates/core/a.rs"], None), {"other"})


if __name__ == "__main__":
    unittest.main()
