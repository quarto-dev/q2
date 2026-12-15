#!/usr/bin/env python3
"""Helper for the TeX output epic's worker protocol.

The epic is run by agents in several worktrees with no orchestrator. The
protocol is `claude-notes/plans/2026-11-18-tex-output-epic/worker-protocol.md`;
this script performs its mechanical steps so that agents do not type git by
hand. All state lives in git:

- a plan is DONE when its file on the integration branch has `status: done`
  in its front matter;
- a plan is CLAIMED when the branch `plan/tex-<id>` exists (creating a branch
  is atomic, and every worktree shares the refs, so two agents cannot claim
  the same plan);
- a claimed plan whose branch is checked out in no worktree is ORPHANED (its
  agent ended) and is resumed before anything new is claimed.

Subcommands (run from a lane worktree; the lane comes from its directory
name, `workspace-3` = A, `workspace-4` = B, `workspace-5` = C, or `--lane`):

  check                  validate the dependency index, lanes and hot-file chains
  status                 every plan: done, in progress, orphaned, ready or blocked
  next                   what this worktree should do now (first word: RESUME,
                         CLAIM, STEAL or NONE)
  claim ID [--resume]    create `plan/tex-ID` from the integration tip and switch to it
  land                   land the plan branch on the integration branch in one
                         step (optimistic, like `git push`): if nothing came in
                         since the branch's base, or what came in cannot affect
                         the plan, fast-forward; otherwise rebase and exit 6 so
                         the agent reruns the affected gates and lands again.
                         A short lock is held only inside this one call.
  land --abort           abandon a rebase left by a conflict (exit 5)
  dag [--out FILE]       draw the plan DAG as an SVG (columns = dependency depth,
                         fill = state, border = lane); a successful `land` redraws it

Exit codes: 0 ok; 1 error or invalid state; 2 nothing to do or not claimable;
3 busy (claimed elsewhere, or the land lock stayed held past the wait);
4 rebase in progress; 5 rebase conflict; 6 rebased: regate (or fix changelog
hashes), then run `land` again.

The SVG lives outside the repository (default ~/Documents/tex-epic-dag.svg, or
$TEX_EPIC_DAG_SVG, or --out) so that redrawing it never dirties a worktree.

It never pushes. Standard library only: run it as `python3 -I scripts/tex-epic.py`.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import time

INTEGRATION = "feature/tex-output"
EPIC = "claude-notes/plans/2026-09-23-pandoc-hybrid-latex.md"
PLAN_DIR = "claude-notes/plans/2026-11-18-tex-output-epic"
PROTOCOL = PLAN_DIR + "/worker-protocol.md"
PREFIX = "plan/tex-"
LANE_BY_WORKTREE = {"workspace-3": "A", "workspace-4": "B", "workspace-5": "C"}
# The land lock is held only inside one `land` call (seconds), never across the
# agent's gate. A lease older than LEASE_SECONDS, or whose process is gone, is
# reclaimed; a waiter gives up after LOCK_WAIT_SECONDS.
LEASE_SECONDS = 5 * 60
LOCK_WAIT_SECONDS = int(os.environ.get("TEX_EPIC_LOCK_WAIT", "120"))


class Fail(Exception):
    def __init__(self, msg, code=1):
        super().__init__(msg)
        self.code = code


def git(*args, cwd=None, check=True):
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise Fail("git %s failed: %s" % (" ".join(args), (p.stderr or p.stdout).strip()))
    return p.stdout


def git_ok(*args, cwd=None):
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True).returncode == 0


def toplevel():
    return git("rev-parse", "--show-toplevel").strip()


def common_dir():
    return git("rev-parse", "--path-format=absolute", "--git-common-dir", cwd=toplevel()).strip()


def worktrees():
    out = git("worktree", "list", "--porcelain")
    res, cur = [], {}
    for line in out.splitlines() + [""]:
        if not line:
            if cur:
                res.append(cur)
            cur = {}
        elif line.startswith("worktree "):
            cur["path"] = line[9:]
        elif line.startswith("branch "):
            cur["branch"] = line[7:].replace("refs/heads/", "", 1)
        elif line.startswith("HEAD "):
            cur["head"] = line[5:]
    return res


def current_branch():
    return git("branch", "--show-current", cwd=toplevel()).strip()


def integration_worktree():
    for w in worktrees():
        if w.get("branch") == INTEGRATION:
            return w["path"]
    raise Fail("the integration branch %s is not checked out in any worktree "
               "(it belongs in workspace-2)" % INTEGRATION)


def clean(path):
    """No uncommitted changes to tracked files (untracked files do not matter here)."""
    return git("status", "--porcelain", "--untracked-files=no", cwd=path).strip() == ""


def show(ref, path):
    p = subprocess.run(["git", "show", "%s:%s" % (ref, path)], capture_output=True, text=True,
                       cwd=toplevel())
    return p.stdout if p.returncode == 0 else None


def natural(i):
    m = re.fullmatch(r"(\d+)\.(\d+)([a-z]?)", i)
    return (int(m.group(1)), int(m.group(2)), m.group(3))


# ---- data from the integration branch -------------------------------------

def load_deps(ref):
    s = show(ref, EPIC)
    if s is None:
        raise Fail("cannot read %s at %s" % (EPIC, ref))
    blk = s.split("## Dependency index")[1].split("```text")[1].split("```")[0]
    deps = {}
    for line in blk.strip().splitlines():
        for m in re.finditer(r"(\d+\.\d+[ab]?):\s*(.*?)(?=\s{2,}\d+\.\d+[ab]?:|$)", line):
            k, v = m.group(1), m.group(2).strip()
            if v in ("-", "(Gordon)"):
                deps[k] = []
            elif v == "every plan":
                deps[k] = None  # filled below
            else:
                deps[k] = [x.strip() for x in v.split(",")]
    for k, v in deps.items():
        if v is None:
            deps[k] = [x for x in deps if x != k]
    return deps


def protocol_block(ref, marker):
    s = show(ref, PROTOCOL)
    if s is None:
        raise Fail("cannot read %s at %s" % (PROTOCOL, ref))
    lines = s.splitlines()
    try:
        i = lines.index("# tex-epic:" + marker)
    except ValueError:
        raise Fail("no `# tex-epic:%s` block in %s" % (marker, PROTOCOL))
    out = []
    for line in lines[i + 1:]:
        if line.startswith("```"):
            break
        if line.strip():
            out.append(line)
    return out


def load_lanes(ref):
    lane = {}
    for line in protocol_block(ref, "lanes"):
        k, v = line.split(":", 1)
        for pid in v.split():
            lane[pid] = k.strip()
    return lane


def load_chains(ref):
    chains = {}
    for line in protocol_block(ref, "chains"):
        k, v = line.split(":", 1)
        chains[k.strip()] = v.split()
    return chains


def levels(deps):
    lvl = {}

    def L(k, stack=()):
        if k in lvl:
            return lvl[k]
        if k in stack:
            raise Fail("dependency cycle through %s" % k)
        lvl[k] = 1 + max([L(d, stack + (k,)) for d in deps[k]], default=0)
        return lvl[k]

    for k in deps:
        L(k)
    return lvl


def plan_file(ref, pid):
    block, rest = pid.split(".")
    pat = re.compile(r"^%s/%02d\.%s-.*\.md$" % (re.escape(PLAN_DIR), int(block), re.escape(rest)))
    for f in git("ls-tree", "-r", "--name-only", ref, PLAN_DIR).splitlines():
        if pat.match(f):
            return f
    return None


def front_status(text):
    if text is None or not text.startswith("---"):
        return None
    head = text.split("---", 2)[1]
    m = re.search(r"^status:\s*([A-Za-z-]+)", head, re.M)
    return m.group(1) if m else None


class State:
    def __init__(self, ref=INTEGRATION):
        self.ref = ref
        self.deps = load_deps(ref)
        self.lane = load_lanes(ref)
        self.chains = load_chains(ref)
        self.lvl = levels(self.deps)
        self.wts = worktrees()
        self.checked_out = {w["branch"]: w["path"] for w in self.wts if w.get("branch")}
        branches = git("for-each-ref", "--format=%(refname:short)", "refs/heads/" + PREFIX.split("/")[0] + "/").split()
        self.claimed = {b[len(PREFIX):] for b in branches if b.startswith(PREFIX)}
        self.done = set()
        for pid in self.deps:
            f = plan_file(ref, pid)
            if f and front_status(show(ref, f)) == "done":
                self.done.add(pid)

    def chain_blockers(self, pid):
        out = []
        for name, seq in self.chains.items():
            if pid in seq:
                out += [e for e in seq[:seq.index(pid)] if e not in self.done]
        return out

    def blockers(self, pid):
        return [d for d in self.deps[pid] if d not in self.done], self.chain_blockers(pid)

    def kind(self, pid):
        if pid in self.done:
            return "done"
        if pid in self.claimed:
            return "in-progress" if (PREFIX + pid) in self.checked_out else "orphaned"
        d, c = self.blockers(pid)
        return "blocked" if (d or c) else "ready"

    def order(self, ids):
        return sorted(ids, key=lambda p: (self.lvl[p], natural(p)))


def lane_of_here(args):
    if args.lane:
        return args.lane.upper()
    name = os.path.basename(toplevel())
    return LANE_BY_WORKTREE.get(name)


# ---- subcommands ------------------------------------------------------------

def cmd_check(args):
    st = State(args.ref)
    problems = []
    for pid, ds in st.deps.items():
        if plan_file(args.ref, pid) is None:
            problems.append("no plan file for %s" % pid)
        for d in ds:
            if d not in st.deps:
                problems.append("%s depends on unknown plan %s" % (pid, d))
        if pid not in st.lane:
            problems.append("plan %s has no lane" % pid)
    for pid in st.lane:
        if pid not in st.deps:
            problems.append("lane map names unknown plan %s" % pid)
    # dependencies plus hot-file chains must stay acyclic
    edges = {k: set(v) for k, v in st.deps.items()}
    for seq in st.chains.values():
        for i, p in enumerate(seq):
            if p not in edges:
                problems.append("chain names unknown plan %s" % p)
                continue
            edges[p].update(q for q in seq[:i] if q in edges)
    color = {}

    def visit(k, path):
        if color.get(k) == 2:
            return
        if color.get(k) == 1:
            problems.append("cycle: " + " -> ".join(path + [k]))
            return
        color[k] = 1
        for d in sorted(edges[k]):
            visit(d, path + [k])
        color[k] = 2

    for k in edges:
        visit(k, [])
    for p in problems:
        print("PROBLEM:", p)
    print("%d plans, %d lanes, %d chains, %d problems"
          % (len(st.deps), len(set(st.lane.values())), len(st.chains), len(problems)))
    return 1 if problems else 0


def cmd_status(args):
    st = State(args.ref)
    for pid in sorted(st.deps, key=natural):
        k = st.kind(pid)
        extra = ""
        if k == "in-progress":
            extra = " (in %s)" % os.path.basename(st.checked_out[PREFIX + pid])
        elif k == "blocked":
            d, c = st.blockers(pid)
            extra = " waiting on %s" % ", ".join(d + [x + "(hot file)" for x in c if x not in d])
        if args.lane and st.lane.get(pid) != args.lane.upper():
            continue
        print("%-5s lane %s  level %-2d %-11s%s" % (pid, st.lane.get(pid, "?"), st.lvl[pid], k, extra))
    return 0


# ---- the DAG picture ------------------------------------------------------

LANE_COLOR = {"A": "#1565c0", "B": "#c62828", "C": "#2e7d32"}
STATE_FILL = {"done": "#c8e6c9", "in-progress": "#ffe082", "orphaned": "#ffccbc",
              "ready": "#bbdefb", "blocked": "#eeeeee"}
NODE_W, NODE_H, COL_STEP, ROW_STEP, LEFT, TOP = 60, 22, 96, 30, 40, 50


def dag_svg(st):
    """The plan DAG as SVG text: one column per dependency depth, plans in natural order down
    each column, an edge from each dependency to its dependent. A plan that depends on every
    plan (the closeout) is drawn without edges, which would only be a fan of 70 lines."""
    cols = {}
    for pid in st.order(st.deps):
        cols.setdefault(st.lvl[pid], []).append(pid)
    for ids in cols.values():
        ids.sort(key=natural)
    pos = {}
    for lvl, ids in cols.items():
        for row, pid in enumerate(ids):
            pos[pid] = (LEFT + COL_STEP * (lvl - 1), TOP + ROW_STEP * row)
    width = LEFT + COL_STEP * max(cols) + 60
    height = TOP + ROW_STEP * max(len(v) for v in cols.values()) + 70
    kinds = {pid: st.kind(pid) for pid in st.deps}
    counts = {}
    for k in kinds.values():
        counts[k] = counts.get(k, 0) + 1
    out = ['<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" '
           'font-family="Helvetica,Arial,sans-serif"><rect width="100%%" height="100%%" fill="white"/>'
           % (width, height)]
    out.append('<text x="%d" y="24" font-size="16" font-weight="bold">TeX output epic: plan DAG '
               '(columns = dependency depth; border = lane A blue, B red, C green)</text>' % LEFT)
    everyone = {p for p, d in st.deps.items() if len(d) >= len(st.deps) - 1}
    for pid, ds in st.deps.items():
        if pid in everyone:
            continue
        x2, y2 = pos[pid]
        for d in ds:
            x1, y1 = pos[d][0] + NODE_W, pos[d][1] + NODE_H // 2
            out.append('<path d="M%d,%d C%d,%d %d,%d %d,%d" fill="none" stroke="#999" '
                       'stroke-width="0.6" opacity="0.55"/>'
                       % (x1, y1, x1 + 30, y1, x2 - 30, y2 + NODE_H // 2, x2, y2 + NODE_H // 2))
    for lvl in sorted(cols):
        for pid in cols[lvl]:
            x, y = pos[pid]
            out.append('<rect x="%d" y="%d" width="%d" height="%d" rx="4" fill="%s" stroke="%s" '
                       'stroke-width="1.6"/><text x="%d" y="%d" font-size="12" '
                       'text-anchor="middle">%s</text>'
                       % (x, y, NODE_W, NODE_H, STATE_FILL[kinds[pid]],
                          LANE_COLOR.get(st.lane.get(pid), "#000"), x + NODE_W // 2, y + 15, pid))
    ly = height - 28
    lx = LEFT
    for k in ("done", "in-progress", "orphaned", "ready", "blocked"):
        out.append('<rect x="%d" y="%d" width="16" height="12" rx="2" fill="%s" stroke="#777"/>'
                   '<text x="%d" y="%d" font-size="12">%s (%d)</text>'
                   % (lx, ly, STATE_FILL[k], lx + 22, ly + 11, k, counts.get(k, 0)))
        lx += 150
    out.append('<text x="%d" y="%d" font-size="12" fill="#555">%d of %d plans done; drawn %s from %s</text>'
                % (lx + 20, ly + 11, counts.get("done", 0), len(st.deps),
                   time.strftime("%Y-%m-%d %H:%M"), INTEGRATION))
    out.append("</svg>")
    return "\n".join(out) + "\n"


def dag_path(args=None):
    given = getattr(args, "out", None) or os.environ.get("TEX_EPIC_DAG_SVG")
    return os.path.expanduser(given or "~/Documents/tex-epic-dag.svg")


def write_dag(st, path):
    d = os.path.dirname(path) or "."
    os.makedirs(d, exist_ok=True)
    tmp = path + ".tmp%d" % os.getpid()
    with open(tmp, "w") as f:
        f.write(dag_svg(st))
    os.replace(tmp, path)


def cmd_dag(args):
    path = dag_path(args)
    write_dag(State(args.ref), path)
    print("WROTE %s" % path)
    return 0


def cmd_next(args):
    st = State(args.ref)
    cur = current_branch()
    if cur.startswith(PREFIX):
        pid = cur[len(PREFIX):]
        print("RESUME %s (the current branch %s is an unfinished plan)" % (pid, cur))
        return 0
    lane = lane_of_here(args)
    if not lane:
        raise Fail("cannot tell the lane: run from workspace-3, 4 or 5, or pass --lane A|B|C")
    orphans = st.order([p for p in st.claimed if st.kind(p) == "orphaned"])
    if orphans:
        print("RESUME %s (orphaned branch %s%s: its agent ended; continue it)" % (orphans[0], PREFIX, orphans[0]))
        return 0
    ready = st.order([p for p in st.deps if st.kind(p) == "ready"])
    own = [p for p in ready if st.lane.get(p) == lane]
    if own:
        print("CLAIM %s (lane %s, level %d)" % (own[0], lane, st.lvl[own[0]]))
        return 0
    if ready:
        print("STEAL %s (lane %s has no ready plan; this one belongs to lane %s)"
              % (ready[0], lane, st.lane.get(ready[0])))
        return 0
    waiting = sorted([p for p in st.deps if st.kind(p) == "in-progress"], key=natural)
    if all(st.kind(p) == "done" for p in st.deps):
        print("NONE every plan is done")
    else:
        print("NONE nothing is ready; in progress elsewhere: %s" % (", ".join(waiting) or "nothing"))
    return 2


def cmd_claim(args):
    st = State(args.ref)
    pid = args.id
    if pid not in st.deps:
        raise Fail("unknown plan %s" % pid)
    top = toplevel()
    if not clean(top):
        raise Fail("this worktree has uncommitted changes; commit or discard them first")
    cur = current_branch()
    if cur.startswith(PREFIX) and cur != PREFIX + pid:
        raise Fail("you are on the unfinished plan branch %s; resume it or land it first" % cur)
    br = PREFIX + pid
    if args.resume:
        if pid not in st.claimed:
            raise Fail("plan %s has no branch to resume" % pid, 2)
        if br in st.checked_out and st.checked_out[br] != top:
            raise Fail("%s is checked out in %s" % (br, st.checked_out[br]), 3)
        git("switch", br, cwd=top)
        print("RESUMED %s on %s" % (pid, br))
        return 0
    k = st.kind(pid)
    if k != "ready":
        d, c = st.blockers(pid) if k == "blocked" else ([], [])
        raise Fail("plan %s is %s%s" % (pid, k, (" (waiting on %s)" % ", ".join(d + c)) if (d or c) else ""),
                   3 if k in ("in-progress", "orphaned") else 2)
    p = subprocess.run(["git", "branch", br, INTEGRATION], capture_output=True, text=True, cwd=top)
    if p.returncode != 0:
        raise Fail("could not create %s (someone claimed it first?): %s" % (br, p.stderr.strip()), 3)
    git("switch", br, cwd=top)
    print("CLAIMED %s on %s at %s" % (pid, br, git("rev-parse", "--short", "HEAD", cwd=top).strip()))
    return 0


def lock_path():
    return os.path.join(common_dir(), "tex-epic-land.lock")


def read_holder():
    try:
        with open(os.path.join(lock_path(), "holder")) as f:
            lines = f.read().splitlines()
        return lines[0], float(lines[1]), int(lines[2])
    except (OSError, ValueError, IndexError):
        return None


def release_lock():
    lp = lock_path()
    try:
        os.remove(os.path.join(lp, "holder"))
    except OSError:
        pass
    try:
        os.rmdir(lp)
    except OSError:
        pass


def pid_alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except OSError:
        return True
    return True


def lease_expired(lp):
    h = read_holder()
    if h:
        return time.time() - h[1] > LEASE_SECONDS or not pid_alive(h[2])
    try:  # holder file not written yet: judge by the directory's age
        return time.time() - os.path.getmtime(lp) > LEASE_SECONDS
    except OSError:
        return False


def acquire_lock(branch):
    """Take the land lock, waiting up to LOCK_WAIT_SECONDS; reclaim an expired lease."""
    lp = lock_path()
    deadline = time.time() + LOCK_WAIT_SECONDS
    while True:
        try:
            os.mkdir(lp)
        except FileExistsError:
            if lease_expired(lp):
                try:  # atomic: only one reclaimer wins the rename
                    os.rename(lp, "%s.stale.%d" % (lp, os.getpid()))
                except OSError:
                    continue
                shutil.rmtree("%s.stale.%d" % (lp, os.getpid()), ignore_errors=True)
                continue
            if time.time() >= deadline:
                h = read_holder()
                raise Fail("the land lock is held by %s (%d s old) and stayed held for %d s; run `land` again"
                           % (h[0] if h else "an unknown holder", time.time() - h[1] if h else -1,
                              LOCK_WAIT_SECONDS), 3)
            time.sleep(1)
            continue
        with open(os.path.join(lp, "holder"), "w") as f:
            f.write("%s\n%f\n%d\n" % (branch, time.time(), os.getpid()))
        return


# ---- what could an incoming change affect? --------------------------------

NOTES_PREFIXES = ("claude-notes/",)


def crate_graph(top):
    """{crate dir: name}, {name: set of names it depends on}, from `cargo metadata`; None on failure."""
    p = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"],
                       capture_output=True, text=True, cwd=top)
    if p.returncode != 0:
        return None
    try:
        import json
        pk = json.loads(p.stdout)["packages"]
    except (ValueError, KeyError):
        return None
    dirs = {}
    for x in pk:
        d = os.path.relpath(os.path.dirname(x["manifest_path"]), top).replace(os.sep, "/")
        dirs[d] = x["name"]
    names = set(dirs.values())
    deps = {x["name"]: {d["name"] for d in x["dependencies"] if d["name"] in names} for x in pk}
    return dirs, deps


def closure(seed, deps):
    """Everything the seed crates depend on, or that depends on them (transitively)."""
    rev = {}
    for k, vs in deps.items():
        for v in vs:
            rev.setdefault(v, set()).add(k)
    out = set(seed)
    for edges in (deps, rev):
        todo, seen = list(seed), set(seed)
        while todo:
            for n in edges.get(todo.pop(), ()):
                if n not in seen:
                    seen.add(n)
                    todo.append(n)
        out |= seen
    return out


def groups_of(paths, graph):
    """Group each path: notes (ignored), docs, web, crate:<name>, or other (unknown: always matters)."""
    out = set()
    for p in paths:
        if p.startswith(NOTES_PREFIXES):
            continue
        if p.startswith("docs/"):
            out.add("docs")
        elif p.startswith(("hub-client/", "ts-packages/")):
            out.add("web")
        elif p.startswith("crates/") and graph is not None:
            dirs = [d for d in graph[0] if p.startswith(d + "/")]
            out.add("crate:" + graph[0][max(dirs, key=len)] if dirs else "web")  # crates outside the workspace are wasm
        else:
            out.add("other")
    return out


def overlap(mine, incoming, graph):
    """The incoming groups that could invalidate a gate that passed on `mine` (sorted names)."""
    if not incoming:
        return []
    if "other" in incoming or (mine and "other" in mine):
        return sorted(incoming)
    related = set()
    if graph is not None:
        seed = {g[6:] for g in mine if g.startswith("crate:")}
        related = {"crate:" + n for n in closure(seed, graph[1])}
    hit = set()
    for g in incoming:
        if g in mine or g in related:
            hit.add(g)
    # the wasm build consumes the rust crates: crate edits meet web edits both ways
    if "web" in mine and any(g.startswith("crate:") for g in incoming):
        hit |= {g for g in incoming if g.startswith("crate:")}
    if "web" in incoming and any(g.startswith("crate:") for g in mine):
        hit.add("web")
    return sorted(hit)


def rebase_in_progress(top):
    gd = git("rev-parse", "--git-dir", cwd=top).strip()
    gd = gd if os.path.isabs(gd) else os.path.join(top, gd)
    return os.path.isdir(os.path.join(gd, "rebase-merge")) or os.path.isdir(os.path.join(gd, "rebase-apply"))


def cmd_land(args):
    top = toplevel()
    br = current_branch()
    if args.abort:
        if rebase_in_progress(top):
            git("rebase", "--abort", cwd=top)
        print("ABORTED the land of %s" % br)
        return 0
    if rebase_in_progress(top):
        raise Fail("a rebase is in progress: resolve it, `git rebase --continue`, rerun the gate, then run land again", 4)
    if not br.startswith(PREFIX):
        raise Fail("not on a plan branch (%s)" % (br or "detached HEAD"))
    pid = br[len(PREFIX):]
    if not clean(top):
        raise Fail("uncommitted changes: commit them first")
    f = plan_file("HEAD", pid)
    if f is None or front_status(show("HEAD", f)) != "done":
        raise Fail("the plan file does not say `status: done` on this branch; reconcile the checklist, "
                   "set the status and commit before landing")
    iw = integration_worktree()
    if not clean(iw):
        raise Fail("the integration worktree %s has uncommitted changes; do not edit there" % iw)
    acquire_lock(br)
    try:
        mb = git("merge-base", INTEGRATION, "HEAD", cwd=top).strip()
        incoming = git("log", "--oneline", "%s..%s" % (mb, INTEGRATION), cwd=top).splitlines()
        if incoming:
            mine_paths = git("diff", "--name-only", "%s..HEAD" % mb, cwd=top).splitlines()
            their_paths = git("diff", "--name-only", "%s..%s" % (mb, INTEGRATION), cwd=top).splitlines()
            graph = crate_graph(top)
            hit = overlap(groups_of(mine_paths, graph), groups_of(their_paths, graph), graph)
            hub_changed = any(p.startswith("hub-client/") and p != "hub-client/changelog.md"
                              for p in mine_paths)
            p = subprocess.run(["git", "rebase", INTEGRATION], capture_output=True, text=True, cwd=top)
            if p.returncode != 0:
                raise Fail("rebase conflict (the lock is released). Resolve it, `git rebase --continue`, rerun the "
                           "gate, then run `land` again; or `land --abort`.\n%s" % p.stdout.strip()[-600:], 5)
            tip = git("rev-parse", "--short", INTEGRATION, cwd=top).strip()
            listing = "\n  " + "\n  ".join(incoming[:20])
            if hit:
                print("REBASED %s onto %s: %d integration commits came in:%s" % (pid, tip, len(incoming), listing))
                print("RETRY: the incoming commits touch %s, which this plan's gate covers. Rerun the gate for "
                      "those crates (and dependents), then run `land` again. Nothing is locked." % ", ".join(hit))
                return 6
            if hub_changed:
                print("REBASED %s onto %s: %d integration commits came in:%s" % (pid, tip, len(incoming), listing))
                print("RETRY: the incoming commits cannot affect the gate, but the rebase changed this plan's "
                      "hub-client commit hashes. Fix the hashes in hub-client/changelog.md, commit, then run "
                      "`land` again. No gate rerun is needed.")
                return 6
            print("REBASED %s onto %s: %d independent integration commits came in (gate still valid):%s"
                  % (pid, tip, len(incoming), listing))
        git("merge", "--ff-only", br, cwd=iw)
        sha = git("rev-parse", "--short", INTEGRATION, cwd=top).strip()
        git("switch", "--detach", INTEGRATION, cwd=top)
        git("branch", "-d", br, cwd=top)
    finally:
        release_lock()
    print("LANDED %s at %s; this worktree is now detached at the integration tip" % (pid, sha))
    try:  # the picture is a convenience: never let it fail a landing
        path = dag_path()
        write_dag(State(), path)
        print("Redrew the plan DAG: %s" % path)
    except Exception as e:  # noqa: BLE001
        print("note: could not redraw the plan DAG (%s)" % e, file=sys.stderr)
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--lane", help="A, B or C (default: from the worktree directory name)")
    ap.add_argument("--ref", default=INTEGRATION, help="read plans and the protocol at this ref")
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("check")
    sub.add_parser("status")
    sub.add_parser("next")
    dg = sub.add_parser("dag")
    dg.add_argument("--out", help="where to write the SVG (default ~/Documents/tex-epic-dag.svg)")
    c = sub.add_parser("claim")
    c.add_argument("id")
    c.add_argument("--resume", action="store_true")
    la = sub.add_parser("land")
    la.add_argument("--abort", action="store_true")
    args = ap.parse_args(argv)
    try:
        return {"check": cmd_check, "status": cmd_status, "next": cmd_next,
                "claim": cmd_claim, "land": cmd_land, "dag": cmd_dag}[args.cmd](args)
    except Fail as e:
        print("ERROR: %s" % e, file=sys.stderr)
        return e.code


if __name__ == "__main__":
    sys.exit(main())
