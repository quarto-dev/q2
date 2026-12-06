---
title: 'Git epochs: the second git spike (what does each git command leave behind?)'
date: 2026-12-01
description: 'A scripted experiment, run locally and then on Linux, macOS, and Windows runners in CI, that records for about seventy git invocations which reflog entries, state markers, lock files, and working-tree changes each leaves, and which row of the decision table each would take, so the contract can say how row 2 is detected for git restore and checkout -- file and which other commands slip past the gate.'
status: done  # run 2026-12-01 (local and CI); decision S in the epic; notes amended
epic: 2026-11-30-git-epochs-simplification.md
---

**Epic:** [the simplification epic](2026-11-30-git-epochs-simplification.md) · **Follows:** Gate 0 item 7 of
[GE-1](git-epochs/ge-01-contract-and-gate-0.md), the first git spike · **Resolves:** open findings F-1, F-2, F-3, and
part of F-17 · **Blocks:** the part of GS-6a, GS-13, GS-25, and GS-26 that depends on row 2 detection (see
[the contract's resolution](../designs/git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry)) ·
**Runs after:** the epic branch has been squashed and rebased onto `origin/main` (Gordon's decision, 2026-12-01), so
the notes it amends are the squashed ones and the workflow files it relies on are main's.
**Branch:** the epic branch for the note changes (at most two failing-test patches go in the repros folder), and a
throwaway `spike/git-epochs-spike-2` branch cut from `origin/main`, never from the epic branch, for the CI leg.

## Why a second spike

The contract's decision table rests on facts about what git does. Gate 0 item 7 recorded the reflog subjects of a
handful of commands and the order of git's writes. The second review of the design (five agents, 2026-12-01) showed
that the table's inputs depend on more than that, and one of its facts was wrong: `git restore` and
`git checkout -- file` write **no reflog entry and no state marker**, so the gate never closes, no decision runs, and
the row 2 that the contract assigns to them is unreachable. The same review found, by reasoning and by two quick
experiments, that `git merge --squash` and `git cherry-pick -n` leave no trace that the gate looks for, and that a
repository with `core.logAllRefUpdates=false` has no reflog at all. Nobody has measured the rest. This spike measures
all of it once, in one script, so that the contract can be amended from data rather than from memory.

## What it must settle

| Question | Feeds |
|---|---|
| Which commands close the gate (a reflog entry, or a gate marker seen during the command), and which leave no trace? | The contract's open item; the gate's marker list; F-1, F-2, F-3 |
| For each command, which decision-table row does each file take, both when the user's disk edit had synced and when it had not? | The table's examples column; the decide fixtures; the scenarios of GS-6a, GS-6b, and GS-13 |
| How long is `index.lock` held, and in what order do the lock, the file writes, the index, and the reflog change, in a small and a 3,000-file repository? | Whether a per-file check on the disk-event path can rely on git being done, and whether polling markers can ever see a short command |
| Does `core.logAllRefUpdates=false` really leave `switch`, `reset --hard`, and `commit` invisible to the gate? | The startup check, or a fallback trigger |
| What do `git sparse-checkout` and `git update-index --skip-worktree` do to the working tree, the reflog, and the markers? | F-2 and the absent-disk rule |
| What do `autocrlf=true`, an `eol` attribute change across a switch, a filter, `ident`, and `working-tree-encoding` do to the bytes on disk and to `git status`? | Decision K, participation (R1), F-12 |
| Does colocated jj leave a trace that distinguishes `jj new`, `jj describe`, and `jj commit`? | The jj rule and the accepted gap |

## How to run it

The script below does everything. It builds a throwaway repository for each case under its output directory, polls the
git directory every 0.5 ms while the command runs, and writes `summary.md`, `summary.tsv`, and one JSON file per step.
It touches nothing outside the output directory, uses only the Python standard library, and needs git 2.28 or later.
On the author's machine (macOS, git 2.55.0) the whole run takes about 80 seconds. Every command string in it is POSIX
shell, and the script runs them through `bash` explicitly (Git Bash on Windows), because `subprocess`'s `shell=True`
would use `cmd.exe` there. It records the system-level git config in `environment.txt`, because Git for Windows sets
`core.autocrlf=true` there and the script's cases deliberately ignore system config (the autocrlf cases set it
themselves).

**Run it as one command, not as a series of git commands.** Each step below is a single tool call, so the local run
needs about three permission prompts.

1. Save the script from the block below to `$CLAUDE_JOB_DIR/tmp/git_spike2.py` (or any scratch directory outside the
   repository). Read it once; it has no network access and deletes only directories it created.
2. Run it in one call with a ten-minute timeout, or in the background:
   `python3 -I $CLAUDE_JOB_DIR/tmp/git_spike2.py $CLAUDE_JOB_DIR/tmp/spike2-out`. A single case can be rerun with
   `--only <substring>`, and `--skip-big` leaves out the 3,000-file repository.
3. Read `summary.md` (it fits on one screen per twenty rows), and open a case's JSON for the details a row hides: the
   files git touched under `.git`, the lock timing, and the probe output.
4. Run the CI leg ([below](#the-ci-leg-linux-macos-and-windows)) for the other platforms.

```python
#!/usr/bin/env python3
"""Second git spike: what does each git command leave behind, and which decision-table row would it take?

Usage: python3 git_spike2.py OUT_DIR [--only SUBSTRING] [--skip-big]

Runs every case in a throwaway repository under OUT_DIR/work, watches the repository's git directory with a
0.5 ms polling thread while the command runs, and writes OUT_DIR/cases/<id>.json, OUT_DIR/summary.tsv, and
OUT_DIR/summary.md. It touches nothing outside OUT_DIR. Standard library only; needs git 2.28 or later.
"""
import json
import os
import platform
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

OUT = Path(sys.argv[1]).resolve()
ONLY = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
SKIP_BIG = "--skip-big" in sys.argv
WORK = OUT / "work"
(OUT / "cases").mkdir(parents=True, exist_ok=True)
WORK.mkdir(parents=True, exist_ok=True)

ENV = dict(os.environ)
ENV.pop("GIT_CONFIG_SYSTEM", None)
ENV.update(
    HOME=str(WORK / "home"), GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", GIT_EDITOR="true",
    GIT_SEQUENCE_EDITOR="true", GIT_TERMINAL_PROMPT="0", LC_ALL="C", GIT_PAGER="cat",
    GIT_AUTHOR_NAME="s", GIT_AUTHOR_EMAIL="s@x", GIT_COMMITTER_NAME="s", GIT_COMMITTER_EMAIL="s@x",
)
(WORK / "home").mkdir(exist_ok=True)
# Record the system-level git config (Git for Windows sets core.autocrlf=true there) before the cases ignore it.
SYSTEM_CONFIG = subprocess.run(["git", "config", "--system", "--list"], capture_output=True, text=True).stdout

# The markers the contract's gate looks for, and other things git leaves that the gate does not look for.
GATE_MARKERS = ["index.lock", "rebase-merge", "rebase-apply", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD",
                "sequencer", "BISECT_LOG"]
OTHER_MARKERS = ["SQUASH_MSG", "MERGE_MSG", "AUTO_MERGE", "ORIG_HEAD", "BISECT_START", "COMMIT_EDITMSG"]
PLAIN = ("commit:", "commit (amend):", "commit (initial):")


def find_bash():
    # Every command string below is POSIX shell. On Windows, subprocess's shell=True would use cmd.exe, so run
    # bash explicitly (Git Bash, which Git for Windows installs); prefer its own bash.exe over WSL's.
    if os.name == "nt":
        for cand in (r"C:\Program Files\Git\bin\bash.exe", r"C:\Program Files (x86)\Git\bin\bash.exe"):
            if os.path.exists(cand):
                return cand
    return shutil.which("bash") or "bash"


BASH = find_bash()


def sh(cwd, cmd):
    p = subprocess.run([BASH, "-c", cmd], cwd=cwd, env=ENV, capture_output=True, text=True, errors="replace")
    return p.returncode, (p.stdout + p.stderr).strip()


def shb(cwd, cmd):
    return subprocess.run([BASH, "-c", cmd], cwd=cwd, env=ENV, capture_output=True).stdout


def fold(b):
    return b.replace(b"\r\n", b"\n")


def lines(n, tag):
    return "".join(f"{tag} line {i}\n" for i in range(1, n + 1))


# ------------------------------------------------------------------------------------------------ repositories

def make_repo(name, autocrlf=None, logrefs=None, big=False):
    r = WORK / name
    for d in (r, WORK / (name + "-remote.git"), WORK / (name + "-wt"), WORK / (name + "-up")):
        shutil.rmtree(d, ignore_errors=True)
    r.mkdir(parents=True)
    sh(r, "git init -q -b main .")
    if autocrlf is not None:
        sh(r, f"git config core.autocrlf {autocrlf}")
    if logrefs is not None:
        sh(r, f"git config core.logAllRefUpdates {logrefs}")
    for f in ("a.qmd", "b.qmd", "c.qmd", "dir/d.qmd"):
        (r / f).parent.mkdir(exist_ok=True)
        (r / f).write_text(lines(20, f))
    if big:
        for i in range(3000):
            p = r / "big" / f"f{i:04d}.qmd"
            p.parent.mkdir(exist_ok=True)
            p.write_text(lines(5, f"f{i}"))
    sh(r, "git add -A && git commit -q -m c1")
    # branch other: edits a.qmd and c.qmd, adds e.qmd (and edits 100 big files). clash: edits b.qmd line 1.
    sh(r, "git switch -q -c other")
    sh(r, "printf 'other\\n' >> a.qmd; printf 'other\\n' >> c.qmd; printf 'e\\n' > e.qmd")
    if big:
        for i in range(100):
            with open(r / "big" / f"f{i:04d}.qmd", "a") as fh:
                fh.write("other\n")
    sh(r, "git add -A && git commit -q -m other")
    sh(r, "git switch -q main && git switch -q -c clash")
    sh(r, "sed -i.bak '1s/.*/clash/' b.qmd && rm b.qmd.bak && git commit -q -am clash")
    sh(r, "git switch -q main")
    sh(r, "sed -i.bak '1s/.*/main/' b.qmd && rm b.qmd.bak && git commit -q -am c2")
    sh(WORK, f"git init -q --bare -b main {name}-remote.git")
    sh(r, f"git remote add origin ../{name}-remote.git && git push -q -u origin main")
    return r


def advance_remote(r):
    up = WORK / (r.name + "-up")
    sh(WORK, f"git clone -q {r.name}-remote.git {up.name}")
    sh(up, "printf 'remote\\n' >> c.qmd && git commit -q -am remote && git push -q origin main")


# ------------------------------------------------------------------------------------------------ observation

def gitdir(r):
    return Path(sh(r, "git rev-parse --absolute-git-dir")[1])


def snap_git(gd):
    out = {}
    for root, dirs, files in os.walk(gd):
        dirs[:] = [d for d in dirs if d != "objects"]
        for f in files:
            p = Path(root) / f
            try:
                st = p.stat()
            except OSError:
                continue
            out[str(p.relative_to(gd))] = (st.st_mtime_ns, st.st_size)
    return out


def read_log(gd):
    p = gd / "logs" / "HEAD"
    return p.read_text(errors="replace").splitlines() if p.exists() else None


def head_blobs(r):
    rc, out = sh(r, "git ls-tree -r HEAD")
    res = {}
    for ln in out.splitlines():
        meta, path = ln.split("\t", 1)
        mode, kind, sha = meta.split()
        if kind == "blob" and mode in ("100644", "100755"):
            res[path] = sha
    return res


def disk_map(r, paths):
    res = {}
    for p in paths:
        f = r / p
        res[p] = f.read_bytes() if f.is_file() else None
    return res


class Poller(threading.Thread):
    def __init__(self, gd):
        super().__init__(daemon=True)
        self.gd, self.stop_flag, self.t0 = gd, False, time.perf_counter()
        self.seen, self.index_changes, self.log_changes = {}, [], []
        self.last_index, self.last_log = "unset", "unset"

    def ms(self):
        return round((time.perf_counter() - self.t0) * 1000, 2)

    def run(self):
        while not self.stop_flag:
            now = self.ms()
            for m in GATE_MARKERS + OTHER_MARKERS:
                if (self.gd / m).exists():
                    s = self.seen.setdefault(m, [now, now])
                    s[1] = now
            try:
                mt = (self.gd / "index").stat().st_mtime_ns
            except OSError:
                mt = None
            if mt != self.last_index:
                self.index_changes.append(now)
                self.last_index = mt
            try:
                sz = (self.gd / "logs" / "HEAD").stat().st_size
            except OSError:
                sz = None
            if sz != self.last_log:
                self.log_changes.append(now)
                self.last_log = sz
            time.sleep(0.0005)


def row_of(blob_changed, plain, eq_synced, eq_blob):
    if not blob_changed and eq_synced:
        return "-"
    if not blob_changed:
        return "2" if eq_blob else "1"
    if plain:
        return "3"
    if eq_synced:
        return "4"
    return "5" if eq_blob else "6"


def observe(r, case_id, label, cmd, probes=()):
    gd = gitdir(r)
    pre_blobs = head_blobs(r)
    paths = sorted(pre_blobs)
    pre_disk = disk_map(r, paths)
    pre_markers = [m for m in GATE_MARKERS + OTHER_MARKERS if (gd / m).exists()]
    pre_snap, pre_log = snap_git(gd), read_log(gd)
    pre_head = sh(r, "git rev-parse HEAD")[1]
    pre_blob_text = {p: shb(r, f"git cat-file blob {pre_blobs[p]}") for p in paths} if len(paths) < 200 else {}
    pl = Poller(gd)
    pl.start()
    time.sleep(0.03)
    t1 = pl.ms()
    rc, out = sh(r, cmd)
    t2 = pl.ms()
    time.sleep(0.05)
    pl.stop_flag = True
    pl.join()
    post_blobs = head_blobs(r)
    post_log, post_snap = read_log(gd), snap_git(gd)
    new_log = []
    if post_log is not None:
        new_log = post_log[len(pre_log):] if pre_log is not None and post_log[:len(pre_log)] == pre_log else post_log
    subjects = [ln.split("\t", 1)[1] if "\t" in ln else ln for ln in new_log]
    plain = bool(subjects) and all(s.startswith(PLAIN) for s in subjects)
    touched = sorted(k for k in set(pre_snap) | set(post_snap) if pre_snap.get(k) != post_snap.get(k))
    allp = sorted(set(pre_blobs) | set(post_blobs))
    post_disk = disk_map(r, allp)
    rows_synced, rows_unsynced, disk_notes = {}, {}, {}
    for p in allp:
        bc = pre_blobs.get(p) != post_blobs.get(p)
        after = post_disk.get(p)
        if after is None:
            rows_synced[p] = rows_unsynced[p] = "absent"
            continue
        before = pre_disk.get(p)
        eq_synced = before is not None and fold(after) == fold(before)
        eq_blob = None
        if p in post_blobs and (bc or not eq_synced):
            eq_blob = fold(shb(r, f"git cat-file blob {post_blobs[p]}")) == fold(after)
        rows_synced[p] = row_of(bc, plain, eq_synced, bool(eq_blob))
        # "unsynced": the peer's baseline is the pre-command committed text, as if the disk edit never synced
        base = pre_blob_text.get(p)
        if base is None:
            rows_unsynced[p] = "n/a"  # not computed for the 3,000-file repository
        else:
            rows_unsynced[p] = row_of(bc, plain, fold(after) == fold(base), bool(eq_blob))
        if before is not None and after != before and fold(after) == fold(before):
            disk_notes[p] = "line-endings-only change"
    interesting = {p: v for p, v in rows_synced.items() if v != "-"}
    interesting_un = {p: v for p, v in rows_unsynced.items() if v not in ("-", "n/a")}
    # a marker counts as "seen" when it appeared during the command, or was already present and is a gate marker
    # (a stopped rebase is present before `--continue`); leftovers such as COMMIT_EDITMSG are ignored
    gate_markers = [m for m in GATE_MARKERS if m in pl.seen and m != "index.lock"]
    lock = pl.seen.get("index.lock")
    rec = dict(
        case=case_id, step=label, cmd=cmd, rc=rc, output=out[-300:], cmd_ms=round(t2 - t1, 2),
        reflog_new=subjects, reflog_exists=post_log is not None, plain_commits=plain,
        gate_markers_seen=gate_markers, other_markers_seen=[m for m in OTHER_MARKERS if m in pl.seen and m not in pre_markers],
        markers_present_before=pre_markers,
        index_lock_ms=round(lock[1] - lock[0], 2) if lock else None,
        index_lock_start_after_cmd_start_ms=round(lock[0] - t1, 2) if lock else None,
        index_changed_during=len(pl.index_changes) > 1, reflog_written_ms_after_lock_end=(
            round(pl.log_changes[-1] - lock[1], 2) if lock and len(pl.log_changes) > 1 else None),
        gate_would_close=bool(subjects) or bool(gate_markers),
        git_dir_files_touched=[t for t in touched if not t.startswith("logs/refs")][:25],
        head_moved=pre_head != sh(r, "git rev-parse HEAD")[1],
        blobs_changed=sum(1 for p in allp if pre_blobs.get(p) != post_blobs.get(p)),
        rows_if_disk_was_synced=dict(list(interesting.items())[:12]),
        rows_if_disk_edit_unsynced=dict(list(interesting_un.items())[:12]),
        disk_notes=disk_notes,
        status_after=sh(r, "git status --porcelain=v1")[1][:300],
        probes={c: sh(r, c)[1][:400] for c in probes},
    )
    return rec


# ------------------------------------------------------------------------------------------------ cases

E = "printf 'EDIT\\n' >> a.qmd"
E2 = "printf 'EDIT\\n' >> a.qmd; printf 'EDIT\\n' >> c.qmd"
CASES = [
    # id, repo kwargs, setup, [(label, command)], probes
    ("restore", {}, E, [("git restore a.qmd", "git restore a.qmd")], []),
    ("restore-staged", {}, E + "; git add a.qmd", [("git restore --staged a.qmd", "git restore --staged a.qmd")], []),
    ("checkout-dashes", {}, E, [("git checkout -- a.qmd", "git checkout -- a.qmd")], []),
    ("checkout-head-file", {}, E, [("git checkout HEAD -- a.qmd", "git checkout HEAD -- a.qmd")], []),
    ("checkout-old-file", {}, "", [("git checkout main~1 -- b.qmd", "git checkout main~1 -- b.qmd")], []),
    ("checkout-other-file", {}, "", [("git checkout other -- a.qmd", "git checkout other -- a.qmd")], []),
    ("restore-all", {}, E2, [("git restore .", "git restore .")], []),
    ("stash", {}, E, [("git stash", "git stash")], []),
    ("stash-pop", {}, E + "; git stash -q", [("git stash pop", "git stash pop")], []),
    ("stash-apply-drop", {}, E + "; git stash -q",
     [("git stash apply", "git stash apply"), ("git stash drop", "git stash drop")], []),
    ("stash-u", {}, E + "; printf 'u\\n' > u.qmd", [("git stash -u", "git stash -u")], []),
    ("reset-hard-dirty", {}, E, [("git reset --hard", "git reset --hard")], []),
    ("reset-hard-parent", {}, "", [("git reset --hard HEAD~1", "git reset --hard HEAD~1")], []),
    ("reset-soft", {}, "", [("git reset --soft HEAD~1", "git reset --soft HEAD~1")], []),
    ("reset-mixed", {}, "", [("git reset --mixed HEAD~1", "git reset --mixed HEAD~1")], []),
    ("reset-mixed-dirty", {}, E, [("git reset --mixed HEAD~1", "git reset --mixed HEAD~1")], []),
    ("switch-c", {}, E, [("git switch -c topic", "git switch -c topic")], []),
    ("checkout-b", {}, E, [("git checkout -b topic", "git checkout -b topic")], []),
    ("switch-other", {}, "", [("git switch other", "git switch other")], []),
    ("switch-m-dirty", {}, E, [("git switch -m other", "git switch -m other")], []),
    ("switch-refused", {}, E, [("git switch other (refused: dirty a.qmd)", "git switch other")], []),
    ("switch-detach", {}, "", [("git switch --detach main~1", "git switch --detach main~1")], []),
    ("merge-ff", {}, "git switch -q -c ahead && printf 'x\\n' >> c.qmd && git commit -q -am ahead && git switch -q main"
     " && git reset -q --hard main", [("git merge --ff-only ahead", "git merge --ff-only ahead")], []),
    ("merge-clean", {}, "", [("git merge -m m other", "git merge -m m other")], []),
    ("merge-conflict", {}, "", [("git merge clash (conflict)", "git merge clash"),
                                ("resolve and commit", "printf 'r\\n' > b.qmd && git add b.qmd && git commit -q -m r")], []),
    ("merge-abort", {}, "", [("git merge clash", "git merge clash"), ("git merge --abort", "git merge --abort")], []),
    ("merge-squash", {}, "", [("git merge --squash other", "git merge --squash other"),
                              ("git commit (closes the squash)", "git commit -q -m sq")], []),
    ("cherry-pick", {}, "", [("git cherry-pick other", "git cherry-pick other")], []),
    ("cherry-pick-n", {}, "", [("git cherry-pick -n other", "git cherry-pick -n other"),
                               ("git commit", "git commit -q -m cp")], []),
    ("cherry-pick-conflict", {}, "", [("git cherry-pick clash", "git cherry-pick clash"),
                                      ("git cherry-pick --abort", "git cherry-pick --abort")], []),
    ("revert", {}, "", [("git revert --no-edit HEAD", "git revert --no-edit HEAD")], []),
    ("revert-n", {}, "", [("git revert -n HEAD", "git revert -n HEAD"), ("git commit", "git commit -q -m rv")], []),
    ("rebase-clean", {}, "git switch -q other", [("git rebase main", "git rebase main")], []),
    ("rebase-conflict", {}, "git switch -q clash",
     [("git rebase main (stops)", "git rebase main"),
      ("resolve and git rebase --continue", "printf 'r\\n' > b.qmd && git add b.qmd && git rebase --continue")], []),
    ("rebase-abort", {}, "git switch -q clash", [("git rebase main", "git rebase main"),
                                                 ("git rebase --abort", "git rebase --abort")], []),
    ("rebase-exec-noop", {}, "", [("git rebase -x true HEAD~1", "git rebase -x true HEAD~1")], []),
    ("pull-ff", {}, "ADVANCE", [("git pull --ff-only", "git pull --ff-only")], []),
    ("pull-rebase-autostash", {}, "ADVANCE; printf 'EDIT\\n' >> a.qmd; printf 'L\\n' >> b.qmd; git commit -q -am local;"
     " printf 'EDIT2\\n' >> a.qmd",
     [("git pull --rebase --autostash", "git pull --rebase --autostash")], []),
    ("fetch", {}, "ADVANCE", [("git fetch", "git fetch")], []),
    ("add", {}, E, [("git add a.qmd", "git add a.qmd")], []),
    ("commit-a", {}, E2, [("git commit -a", "git commit -q -a -m x")], []),
    ("commit-partial", {}, "sed -i.bak '1s/.*/H1/;20s/.*/H20/' a.qmd && rm a.qmd.bak && printf 'y\\nn\\n' | git add -p a.qmd >/dev/null",
     [("git commit (a.qmd partly staged)", "git commit -q -m part")], ["git status --porcelain=v1"]),
    ("commit-amend", {}, "", [("git commit --amend -m new", "git commit -q --amend -m new")], []),
    ("commit-amend-edit", {}, E, [("git commit -a --amend --no-edit", "git commit -q -a --amend --no-edit")], []),
    ("mv", {}, "", [("git mv a.qmd z.qmd", "git mv a.qmd z.qmd"), ("git commit", "git commit -q -m mv")], []),
    ("rm", {}, "", [("git rm a.qmd", "git rm -q a.qmd")], []),
    ("rm-cached", {}, "", [("git rm --cached a.qmd", "git rm -q --cached a.qmd")], []),
    ("sparse-checkout", {}, "", [("git sparse-checkout set --no-cone dir/", "git sparse-checkout set --no-cone dir/"),
                                 ("git sparse-checkout disable", "git sparse-checkout disable")], ["git ls-files -v"]),
    ("skip-worktree", {}, "", [("git update-index --skip-worktree a.qmd", "git update-index --skip-worktree a.qmd"),
                               ("rm a.qmd (user removes the skipped file)", "rm a.qmd"),
                               ("git switch other", "git switch other")], ["git ls-files -v", "git status --porcelain=v1"]),
    ("bisect", {}, "", [("git bisect start HEAD main~1", "git bisect start HEAD main~1"),
                        ("git bisect reset", "git bisect reset")], []),
    ("worktree-add", {}, "", [("git worktree add ../WT other", "git worktree add ../{name}-wt other")],
     ["git -C ../{name}-wt rev-parse --git-path logs/HEAD", "git -C ../{name}-wt rev-parse --git-path index.lock"]),
    ("reflog-expire", {}, "", [("git reflog expire --expire=now --all", "git reflog expire --expire=now --all")], ["git reflog | wc -l"]),
    ("no-reflog-config", {"logrefs": "false"}, "", [("git switch other", "git switch other"),
                                                    ("git commit --allow-empty", "git commit -q --allow-empty -m e"),
                                                    ("git reset --hard HEAD~1", "git reset --hard HEAD~1")],
     ["ls .git/logs 2>&1 | head -3"]),
    ("autocrlf-stash", {"autocrlf": "true"}, "rm a.qmd b.qmd c.qmd dir/d.qmd && git checkout -- . && " + E,
     [("git stash", "git stash"), ("git stash pop", "git stash pop"), ("git restore a.qmd", "git restore a.qmd"),
      ("git switch other", "git switch other"), ("git switch main", "git switch main")],
     ["file a.qmd", "git status --porcelain=v1"]),
    ("autocrlf-mixed", {"autocrlf": "true"}, "printf 'a\\r\\nb\\nc\\r\\n' > a.qmd && git add a.qmd && git commit -q -m mixed"
     " && rm a.qmd && git checkout -- a.qmd", [("git stash (clean tree)", "git stash"), ("git switch other", "git switch other"),
                                                ("git switch main", "git switch main")],
     ["od -c a.qmd | head -3", "git status --porcelain=v1"]),
    ("attr-change", {}, "git switch -q -c attr && printf '*.qmd eol=crlf\\n*.fk filter=fake\\n' > .gitattributes && printf 'k\\n' > x.fk"
     " && git config filter.fake.clean cat && git config filter.fake.smudge \"sed 's/^/>/'\" && git add -A && git commit -q -m attr"
     " && git switch -q main", [("git switch attr", "git switch attr")],
     ["git check-attr filter ident working-tree-encoding eol -- a.qmd x.fk", "cat x.fk", "git status --porcelain=v1"]),
    ("untracked-collision", {}, "printf 'mine\\n' > e.qmd", [("git switch other (untracked e.qmd collides)", "git switch other"),
                                                          ("git switch -f other", "git switch -f other")], ["cat e.qmd"]),
    ("big-restore-one", {"big": True}, "printf 'E\\n' >> big/f0001.qmd", [("git restore one file", "git restore big/f0001.qmd")], []),
    ("big-restore-100", {"big": True}, "for i in $(seq 0 99); do printf 'E\\n' >> big/f$(printf %04d $i).qmd; done",
     [("git restore . (100 files)", "git restore .")], []),
    ("big-switch", {"big": True}, "", [("git switch other (100 files)", "git switch other")], []),
    ("big-reset-hard", {"big": True}, "git switch -q other", [("git reset --hard main (100 files)", "git reset --hard main")], []),
    ("big-stash", {"big": True}, "for i in $(seq 0 99); do printf 'E\\n' >> big/f$(printf %04d $i).qmd; done",
     [("git stash (100 files)", "git stash"), ("git stash pop", "git stash pop")], []),
]


def run_jj():
    if not shutil.which("jj"):
        return [dict(case="jj", step="skipped", output="jj not on PATH")]
    r = WORK / "jj"
    shutil.rmtree(r, ignore_errors=True)
    r.mkdir()
    sh(r, "git init -q -b main . && git config user.email s@x && git config user.name s")
    (r / "a.qmd").write_text(lines(5, "a"))
    sh(r, "git add -A && git commit -q -m c1")
    recs = [dict(case="jj", step="jj git init --colocate", output=sh(r, "jj git init --colocate")[1][-200:])]
    for label, cmd in [("jj new", "jj new"), ("edit then jj describe", "printf 'EDIT\\n' >> a.qmd; jj describe -m x"),
                       ("jj commit", "jj commit -m y")]:
        recs.append(observe(r, "jj", label, cmd))
    return recs


def main():
    t0 = time.time()
    env = dict(git=sh(WORK, "git --version")[1], os=platform.platform(), python=sys.version.split()[0], bash=BASH,
               system_autocrlf=sh(WORK, "git config --system --get core.autocrlf")[1] or "unset")
    env["system_config"] = SYSTEM_CONFIG.strip().splitlines()[:30]
    (OUT / "environment.txt").write_text(json.dumps(env, indent=2))
    records = []
    for cid, kw, setup, obs, probes in CASES:
        if (ONLY and ONLY not in cid) or (SKIP_BIG and kw.get("big")):
            continue
        r = make_repo(cid, **kw)
        if setup == "ADVANCE":
            advance_remote(r)
        elif setup.startswith("ADVANCE;"):
            advance_remote(r)
            sh(r, setup[len("ADVANCE;"):])
        elif setup:
            sh(r, setup)
        for i, (label, cmd) in enumerate(obs):
            last = i == len(obs) - 1
            rec = observe(r, cid, label, cmd.replace("{name}", cid),
                          [c.replace("{name}", cid) for c in probes] if last else [])
            records.append(rec)
        print(f"done {cid}", flush=True)
    if not ONLY or "jj" in ONLY:
        records += run_jj()
    for rec in records:
        (OUT / "cases" / f"{rec['case']}__{abs(hash(rec['step'])) % 10**6}.json").write_text(json.dumps(rec, indent=2))
    cols = ["case", "step", "rc", "reflog_new", "gate_would_close", "gate_markers_seen", "other_markers_seen",
            "index_lock_ms", "head_moved", "blobs_changed", "rows_if_disk_was_synced", "rows_if_disk_edit_unsynced"]
    with open(OUT / "summary.tsv", "w") as fh:
        fh.write("\t".join(cols) + "\n")
        for rec in records:
            fh.write("\t".join(json.dumps(rec.get(c), ensure_ascii=False) for c in cols) + "\n")
    with open(OUT / "summary.md", "w") as fh:
        fh.write(f"git: {env['git']}; os: {env['os']}\n\n")
        fh.write("| case: step | gate closes? | reflog | markers (gate / other) | lock ms | rows if synced | rows if unsynced |\n")
        fh.write("|---|---|---|---|---|---|---|\n")
        for rec in records:
            if "gate_would_close" not in rec:
                fh.write(f"| {rec['case']}: {rec['step']} | | {rec.get('output','')} | | | | |\n")
                continue
            fh.write(f"| {rec['case']}: {rec['step']} | {'yes' if rec['gate_would_close'] else '**NO**'} | "
                     f"{'; '.join(rec['reflog_new']) or '-'} | {','.join(rec['gate_markers_seen']) or '-'} / "
                     f"{','.join(rec['other_markers_seen']) or '-'} | {rec['index_lock_ms']} | "
                     f"{rec['rows_if_disk_was_synced'] or '-'} | {rec['rows_if_disk_edit_unsynced'] or '-'} |\n")
    print(f"wrote {OUT}/summary.md in {time.time() - t0:.0f}s")


main()
```

## Validation run, 2026-12-01 (unanalyzed)

The script was run twice end to end on 2026-12-01 to check that it works, on macOS with git 2.55.0, and its raw output
was not kept. Treat what follows as leads for the real run, not as results: one host, one git version, no analysis
against the contract.

- **Commands that left no gate trigger** (no reflog entry, no gate marker): `git restore` (a file, `.`, and
  `--staged`), `git checkout -- file`, `git checkout HEAD -- file`, `git checkout <rev> -- file`, `git stash pop`,
  `git stash apply`, `git stash drop`, `git merge --squash`, `git cherry-pick -n`, `git add`, `git rm`, `git mv`,
  `git sparse-checkout set` and `disable`, `git update-index --skip-worktree`, `git fetch`, `git worktree add`, and
  `git reflog expire`. In a repository with `core.logAllRefUpdates=false`, no command at all closes the gate: `switch`,
  `reset --hard`, and `commit` write no `.git/logs`.
- **Commands that wrote a reflog entry:** `git stash` and `git stash -u` and every `reset` (the subject is
  `reset: moving to HEAD`, or `reset: moving to HEAD~1`), `switch` and `checkout` (including `-c`, `-b`, `--detach`,
  and a switch with `-m`), `merge`, `cherry-pick`, `revert`, `rebase`, `pull --ff-only`, `pull --rebase --autostash`,
  every `commit` (the subjects `commit:`, `commit (amend):`, `commit (merge):`), and colocated jj (`export from jj`,
  for `jj new` and `jj commit` but not `jj describe`).
- **Commands seen only through a marker:** a conflicted `git merge` (`MERGE_HEAD`), `git revert -n` (`REVERT_HEAD`),
  a conflicted `cherry-pick` (`CHERRY_PICK_HEAD`), and `git bisect start` (`BISECT_LOG`). A rebase shows
  `rebase-merge` and `CHERRY_PICK_HEAD`.
- **Leftovers the gate does not list:** `SQUASH_MSG` after `merge --squash`, `MERGE_MSG` and `AUTO_MERGE` after
  `cherry-pick -n` and `stash pop`, and `ORIG_HEAD`.
- **Rows:** `reset --soft` and `reset --mixed HEAD~1` both gave row 4 with the disk unchanged; `reset --hard HEAD~1`
  gave row 5; `switch -m` on a dirty file gave row 6 for that file and row 5 for the others; a commit with a partly
  staged file gave row 3 and left `M a.qmd` in `git status`; the commit that closes a `merge --squash` or a
  `cherry-pick -n` gave row 3 for every changed file (the subject is the plain `commit: sq`), so the document the
  squash polluted would be relabeled; a rebase that stops for conflicts gave row 6 for the conflicted file.
- **Timing:** `index.lock` was seen for 0 to 94 ms; the longest was `git stash` of 100 changed files in a 3,000-file
  repository. A `git restore` of one file held it for under 1 ms in a small repository and 2 to 5 ms in the large
  one, so a marker poll can miss a short command entirely.
- **Surprises worth a look:** after `git update-index --skip-worktree a.qmd`, `rm a.qmd`, and `git switch other`, the
  file was still flagged `S` and the run reported row 5 for it (check whether git wrote the file); `git worktree add`
  puts the linked worktree's logs and locks under `.git/worktrees/<name>/`; `git reflog expire --expire=now --all`
  empties the reflog without removing `logs/HEAD`.

## Checklist

- [x] Run the script locally (steps 1 to 3 above), and put `environment.txt` (git version, OS) and a trimmed
  `summary.md` in "Notes from the run". Say which cases were not run or failed, and why.
- [x] Run the CI leg (with Gordon's OK to push), download the three artifacts, and add a column per platform to the
  mechanism table wherever a platform differs. Record the runner git versions. Delete the throwaway branch.
- [x] Confirm F-1 in the hub with a failing test, the way the earlier repros were made: a synced dirty `a.qmd`, then
  `git restore a.qmd`; the document and the decision record show that no decision ran and the discard merged as an
  ordinary edit. Save the test as `git-epochs-simplification-repros/hub-f1-restore.patch` (deleted at the closeout; in git history)
  (`git diff` against `crates/quarto-hub/tests/integration/git_epochs.rs`, checked with `git apply --check`).
  GS-6a takes it. If it is not quick, record why and skip it.
- [x] The same for a clone peer: a bound or unbound synced file, `git restore`, and an assertion that the shared
  document is not changed, as a vitest file saved with a `.txt` suffix beside the V3, V4, and V5 test. GS-13 takes it.
- [x] Fill the mechanism table below: for every command class, which of these catches it, and what each catch
  costs. **A**, the reflog gate. **B**, a state marker. **C**, a per-file test on the disk-event path (the blob is
  unchanged, the disk equals the blob, the disk differs from the baseline). **D**, the `.git/index` mtime as a gate
  trigger (the spike's JSON records which commands change it). **E**, nothing catches it.
- [x] Decide, with Gordon, the resolution of F-1 (his leaning is **C**), F-2 (a skip-worktree check on a watcher delete
  event, or nothing), and F-3 (add `SQUASH_MSG` to the marker list, and document `cherry-pick -n` as an author edit).
  If **C** is chosen, state its cost on the disk-event path: one `git cat-file` or `ls-tree` per event, or a cached
  blob map, and whether `GIT_OPTIONAL_LOCKS=0` plumbing is safe while `index.lock` exists.
- [x] Amend together, so the notes agree: the contract (replace the open item with the resolution; the table's
  examples; the marker list; the accepted gaps; the participation section if a filter result changes it), the overview,
  the epic (set F-1, F-2, F-3 to fixed and add what the spike found to F-17), and GS-6a, GS-6b, GS-13, GS-25, and
  GS-26 (the items that were written around the open question). Record any new row, input, or fixture row the data
  demands, and add it to GS-1's decide rows.
- [x] Render-check every changed note with `q2 render --strict <files>` in one call (filter the `Q-12-13` lines),
  and commit only when Gordon says to.

### Mechanism table (fill in)

| Command | Reflog entry | Gate marker | Index mtime | Row (disk synced) | Row (disk edit unsynced) | Caught by | Notes |
|---|---|---|---|---|---|---|---|
| `git restore`, `git restore .`, `git checkout -- file`, `git checkout HEAD -- file` | none | none | changes | 2 | `-` (not a candidate: the disk equals the baseline) | **D** (or **C**); not A, not B | Lock held 0 to 8 ms for one file, up to 46 ms for 100 files (Windows). Under `autocrlf=true`, still row 2, no line-ending drift |
| `git restore --staged` | none | none | changes | 1 only if the disk differs | no disk change | nothing needed | Touches only the index |
| `git checkout <rev> -- file` (old or other revision) | none | none | changes | 1 | 1 | **D** (or **C**) | The file differs from the HEAD blob and from the baseline, so it is an author edit, and git stages it. Correct as row 1 |
| `git stash`, `git stash -u` | `reset: moving to HEAD` | none | changes | 2 | `-` | **A** | Lock 0 to 91 ms (130 ms on Windows for 100 files) |
| `git stash pop`, `git stash apply` | none | none | changes | 1 | 1 | **D**, or ordinary sync | Leaves `AUTO_MERGE`, `MERGE_MSG`. Row 1 is right: the edit returns through ordinary sync. `stash drop` touches nothing |
| `git reset --hard` (dirty, or to a parent) | `reset: moving to ...` | none | changes | 2 (dirty), 5 (parent) | `-` (dirty), 5 (parent) | **A** | Leaves `ORIG_HEAD` |
| `git reset --soft`, `--mixed` (`HEAD~1`) | `reset: moving to HEAD~1` | none | changes (mixed), none (soft) | 4 | 4 | **A** | Disk unchanged, so `diskEqBlob` is false and row 4 relabels, as the contract says |
| `git switch`, `git switch -c`, `git checkout -b`, `switch --detach`, `switch -m` | `checkout: moving from X to Y` | none | changes (`-c` and `-b`: none, no disk effect) | 5 (a dirty file under `-m`: 6) | 5 (`-m`: 6) | **A** | A refused switch leaves no trace and changes nothing. An untracked collision is also refused |
| `git merge` (clean, ff, conflict, abort) | `merge X: ...`, none while conflicted, `reset: moving to HEAD` on abort | `MERGE_HEAD` | changes | 5, or 1 for the conflicted file; abort gives 2 | same | **A** and **B** | The conflicted merge shows only the marker until the commit writes `commit (merge)` |
| `git merge --squash` | none | none (`SQUASH_MSG` is not listed) | changes | 1 | 1 | **D** (or **C**); **B** if `SQUASH_MSG` is added | The closing `commit: sq` is plain and gives row 3 for every squashed file |
| `git cherry-pick`, `git revert` | `cherry-pick: ...`, `revert: ...` | `CHERRY_PICK_HEAD` (conflicts), `REVERT_HEAD` (`revert -n`) | changes | 5, or 1 for a conflict | same | **A** and **B** | An abort writes `reset: moving to <sha>` |
| `git cherry-pick -n`, `git revert -n` | none (`cherry-pick -n`), none (`revert -n`) | none (`cherry-pick -n`), `REVERT_HEAD` (`revert -n`) | changes | 1 | 1 | **D** (or **C**) for `cherry-pick -n` | The closing `commit: cp` is plain, so it gives row 3 (the same pollution as a squash) |
| `git rebase`, `git pull --rebase --autostash` | `rebase (start/pick/finish)` | `rebase-merge` (`CHERRY_PICK_HEAD` seen on Linux and Windows only) | changes | 5, 6 for a conflicted file | same | **A** and **B** | Lock up to 56 ms (autostash). The marker poll races: macOS missed `CHERRY_PICK_HEAD` that the other two saw |
| `git commit` (all forms), `--amend` | `commit: ...`, `commit (amend): ...` | none | changes only with `-a`, or when git refreshes stat data | 3 | 3 | **A** | A partly staged file gives row 3 and stays `M` in `git status`. The closing commit of `merge --squash`, `cherry-pick -n` gives row 3 |
| `git sparse-checkout set`, `disable` | none | none | changes | `absent`, then 2 on return | same | **D**, plus the absent-disk rule | `set --no-cone` marks the removed files `S` (skip-worktree) |
| `git update-index --skip-worktree` | none | none | changes | no row | no row | nothing needed | A later `rm` leaves no index change. A later `switch` that changes the file makes git rewrite it and keep the `S` bit (row 5) |
| `git bisect` | `checkout: ...` on reset | `BISECT_LOG` | none | none | none | **A** and **B** | |
| `git worktree add` | none in this worktree | none | none | none | none | nothing needed | The linked worktree's `logs/HEAD` and `index.lock` live under `.git/worktrees/<name>/`; `rev-parse --git-path` resolves them (Windows prints `D:/...`) |
| `git fetch`, `git add`, `git rm`, `git mv`, `git reflog expire` | none | none | changes for `add`, `rm`, `mv`; none for `fetch`, `expire` | none | none | nothing needed | `git mv` leaves a ghost `absent` file until the commit. `reflog expire` empties the reflog and keeps `logs/HEAD` |
| `core.logAllRefUpdates=false` | no `.git/logs` at all | none | changes for `switch` and `reset --hard` | 5 | 5 | **D** (`switch`, `reset --hard`); a plain `commit --allow-empty` leaves nothing | A repository with this setting never closes the gate through **A** |
| `autocrlf=true`, `eol=crlf`, a filter | as for the command | none | as for the command | no change from line endings alone on any platform | | the folded comparison | A filter file (`x.fk`, smudge `>`) shows `M` after a switch and takes row 6, so it must stay excluded. On Windows, adding `eol=crlf` renormalized the CRLF blobs (a script artifact), giving row 4 for the unchanged files |
| colocated jj | `export from jj` for `jj new`, `jj commit`; none for `describe` | none | none | `jj commit` gives 4 (synced) or 5 (unsynced) | | **A** for `new` and `commit` | `plainCommits` is false, so jj never takes row 3 |

Columns for Linux, macOS, and Windows agree on every row except the three differences in the notes below.

## Stop rule

As in Gate 0: if a result contradicts a rule the contract already states as a fact (not only the open item), stop,
write the result in "Notes from the run", and bring it to Gordon before amending anything. Do not smooth over it.
Results that merely add cases are recorded in the table and the contract is amended once at the end.

## The CI leg: Linux, macOS, and Windows

`main` now lets a manual run add Windows to the test workflows (`runners` input; see
`claude-notes/instructions/windows-dev.md`, section CI). The spike uses the same hosted runners, so nobody needs a
Windows machine. Cut the branch from `origin/main`, not from the epic branch: a push publishes the branch, and the
epic is not pushed yet.

**Ask Gordon before pushing.** Pushing a branch is outward-facing. State what goes up (one script and one workflow
file, no epic content), and check the remote tip afterward (`git ls-remote origin spike/git-epochs-spike-2` must print
your `HEAD`; do not silence the push).

1. Make a separate worktree so the epic checkout is undisturbed:
   `git worktree add .worktrees/spike-2 -b spike/git-epochs-spike-2 origin/main`.
2. In it, add `scripts/spike/git_spike2.py` (the script above, unchanged) and `.github/workflows/git-spike-2.yml`:

```yaml
name: Git spike 2

# Throwaway. Lives only on the spike/git-epochs-spike-2 branch and never lands. A push to that branch runs it. The
# push trigger is deliberate: dispatching a workflow that exists only on a non-default branch may not work, and a push
# trigger needs no dispatch.
on:
  push:
    branches: ['spike/git-epochs-spike-2']
  workflow_dispatch:

jobs:
  spike:
    if: github.repository == 'quarto-dev/q2'
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    timeout-minutes: 40
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@v6
      - uses: actions/setup-python@v6
        with:
          python-version: '3.12'
      - name: Run the spike
        run: python scripts/spike/git_spike2.py spike-out
      - name: Put the summary on the run page
        if: always()
        run: cat spike-out/summary.md >> "$GITHUB_STEP_SUMMARY"
      - uses: actions/upload-artifact@v7
        if: always()
        with:
          name: git-spike-2-${{ matrix.os }}
          path: |
            spike-out
            !spike-out/work
```

3. Commit, ask Gordon, and push: `git push -u origin spike/git-epochs-spike-2`. The push starts the run.
4. Find and watch it: `gh run list --branch spike/git-epochs-spike-2 --workflow git-spike-2.yml`, then
   `gh run watch <id>`, then `gh run download <id> -D $CLAUDE_JOB_DIR/tmp/spike2-ci` (one directory per platform). The
   summary tables are also on the run page.
5. When the results are in, delete the throwaway branch (`git push origin --delete spike/git-epochs-spike-2`, with
   Gordon's OK), then `git worktree remove .worktrees/spike-2` and `git branch -D spike/git-epochs-spike-2`.

What to compare across platforms: the reflog subjects and which commands leave none; the markers; `index_lock_ms`
(Windows timing is coarser, and NTFS locks may last longer, which matters for how soon a per-file check can read the
index); the line-ending cases (`environment.txt` shows whether the runner's system config sets `core.autocrlf=true`,
as Git for Windows does by default); the filter cases (`filter.*.clean` runs through `sh`, which Git for Windows
provides); the skip-worktree and sparse-checkout cases; and `git worktree add` path forms. jj is not installed on the
runners, so that case reports "skipped". **Not yet validated:** the script has run only on macOS. If a Windows case
fails, read its JSON before blaming git: a Git Bash quoting or path difference in the script is the likelier cause,
and the fix goes in the script, then rerun by pushing again (a push to the branch re-runs everything).

## Out of scope

Changing any code (the fixes are in the GS plans), measuring Automerge or hub behavior beyond the two failing tests
above, the VS Code and Playwright suites on Windows (GS-28 runs those through the `runners` input), and the hub's
polling cost (the performance question for option **C** belongs to the plan that implements it).

## Notes from the run

**Local run, 2026-12-01.** macOS 27.2.1 (arm64), git 2.55.0, Python 3.14.2, bash from Homebrew. 87 case files plus the
jj cases; the whole run took 72 s. The system git config set only `credential.helper`. The raw output is in
`$CLAUDE_JOB_DIR/tmp/spike2-out` and is not committed.

**CI run.** Workflow run 46784025478 on `spike/git-epochs-spike-2` (commit `0c9bdad49`, cut from `origin/main`), all
three jobs green, 87 case files per platform:

| Runner | git | OS | System `core.autocrlf` | Longest `index.lock` |
|---|---|---|---|---|
| ubuntu-latest | 2.56.1 | Linux 7.0 (azure) | unset | 30 ms (`stash`, 100 files) |
| macos-latest | 2.56.1 | macOS 26.7.2 (arm64) | unset | 55 ms (`switch`, 100 files) |
| windows-latest | 2.56.1.windows.1 | Windows Server 2025 | `true` | 134 ms (`stash`, 100 files) |

Every runner has the `filter.lfs.*` system config, and Windows also sets `core.fscache=true`. jj is not installed on
the runners, so its cases report "skipped" there; the local macOS run covers jj.

**What matches across all three platforms and the local run.** The set of commands that close the gate (a reflog entry
or a gate marker) is identical. So is the set of commands that change the index mtime, the rows for every file, and
every reflog subject. Eight steps left neither a reflog entry, nor a marker, nor an index change: `git fetch`,
`git worktree add`, `git reflog expire`, `git stash drop`, a refused `git switch`, a refused untracked collision, a user
`rm` of a skip-worktree file, and `commit --allow-empty` with `core.logAllRefUpdates=false`. None of them changes a
file on disk, except the user's own `rm`.

**Three differences between platforms.**

- `CHERRY_PICK_HEAD` appeared in the marker poll during a rebase on Linux and Windows but not on macOS (the rebase also
  showed `rebase-merge` everywhere). The short-lived marker is a polling race, which confirms that a marker poll can
  miss a short command.
- On Windows, `attr-change` gave row 4 for `a.qmd`, `c.qmd`, and `dir/d.qmd`. That is a script artifact: Python's
  `write_text` wrote CRLF into the blobs on Windows, so adding `eol=crlf` made git renormalize them on `git add -A`.
  Row 4 (relabel, the disk unchanged) is the right outcome.
- Lock hold times grow from Linux to macOS to Windows (a one-file `git restore` holds the lock 0 to 10 ms; 100 files
  hold it 8 ms on Linux, 25 ms on macOS, and 46 ms on Windows). Every command took 3 to 190 ms in total, and the lock
  starts 14 to 25 ms after the command does on macOS, so a 0.5 ms poll sees the lock for some short commands and not
  for others.

**Findings beyond the open items.**

- Every command that rewrites a working file without a reflog entry or a marker changes the `.git/index` mtime
  (restore, `checkout -- file`, `checkout <rev> -- file`, `stash pop` and `apply`, `merge --squash`, `cherry-pick -n`,
  `sparse-checkout`). Of 26 gate-less steps that changed the index on each platform, the ones with disk effects are all
  of those.
- The reflog is appended 1.4 to 2.0 ms after the lock is released (the contract says 0.7 to 1.3 ms; the difference is
  immaterial given the 500 ms mtime skip).
- `git sparse-checkout set --no-cone` marks every removed file `S`, so the F-2 skip-worktree check also catches it.
- `git switch` rewrites a skip-worktree file when the branches differ, and keeps the `S` bit. The file then takes row 5.
- `git checkout <rev> -- file` and `git stash pop` give row 1, never row 2: the disk differs from the blob.
- A filter file is dirty after a switch (`M`, row 6), which confirms the participation exclusion.
- Under `autocrlf=true`, a restore, a stash, and a switch give the same rows as on LF repositories, and `git status`
  is clean. The folded comparison needs no `eol` attribute exclusion.

**F-1 reproduced in both peers.** `git-epochs-simplification-repros/hub-f1-restore.patch` (deleted at the closeout; in git history) (checked with
`git apply --check`) makes the hub test fail with "no decision ran" for `git restore` and `git checkout -- file`, while
the `git stash` control records a decision. `f1-restore.test.ts.txt` makes the clone-peer vitest fail: after the restore the shared
document holds the discard (`A\n` instead of `A edited\n`) and the file is not detached. (The control `git stash` also
fails there today, because the clone peer still takes the retire path until GS-13.) Both were run once in the worktree
and removed again.

**Decision, 2026-12-01 (decision S in the epic).** Gordon accepted the recommendations: the gate also closes on a change
to the `.git/index` mtime, with a disk-event test as a backstop that only requests a decision (F-1); a watcher delete of
a `skip-worktree` file is absent (F-2); `SQUASH_MSG` joins the marker list and `cherry-pick -n` is an author edit (F-3).
The contract, the overview, the epic, GS-1, GS-6a, GS-6b, GS-13, GS-19, GS-20, GS-25, GS-26, and GS-27 are amended.

**Not run.** jj is local only (not installed on the runners). The first GS-28 run re-checks the three platforms for the
new probe calls.

## Clears

The open item in the contract (now replaced by [the resolution](../designs/git-epoch-registry-contract.md#discards-that-leave-no-reflog-entry)), and with it the part of GS-6a, GS-13, GS-25, and GS-26 that waited for it. The CI leg
also gives GS-28 a worked example of pushing a branch and running a workflow on Windows. The other
plans (GS-1 to GS-5, GS-9, GS-11, GS-19 to GS-21) do not depend on this spike and can start before it runs.
