#!/usr/bin/env python3
"""epic-lanes: run an epic's plans with any number of worker agents and no orchestrator.

Generalized from the TeX output epic's helper. The script is installed once per repository
(in its scripts directory, such as `scripts/epic-lanes.py`) and run with `--dir <epic dir>`;
everything epic-specific comes from the epic directory's `epic.toml` and from each plan
file's front matter. (Older installs keep a copy next to `epic.toml`, where `--dir` is optional.) State lives in git:

- a plan is DONE when its file on the integration branch says `status: done`;
- a plan is CLAIMED when its branch `<branch_prefix><id>` exists (creating a branch is atomic,
  and every worktree shares the refs, so two agents cannot claim the same plan);
- a claimed plan whose branch is checked out in no worktree is ORPHANED (its agent ended)
  and is resumed before anything new is claimed.

Plan front matter (all keys optional except `id`):

  id: "3.6"                 stable plan id (quote it: YAML reads 3.10 as 3.1)
  depends-on: ["3.2", "3.4"]   or `all` (a closeout plan), or []
  files: [path, ...]        files the plan edits (feeds hot-file chain proposals)
  size: 2                   relative effort, default 1 (feeds `schedule`)
  group: "3"                group for the end-of-group gate, default the id up to its first dot
  gate: [cmd, ...]          extra gate commands for this plan
  status: done              set in the plan's last commit; the only thing `land` requires

Subcommands (run from a worker worktree unless noted). Plans are not assigned to workers: every
worker takes the lowest-level ready plan. `[[workers]]` in epic.toml only names the worktrees, for
`prompts`, `doctor`, the capacity estimate and the picture:

  intake [--apply]       (setup) check plans for ids, dependencies, files and size; --apply
                         writes missing `id`, `depends-on` and `files` front matter
  chains                 (setup) propose hot-file chains from the plans' `files`
  observed               compare each started plan's `files:` with what its commits changed
  schedule [--workers N]
                         (setup) simulate the plans on N workers: critical path, idle windows,
                         what one more worker would buy
  protocol [--force]     (setup) render worker-protocol.md from the template and epic.toml
  doctor                 (setup) verify the integration and worker worktrees
  prompts                print the paste-ready prompt for each worker workspace
  check                  validate plans, dependencies and chains
  status                 every plan: done, in progress, orphaned, ready or blocked
  next                   what this worktree should do now: RESUME, CLAIM or NONE
  gate [ID]              the gate commands for a plan (and the end-of-group gate)
  claim ID [--resume]    create the plan branch from the integration tip and switch to it
  land                   land the plan branch on the integration branch in one call, optimistic
                         like `git push`: the agent rebases and gates first, with no lock held.
                         `land` takes a short lock, and if nothing came in since the branch's
                         base, or what came in cannot affect the plan's gate (see [classify] in
                         epic.toml), it redraws the views into the plan's last commit and
                         fast-forwards; otherwise it rebases and exits 6 so the agent reruns the
                         gate and lands again. The lock is held only inside this one call.
  rebase                  rebase the plan branch onto the integration branch, keeping `git subtree` merges under
                         their prefix (never use a plain `git rebase` on a branch that holds one)
  land --abort           abandon a rebase left by a conflict (exit 5)
  land-note              fast-forward the integration branch with a `note/` branch that changes only the
                         epic directory (owner-action evidence after a plan has landed)
  views [--out DIR]      redraw the dag drawing and status page (<short>-dag.svg, <short>-status.md; what `land` commits)

Exit codes: 0 ok; 1 error or invalid state; 2 nothing to do or not claimable; 3 busy (claimed
elsewhere, or the land lock stayed held past the wait); 4 rebase in progress; 5 rebase conflict;
6 rebased: rerun the affected gate (or follow the rebase notice), then run `land` again.

It never pushes. Standard library only (Python 3.11+), plus Graphviz's `dot` on PATH to draw dag.svg:
run it as `python3 -I epic-lanes.py`.
"""
import argparse
import fnmatch
import json
import math
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
import textwrap
import tomllib

VERSION = "1.3.0"
LEASE_SECONDS = 5 * 60
LOCK_WAIT_SECONDS = int(os.environ.get("EPIC_LANES_LOCK_WAIT", "120"))
AMBIGUOUS_WORDS = 30
DEFAULT_PLAN_FILE_REGEX = r"^(\d+(?:\.\d+)*[a-z]?)[-_.].*\.md$"
NON_PLAN_FILES = {"index.md", "status.md", "README.md"}
STATE_FILL = {"done": "#c8e6c9", "in-progress": "#ffe082", "orphaned": "#ffccbc",
              "ready": "#bbdefb", "blocked": "#eeeeee"}
KINDS = ("done", "in-progress", "orphaned", "ready", "blocked")

EPIC_DIR = os.path.dirname(os.path.abspath(__file__))
CFG = {}


class Fail(Exception):
    def __init__(self, msg, code=1):
        super().__init__(msg)
        self.code = code


# ---- git ------------------------------------------------------------------

def git(*args, cwd=None, check=True):
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise Fail("git %s failed: %s" % (" ".join(args), (p.stderr or p.stdout).strip()))
    return p.stdout


def git_ok(*args, cwd=None):
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True).returncode == 0


def toplevel(cwd=None):
    return git("rev-parse", "--show-toplevel", cwd=cwd).strip()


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


def clean(path):
    """No uncommitted changes to tracked files (untracked files do not matter here)."""
    return git("status", "--porcelain", "--untracked-files=no", cwd=path).strip() == ""


def epic_rel():
    """The epic directory, relative to its repository root."""
    return os.path.relpath(EPIC_DIR, toplevel(EPIC_DIR)).replace(os.sep, "/")


def rel_path(name):
    r = epic_rel()
    return name if r == "." else r + "/" + name


# ---- config -----------------------------------------------------------------

def load_config():
    path = os.path.join(EPIC_DIR, "epic.toml")
    try:
        with open(path, "rb") as f:
            raw = tomllib.load(f)
    except OSError:
        raise Fail("no epic.toml in %s: pass --dir <the epic directory> (the script may live elsewhere, such as "
                   "scripts/), or copy the skill's template there" % EPIC_DIR)
    except tomllib.TOMLDecodeError as e:
        raise Fail("epic.toml: %s" % e)
    e = raw.get("epic", {})
    for k in ("name", "integration_branch", "integration_workspace", "branch_prefix"):
        if not e.get(k):
            raise Fail("epic.toml [epic] needs `%s`" % k)
    CFG.clear()
    CFG.update(
        name=e["name"], integration=e["integration_branch"], integration_ws=e["integration_workspace"],
        prefix=e["branch_prefix"], protocol=e.get("protocol", ("%s-" % e["short"] if e.get("short") else "") + "worker-protocol.md"),
        title=e.get("title", ""), script=e.get("script", ""),
        short=e.get("short", ""),
        dag_name=("%s-" % e["short"] if e.get("short") else "") + "dag.svg",
        status_name=("%s-" % e["short"] if e.get("short") else "") + "status.md",
        views_dir=e.get("views_dir", "."), max_items=int(e.get("max_checklist_items", 40)),
        priority=e.get("priority", "level"), file_regex=e.get("plan_file_regex", DEFAULT_PLAN_FILE_REGEX),
        chain_ignore=list(e.get("chain_ignore", [])),
        workers=[w["workspace"] for w in raw.get("workers", [])],
        lanes_by_ws={w["workspace"]: w.get("lane") or chr(ord("A") + i)
                     for i, w in enumerate(raw.get("workers", []))},
        chains={k: [str(x) for x in v] for k, v in raw.get("chains", {}).items()},
        gate_plan=list(raw.get("gates", {}).get("plan", [])),
        gate_block=list(raw.get("gates", {}).get("block", [])),
        classify=load_classify(raw),
        notices=load_notices(raw),
    )
    if CFG["priority"] not in ("level", "critical-path"):
        raise Fail("epic.toml: priority must be `level` or `critical-path`")


def _prefixes(v, what):
    if not isinstance(v, list) or not all(isinstance(x, str) and x for x in v):
        raise Fail("epic.toml: %s must be a list of path prefixes" % what)
    return [x.lstrip("./") for x in v]


def load_classify(raw):
    """[classify]: how `land` decides whether incoming commits could invalidate a passed gate."""
    c = raw.get("classify", {})
    graph = c.get("graph", "")
    if graph not in ("", "cargo"):
        raise Fail("epic.toml: [classify] graph must be \"cargo\" (or omitted)")
    groups = {name: _prefixes(v, "[classify.groups] %s" % name) for name, v in c.get("groups", {}).items()}
    couples = []
    for pair in c.get("couples", []):
        if not (isinstance(pair, list) and len(pair) == 2 and all(isinstance(x, str) for x in pair)):
            raise Fail("epic.toml: [classify] couples must be pairs of group names, such as [[\"web\", \"crate:*\"]]")
        couples.append((pair[0], pair[1]))
    return dict(ignore=_prefixes(c.get("ignore", []), "[classify] ignore"), graph=graph, groups=groups, couples=couples)


def load_notices(raw):
    """[[rebase_notices]]: paths whose content depends on the plan's commit hashes."""
    out = []
    for n in raw.get("rebase_notices", []):
        if not n.get("paths") or not n.get("message"):
            raise Fail("epic.toml: each [[rebase_notices]] needs `paths` and `message`")
        out.append(dict(paths=_prefixes(n["paths"], "[[rebase_notices]] paths"),
                        **{"except": _prefixes(n.get("except", []), "[[rebase_notices]] except")}, message=n["message"]))
    return out


def script_rel():
    """The installed copy of this script, relative to the repository root (`[epic] script`; by default
    `epic-lanes.py` in the epic directory, where older installs put it)."""
    return CFG["script"].lstrip("./") if CFG["script"] else rel_path("epic-lanes.py")


# ---- front matter and plans ---------------------------------------------------

def natural(i):
    return tuple((0, int(x)) if x.isdigit() else (1, x) for x in re.findall(r"\d+|[A-Za-z]+", i))


def norm_id(s):
    return re.sub(r"\b0+(\d)", r"\1", s.strip())


def _scalar(v):
    v = v.strip()
    if v[:1] in "\"'" and v[-1:] == v[:1] and len(v) >= 2:
        return v[1:-1]
    return v


def _value(raw):
    v = raw.strip()
    if v.startswith("["):
        inner = v[1:v.rindex("]")] if "]" in v else v[1:]
        return [_scalar(x) for x in inner.split(",") if x.strip()]
    if v[:1] in "\"'":
        q = v[0]
        end = v.find(q, 1)
        return v[1:end] if end > 0 else v
    return re.split(r"\s+#", v, maxsplit=1)[0].strip()


def parse_front(text):
    if not text or not text.startswith("---"):
        return {}
    parts = text.split("---", 2)
    if len(parts) < 3:
        return {}
    out, key = {}, None
    for line in parts[1].splitlines():
        m = re.match(r"^([A-Za-z_][\w-]*):\s*(.*)$", line)
        if m:
            key = m.group(1)
            val = m.group(2)
            out[key] = _value(val) if val.strip() and not val.strip().startswith("#") else ""
        elif key and re.match(r"^\s+-\s+", line):
            if not isinstance(out[key], list):
                out[key] = []
            out[key].append(_scalar(re.sub(r"^\s+-\s+", "", line).split("  #")[0]))
    return out


def set_front(text, key, value):
    """Set a front matter key (quoted scalars/lists), replacing an existing line."""
    if isinstance(value, list):
        rendered = "[" + ", ".join('"%s"' % v for v in value) + "]"
    elif value == "all" and key == "depends-on":
        rendered = "all"
    else:
        rendered = '"%s"' % value if key in ("id", "group") else str(value)
    line = "%s: %s" % (key, rendered)
    if not text.startswith("---"):
        return "---\n%s\n---\n\n%s" % (line, text)
    _, head, rest = text.split("---", 2)
    lines = head.split("\n")
    out, skipping, done = [], False, False
    for ln in lines:
        if skipping and re.match(r"^\s+-\s+", ln):
            continue
        skipping = False
        if re.match(r"^%s:" % re.escape(key), ln):
            out.append(line)
            skipping, done = True, True
        else:
            out.append(ln)
    if not done:
        while out and out[-1] == "":
            out.pop()
        out.append(line)
        out.append("")
    return "---" + "\n".join(out) + "---" + rest


def read_blobs(ref, paths):
    if not paths:
        return {}
    p = subprocess.run(["git", "cat-file", "--batch"], input="".join("%s:%s\n" % (ref, x) for x in paths).encode(),
                       capture_output=True, cwd=toplevel())
    data, i, out = p.stdout, 0, {}
    for x in paths:
        j = data.index(b"\n", i)
        hdr = data[i:j].decode().split()
        if len(hdr) == 3 and hdr[1] == "blob":
            n = int(hdr[2])
            out[x] = data[j + 1:j + 1 + n].decode("utf-8", "replace")
            i = j + 1 + n + 1
        else:
            out[x] = None
            i = j + 1
    return out


def md_files(ref):
    r = epic_rel()
    names = git("ls-tree", "-r", "--name-only", "--full-name", ref, "--", r, cwd=toplevel()).splitlines()
    skip = NON_PLAN_FILES | {CFG["protocol"], CFG["status_name"]}
    res = []
    for n in names:
        d, b = os.path.split(n)
        if (d or ".") == r and b.endswith(".md") and b not in skip:
            res.append(n)
    return res


def owner_actions(text):
    """The unchecked `- [ ]` items of a plan's "Deferred to the owner" section (first line of each)."""
    found, inside = [], False
    for line in (text or "").splitlines():
        if line.startswith("## "):
            inside = line.strip() == "## Deferred to the owner"
        elif inside and line.startswith("- [ ] "):
            found.append(line[len("- [ ] "):].strip())
    return found


def read_plans(ref):
    """{id: plan dict} for every file under the epic directory whose front matter has an id."""
    names = md_files(ref)
    texts = read_blobs(ref, names)
    plans = {}
    for n in names:
        fm = parse_front(texts[n])
        if "id" not in fm or not fm["id"]:
            continue
        pid = str(fm["id"])
        dep = fm.get("depends-on", fm.get("depends_on", []))
        if isinstance(dep, str):
            dep = "all" if dep.strip().lower() == "all" else ([dep] if dep.strip() else [])
        plans[pid] = dict(
            id=pid, path=n, title=str(fm.get("title", pid)), status=str(fm.get("status", "")).split()[0] if fm.get("status") else "",
            deps=[str(x) for x in dep] if isinstance(dep, list) else dep,
            files=[str(x) for x in fm.get("files", [])] if isinstance(fm.get("files", []), list) else [],
            size=max(1, int(fm["size"])) if str(fm.get("size", "")).isdigit() else 1,
            group=str(fm["group"]) if fm.get("group") else (pid.split(".")[0] if "." in pid else ""),
            gate=[str(x) for x in fm.get("gate", [])] if isinstance(fm.get("gate", []), list) else [],
            owner_actions=owner_actions(texts[n]),
        )
    allids = set(plans)
    peers = {p for p, v in plans.items() if v["deps"] == "all"}
    for p, v in plans.items():
        if v["deps"] == "all":
            v["deps"] = sorted(allids - peers, key=natural)
            v["closeout"] = True
        else:
            v["closeout"] = False
    return plans


def levels(deps):
    lvl = {}

    def L(k, stack=()):
        if k in lvl:
            return lvl[k]
        if k in stack:
            raise Fail("dependency cycle through %s" % k)
        lvl[k] = 1 + max([L(d, stack + (k,)) for d in deps[k] if d in deps], default=0)
        return lvl[k]

    for k in deps:
        L(k)
    return lvl


class State:
    def __init__(self, ref=None):
        self.ref = ref or CFG["integration"]
        self.plans = read_plans(self.ref)
        self.deps = {p: v["deps"] for p, v in self.plans.items()}
        self.chains = CFG["chains"]
        self.lvl = levels(self.deps)
        self.wts = worktrees()
        self.checked_out = {w["branch"]: w["path"] for w in self.wts if w.get("branch")}
        ns = CFG["prefix"].split("/")[0] + "/" if "/" in CFG["prefix"] else ""
        branches = git("for-each-ref", "--format=%(refname:short)", "refs/heads/" + ns).split()
        self.claimed = {b[len(CFG["prefix"]):] for b in branches if b.startswith(CFG["prefix"])}
        self.done = {p for p, v in self.plans.items() if v["status"] == "done"}
        self._tail = None

    def chain_blockers(self, pid):
        out = []
        for seq in self.chains.values():
            if pid in seq:
                out += [e for e in seq[:seq.index(pid)] if e not in self.done]
        return out

    def blockers(self, pid):
        return [d for d in self.deps[pid] if d not in self.done], self.chain_blockers(pid)

    def kind(self, pid):
        if pid in self.done:
            return "done"
        if pid in self.claimed:
            return "in-progress" if (CFG["prefix"] + pid) in self.checked_out else "orphaned"
        d, c = self.blockers(pid)
        return "blocked" if (d or c) else "ready"

    def preds(self):
        edges = {k: set(v) for k, v in self.deps.items()}
        for seq in self.chains.values():
            for i, p in enumerate(seq):
                if p in edges:
                    edges[p].update(q for q in seq[:i] if q in edges)
        return edges

    def tail(self):
        """Longest weighted path from each plan to the end (the plan's own size included)."""
        if self._tail is None:
            succ = {k: set() for k in self.plans}
            for p, ds in self.preds().items():
                for d in ds:
                    if d in succ:
                        succ[d].add(p)
            memo = {}

            def T(k):
                if k not in memo:
                    memo[k] = self.plans[k]["size"] + max([T(s) for s in succ[k]], default=0)
                return memo[k]

            self._tail = {k: T(k) for k in self.plans}
        return self._tail

    def order(self, ids):
        if CFG["priority"] == "critical-path":
            t = self.tail()
            return sorted(ids, key=lambda p: (-t[p], self.lvl[p], natural(p)))
        return sorted(ids, key=lambda p: (self.lvl[p], natural(p)))


def integration_worktree():
    for w in worktrees():
        if w.get("branch") == CFG["integration"]:
            return w["path"]
    raise Fail("the integration branch %s is not checked out in any worktree (it belongs in %s)"
               % (CFG["integration"], CFG["integration_ws"]))


def workspace_path(name):
    for w in worktrees():
        if os.path.basename(w["path"]) == name:
            return w["path"]
    return os.path.join(os.path.dirname(integration_worktree()), name)


# ---- setup: intake, chains, schedule --------------------------------------------

def prose_deps(text, id_by_file):
    m = re.search(r"^## Depends on\s*\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not m:
        return None
    body = m.group(1)
    links = re.findall(r"\[([^\]]+)\]\(([^)]+\.md)\)", body)
    if links:
        # a link inside a long explanatory sentence is a mention, not a dependency (a plan that says "its
        # gate is plan 5.5, not here" must not depend on 5.5): leave those for the agent to decide
        for sent in re.split(r"(?<=[.;])\s+(?=[A-Z`\[])", body):
            if re.search(r"\]\([^)]+\.md\)", sent):
                if len(re.sub(r"\[[^\]]*\]\([^)]*\)|`[^`]*`", " ", sent).split()) > AMBIGUOUS_WORDS:
                    return "ambiguous"
    ids = []
    for label, href in links:
        base = os.path.basename(href)
        pid = id_by_file.get(base) or (norm_id(label) if re.fullmatch(r"\d+(?:\.\d+)*[a-z]?", norm_id(label)) else None)
        if pid and pid not in ids:
            ids.append(pid)
    if ids:
        return ids
    low = body.lower()
    if re.search(r"\bevery(thing| plan| other plan)\b|\ball (other )?plans\b", low):
        return "all"
    if re.search(r"\bnothing\b|\bnone\b|\bno dependenc", low):
        return []
    return None


def prose_files(text, roots, by_name):
    body = re.sub(r"^## Depends on.*?(?=^## |\Z)", "", text.split("---", 2)[-1] if text.startswith("---") else text,
                  flags=re.M | re.S)
    found = []
    for m in re.finditer(r"`([\w./@-]+/[\w.@-]+\.[A-Za-z][A-Za-z0-9]{0,4})`", body):
        p = m.group(1).lstrip("./")
        # only paths this repository has (a first segment present at its root): a Quarto 1 source path or a
        # crate-relative fragment is a reference, not a file the plan edits
        if p.split("/")[0] in roots and p not in found:
            found.append(p)
    # a bare file name (`format.rs`) counts when exactly one file in the repository has that name
    for m in re.finditer(r"`([\w.@-]+\.[A-Za-z][A-Za-z0-9]{0,4})`", body):
        paths = by_name.get(m.group(1), [])
        if len(paths) == 1 and paths[0] not in found:
            found.append(paths[0])
    return found


def cmd_intake(args):
    ref = args.ref or CFG["integration"]
    names = md_files(ref)
    texts = read_blobs(ref, names)
    rx = re.compile(CFG["file_regex"])
    id_by_file = {}
    for n in names:
        m = rx.match(os.path.basename(n))
        if m:
            id_by_file[os.path.basename(n)] = norm_id(m.group(1))
    problems, notes, writes = [], [], {}
    roots = set(git("ls-tree", "--name-only", ref, cwd=toplevel()).split())
    by_name = {}
    for f in git("ls-tree", "-r", "--name-only", ref, cwd=toplevel()).splitlines():
        if not f.startswith(rel_path("")):
            by_name.setdefault(os.path.basename(f), []).append(f)
    known = {}
    for n in names:
        base = os.path.basename(n)
        fm = parse_front(texts[n])
        pid = str(fm["id"]) if fm.get("id") else id_by_file.get(base)
        if not pid:
            notes.append("not a plan (no id, name does not match plan_file_regex): %s" % base)
            continue
        if pid in known:
            problems.append("duplicate id %s: %s and %s" % (pid, known[pid], base))
        known[pid] = base
    for n in names:
        base = os.path.basename(n)
        pid = next((p for p, b in known.items() if b == base), None)
        if not pid:
            continue
        text = texts[n]
        fm = parse_front(text)
        new = text
        if not fm.get("id"):
            new = set_front(new, "id", pid)
        pd = prose_deps(text, id_by_file)
        have = fm.get("depends-on", fm.get("depends_on", None))
        if have is None or have == "":
            if pd is None:
                problems.append("%s: no `depends-on` front matter and no parsable `## Depends on` section" % pid)
            elif pd == "ambiguous":
                problems.append("%s: the `## Depends on` section mixes links with explanation; read it and set "
                                "`depends-on` by hand" % pid)
            else:
                new = set_front(new, "depends-on", pd)
                have = pd
        else:
            hv = sorted(have, key=natural) if isinstance(have, list) else have
            if pd not in (None, "ambiguous") and ((pd == "all") != (hv == "all") or (isinstance(pd, list) and isinstance(hv, list)
                                                                        and sorted(pd, key=natural) != hv)):
                notes.append("%s: front matter depends-on %s differs from the prose section %s" % (pid, hv, pd))
        if "files" not in fm:
            pf = prose_files(text, roots, by_name)
            if pf:
                new = set_front(new, "files", pf)
            else:
                notes.append("%s: no file paths found for `files`" % pid)
        items = len(re.findall(r"^\s*- \[[ xX]\]", text, re.M))
        if items > CFG["max_items"]:
            notes.append("%s: %d checklist items (> %d): consider splitting the plan" % (pid, items, CFG["max_items"]))
        if new != text:
            writes[n] = new
    # graph checks on what the plans will say after --apply
    graph = {}
    for n in names:
        base = os.path.basename(n)
        pid = next((p for p, b in known.items() if b == base), None)
        if pid:
            fm = parse_front(writes.get(n, texts[n]))
            graph[pid] = fm.get("depends-on", fm.get("depends_on", []))
    for pid, ds in graph.items():
        if isinstance(ds, list):
            for d in ds:
                if d not in graph:
                    problems.append("%s depends on unknown plan %s" % (pid, d))
    try:
        levels({p: ([d for d in ds if d in graph] if isinstance(ds, list) else [x for x in graph if x != p and graph[x] != "all"])
                for p, ds in graph.items()})
    except Fail as e:
        problems.append(str(e))
    for p in problems:
        print("PROBLEM:", p)
    for n in notes:
        print("note:", n)
    print("%d plans, %d file(s) %s, %d problems" % (len(known), len(writes), "written" if args.apply else "would change",
                                                      len(problems)))
    if args.apply:
        top = toplevel()
        for n, new in writes.items():
            with open(os.path.join(top, n), "w") as f:
                f.write(new)
    return 1 if problems else 0


def observed_files(st, pid):
    """The files outside the epic directory that a plan's own commits changed. A plan's commits are the ones
    that touch its plan file (the protocol updates the checklist in each); a commit that also touches another
    plan file or epic.toml is an epic-wide edit, not the plan's work, and is skipped."""
    path = st.plans[pid]["path"]
    k = st.kind(pid)
    if k == "done":
        rng = [st.ref]
    elif k in ("in-progress", "orphaned"):
        rng = ["%s..%s%s" % (st.ref, CFG["prefix"], pid)]
    else:
        return None
    epic_rel = rel_path("")
    others = {v["path"] for q, v in st.plans.items() if q != pid} | {rel_path("epic.toml")}
    found = set()
    for sha in git("log", "--format=%H", *rng, "--", path).split():
        names = set(git("show", "--name-only", "--format=", sha).split())
        if names & others:
            continue
        found |= {n for n in names if not n.startswith(epic_rel.rstrip("/") + "/") and n != path}
    return found


def cmd_observed(args):
    st = State(args.ref)
    ignore = lambda f: os.path.basename(f) in CFG["chain_ignore"] or f in CFG["chain_ignore"]
    under, total, thin = 0, 0, []
    for pid in sorted(st.plans, key=natural):
        seen = observed_files(st, pid)
        if seen is None:
            continue
        total += 1
        declared = set(st.plans[pid]["files"])
        missing = sorted(f for f in seen - declared if not ignore(f))
        unused = sorted(declared - seen)
        if not declared:
            thin.append(pid)
        if missing:
            under += 1
        print("%-5s changed %d file(s); undeclared: %s; declared but untouched: %s" % (
            pid, len(seen), ", ".join(missing[:6]) + (" ..." if len(missing) > 6 else "") if missing else "none",
            ", ".join(unused[:4]) + (" ..." if len(unused) > 4 else "") if unused else "none"))
    print("%d started plan(s); %d changed files they did not declare (%d declared nothing)" % (total, under, len(thin)))
    if under:
        print("Add the undeclared files to those plans' `files:` so `chains` sees them for the plans still to run.")
    return 0


def reachable(preds):
    """{p: set of all transitive predecessors}."""
    memo = {}

    def R(k):
        if k not in memo:
            memo[k] = set()
            for d in preds.get(k, ()):
                memo[k] |= {d} | R(d)
        return memo[k]

    for k in preds:
        R(k)
    return memo


def cmd_chains(args):
    st = State(args.ref)
    anc = reachable({k: {d for d in v if d in st.plans} for k, v in st.deps.items()})
    by_file = {}
    for pid, v in st.plans.items():
        for f in v["files"]:
            if os.path.basename(f) not in CFG["chain_ignore"] and f not in CFG["chain_ignore"]:
                by_file.setdefault(f, []).append(pid)
    cands = {}
    for f, ids in by_file.items():
        ids = st.order(ids)
        # a plan that the dependencies already order against every other editor of the file needs no chain
        members = [a for a in ids if any(a != b and a not in anc[b] and b not in anc[a] for b in ids)]
        if len(members) > 1:
            cands.setdefault(tuple(members), []).append(f)
    existing = {tuple(v) for v in st.chains.values()}
    if not cands:
        print("no hot-file overlap between plans that the dependencies do not already order")
        return 0
    print("# Proposed [chains]: plans that name the same file and no dependency orders them.")
    print("# Review each: a chain makes the later plan wait for the earlier one to be DONE.")
    used = set()
    for ids, files in sorted(cands.items(), key=lambda kv: natural(kv[0][0])):
        name = re.sub(r"[^\w-]", "-", os.path.basename(files[0]))
        while name in used:
            name += "-"
        used.add(name)
        tag = "  # already configured" if ids in existing else ""
        print('# files: %s' % ", ".join(files[:4]) + (" ..." if len(files) > 4 else ""))
        print('%s = [%s]%s' % ('"%s"' % name if not re.fullmatch(r"[\w-]+", name) else name,
                               ", ".join('"%s"' % i for i in ids), tag))
    return 0


def simulate(st, n, only_pending=True):
    """List-schedule the unfinished plans on n workers. Returns (start, finish, worker, makespan)."""
    preds = {p: {q for q in qs if q in st.plans and q not in st.done} for p, qs in st.preds().items()}
    pending = {p for p in st.plans if p not in st.done}
    tail = st.tail()
    start, finish, wk = {}, {}, {}
    free_at = [0] * n
    last_on = [set() for _ in range(n)]
    t = 0
    while len(start) < len(pending):
        ready = sorted([p for p in pending if p not in start and all(q in finish and finish[q] <= t for q in preds[p])],
                       key=lambda p: (-tail[p], st.lvl[p], natural(p)))
        for p in ready:
            free = [w for w in range(n) if free_at[w] <= t]
            if not free:
                break
            aff = [w for w in free if preds[p] & last_on[w]]
            w = (aff or free)[0]
            start[p], finish[p], wk[p] = t, t + st.plans[p]["size"], w
            free_at[w] = finish[p]
            last_on[w] = {p}
        nxt = [x for x in list(finish.values()) + free_at if x > t]
        if len(start) < len(pending) and not nxt:
            raise Fail("cannot schedule: a dependency cycle or an unsatisfiable chain")
        if len(start) == len(pending):
            break
        t = min(nxt)
    return start, finish, wk, max(finish.values(), default=0)


def cmd_schedule(args):
    st = State(args.ref)
    n = args.workers or len(CFG["workers"])
    if n < 1:
        raise Fail("no workers: pass --workers N or list [[workers]] in epic.toml")
    pending = [p for p in st.plans if p not in st.done]
    work = sum(st.plans[p]["size"] for p in pending)
    tail = st.tail()
    cp = max([tail[p] for p in pending], default=0)
    start, finish, wk, span = simulate(st, n)
    # the critical path itself
    preds = st.preds()
    path, cur = [], next((p for p in pending if tail[p] == cp), None)
    succ = {}
    for p, qs in preds.items():
        for q in qs:
            succ.setdefault(q, set()).add(p)
    first = [p for p in pending if tail[p] == cp and not (preds[p] & set(pending))]
    cur = first[0] if first else cur
    while cur:
        path.append(cur)
        nxts = [s for s in succ.get(cur, ()) if s in tail and tail[s] == tail[cur] - st.plans[cur]["size"]]
        cur = sorted(nxts, key=natural)[0] if nxts else None
    print("%d plans left (%d units of work), %d worker(s)" % (len(pending), work, n))
    print("critical path: %d units: %s" % (cp, " -> ".join(path)))
    print("lower bound %d; simulated finish %d; utilization %d%%"
          % (max(cp, math.ceil(work / n)), span, round(100 * work / (n * span)) if span else 100))
    for extra in (n + 1, n + 2):
        s2 = simulate(st, extra)[3]
        print("with %d workers: finish %d%s" % (extra, s2, " (no gain)" if s2 >= span else ""))
    # idle windows
    events = sorted({0, span} | set(start.values()) | set(finish.values()))
    idle = []
    for a, b in zip(events, events[1:]):
        running = [p for p in pending if start[p] <= a < finish[p]]
        if len(running) < n:
            idle.append((a, b, running))
    if idle:
        print("bottleneck windows (fewer plans runnable than workers):")
        for a, b, running in idle:
            print("  t=%d..%d: %d of %d busy (%s)" % (a, b, len(running), n, ", ".join(sorted(running, key=natural)) or "none"))
    else:
        print("no idle windows: every worker is busy throughout")
    return 0


# ---- checks, status, next, gate -----------------------------------------------

def cmd_check(args):
    st = State(args.ref)
    problems = []
    for pid, v in st.plans.items():
        for d in v["deps"]:
            if d not in st.plans:
                problems.append("%s depends on unknown plan %s" % (pid, d))
    ids = [v["id"] for v in st.plans.values()]
    if len(set(ids)) != len(ids):
        problems.append("duplicate plan ids")
    edges = st.preds()
    for name, seq in st.chains.items():
        for p in seq:
            if p not in st.plans:
                problems.append("chain %s names unknown plan %s" % (name, p))
    color = {}

    def visit(k, path):
        if color.get(k) == 2:
            return
        if color.get(k) == 1:
            problems.append("cycle: " + " -> ".join(path + [k]))
            return
        color[k] = 1
        for d in sorted(edges.get(k, ()), key=natural):
            if d in st.plans:
                visit(d, path + [k])
        color[k] = 2

    for k in st.plans:
        visit(k, [])
    for p in problems:
        print("PROBLEM:", p)
    print("%d plans, %d chains, %d problems" % (len(st.plans), len(st.chains), len(problems)))
    return 1 if problems else 0


def cmd_status(args):
    st = State(args.ref)
    for pid in sorted(st.plans, key=natural):
        k = st.kind(pid)
        extra = ""
        if k == "in-progress":
            extra = " (in %s)" % os.path.basename(st.checked_out[CFG["prefix"] + pid])
        elif k == "blocked":
            d, c = st.blockers(pid)
            extra = " waiting on %s" % ", ".join(d + [x + "(hot file)" for x in c if x not in d])
        print("%-5s level %-2d %-11s%s" % (pid, st.lvl[pid], k, extra))
    return 0


def cmd_next(args):
    st = State(args.ref)
    cur = current_branch()
    if cur.startswith(CFG["prefix"]):
        pid = cur[len(CFG["prefix"]):]
        print("RESUME %s (the current branch %s is an unfinished plan)" % (pid, cur))
        return 0
    orphans = st.order([p for p in st.claimed if p in st.plans and st.kind(p) == "orphaned"])
    if orphans:
        print("RESUME %s (orphaned branch %s%s: its agent ended; continue it)" % (orphans[0], CFG["prefix"], orphans[0]))
        return 0
    ready = st.order([p for p in st.plans if st.kind(p) == "ready"])
    if ready:
        print("CLAIM %s (level %d)" % (ready[0], st.lvl[ready[0]]))
        return 0
    waiting = sorted([p for p in st.plans if st.kind(p) == "in-progress"], key=natural)
    if all(st.kind(p) == "done" for p in st.plans):
        print("NONE every plan is done")
    else:
        print("NONE nothing is ready; in progress elsewhere: %s" % (", ".join(waiting) or "nothing"))
    return 2


def cmd_gate(args):
    st = State(args.ref)
    pid = args.id
    if not pid:
        b = current_branch()
        pid = b[len(CFG["prefix"]):] if b.startswith(CFG["prefix"]) else None
    if not pid or pid not in st.plans:
        raise Fail("name a plan (or run from its plan branch)")
    v = st.plans[pid]
    print("GATE for plan %s (run each; capture long runs to a log):" % pid)
    for c in CFG["gate_plan"] + v["gate"]:
        print("  " + c)
    if not CFG["gate_plan"] and not v["gate"]:
        print("  (none configured: see [gates] in epic.toml and `gate:` in the plan)")
    if v["group"] and CFG["gate_block"]:
        others = [p for p, w in st.plans.items() if w["group"] == v["group"] and p != pid]
        if all(p in st.done for p in others):
            print("GROUP BOUNDARY: plan %s is the last of group %s to land; also run:" % (pid, v["group"]))
            for c in CFG["gate_block"]:
                print("  " + c)
    return 0


# ---- claim and land -------------------------------------------------------------

def cmd_claim(args):
    st = State(args.ref)
    pid = args.id
    if pid not in st.plans:
        raise Fail("unknown plan %s" % pid)
    top = toplevel()
    if not clean(top):
        raise Fail("this worktree has uncommitted changes; commit or discard them first")
    cur, pre = current_branch(), CFG["prefix"]
    if cur.startswith(pre) and cur != pre + pid:
        raise Fail("you are on the unfinished plan branch %s; resume it or land it first" % cur)
    br = pre + pid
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
    p = subprocess.run(["git", "branch", br, CFG["integration"]], capture_output=True, text=True, cwd=top)
    if p.returncode != 0:
        raise Fail("could not create %s (someone claimed it first?): %s" % (br, p.stderr.strip()), 3)
    git("switch", br, cwd=top)
    print("CLAIMED %s on %s at %s" % (pid, br, git("rev-parse", "--short", "HEAD", cwd=top).strip()))
    return 0


def lock_path():
    return os.path.join(common_dir(), "epic-lanes-%s-land.lock" % CFG["name"])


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
    """Take the land lock, waiting up to LOCK_WAIT_SECONDS; reclaim a lease that expired or whose holder died."""
    lp = lock_path()
    deadline = time.time() + LOCK_WAIT_SECONDS
    while True:
        try:
            os.mkdir(lp)
        except FileExistsError:
            if lease_expired(lp):
                stale = "%s.stale.%d" % (lp, os.getpid())
                try:  # atomic: only one reclaimer wins the rename
                    os.rename(lp, stale)
                except OSError:
                    continue
                shutil.rmtree(stale, ignore_errors=True)
                continue
            if time.time() >= deadline:
                h = read_holder()
                raise Fail("the land lock is held by %s (%d s old) and stayed held for %d s; run `land` again"
                           % (h[0] if h else "an unknown holder", time.time() - h[1] if h else -1,
                              LOCK_WAIT_SECONDS), 3)
            time.sleep(0.2)
            continue
        with open(os.path.join(lp, "holder"), "w") as f:
            f.write("%s\n%f\n%d\n" % (branch, time.time(), os.getpid()))
        return


# ---- what could an incoming change affect? -----------------------------------------

def crate_graph(top):
    """({crate dir: name}, {name: set of crates it depends on}) from `cargo metadata`; None on failure."""
    p = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline"],
                       capture_output=True, text=True, cwd=top)
    if p.returncode != 0:
        return None
    try:
        pk = json.loads(p.stdout)["packages"]
    except (ValueError, KeyError):
        return None
    dirs = {}
    for x in pk:
        d = os.path.relpath(os.path.dirname(x["manifest_path"]), top).replace(os.sep, "/")
        dirs[d] = x["name"]
    names = set(dirs.values())
    return dirs, {x["name"]: {d["name"] for d in x["dependencies"] if d["name"] in names} for x in pk}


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


def _under(path, prefix):
    return path == prefix.rstrip("/") or path.startswith(prefix if prefix.endswith("/") else prefix + "/")


def groups_of(paths, graph, cfg=None):
    """Map paths to group names. Ignored paths (the epic directory, [classify] ignore) drop out.
    A path in no configured group, and in no crate when graph = "cargo", is `other`: unknown, so it
    always counts as affecting (fail closed)."""
    cfg = cfg or CFG["classify"]
    ignore = [rel_path("").rstrip("/")] if epic_rel() != "." else []
    ignore += cfg["ignore"]
    cands = [(pre, name) for name, pres in cfg["groups"].items() for pre in pres]
    if graph is not None:
        cands += [(d, "crate:" + n) for d, n in graph[0].items()]
    out = set()
    for p in paths:
        if any(_under(p, pre) for pre in ignore):
            continue
        hits = [(len(pre), name) for pre, name in cands if _under(p, pre)]
        out.add(max(hits)[1] if hits else "other")
    return out


def overlap(mine, incoming, graph, cfg=None):
    """The incoming groups that could invalidate a gate that passed on `mine` (sorted names)."""
    cfg = cfg or CFG["classify"]
    if not incoming:
        return []
    if "other" in incoming or "other" in mine:
        return sorted(incoming)
    related = set()
    if graph is not None:
        related = {"crate:" + n for n in closure({g[6:] for g in mine if g.startswith("crate:")}, graph[1])}
    hit = {g for g in incoming if g in mine or g in related}
    for a, b in cfg["couples"]:                       # a coupling works in both directions
        for x, y in ((a, b), (b, a)):
            if any(fnmatch.fnmatchcase(g, x) for g in mine):
                hit |= {g for g in incoming if fnmatch.fnmatchcase(g, y)}
    return sorted(hit)


def notice_for(mine_paths):
    """The rebase notices whose paths the plan touched (a rebase changes the plan's commit hashes)."""
    out = []
    for n in CFG["notices"]:
        if any(any(_under(p, pre) for pre in n["paths"]) and not any(_under(p, ex) for ex in n["except"])
               for p in mine_paths):
            out.append(n["message"])
    return out


def rebase_in_progress(top):
    gd = git("rev-parse", "--git-dir", cwd=top).strip()
    gd = gd if os.path.isabs(gd) else os.path.join(top, gd)
    return os.path.isdir(os.path.join(gd, "rebase-merge")) or os.path.isdir(os.path.join(gd, "rebase-apply"))


def view_files():
    base = CFG["views_dir"]
    d = rel_path("") if base in (".", "") else rel_path(base)
    d = d.rstrip("/")
    return [(d + "/" if d else "") + CFG["dag_name"], (d + "/" if d else "") + CFG["status_name"]]


def unview(top, mb):
    """Put the view files back to their merge-base content so the rebase cannot conflict on them."""
    changed = False
    for f in view_files():
        if git("diff", "--name-only", mb, "HEAD", "--", f, cwd=top).strip():
            changed = True
            if git_ok("cat-file", "-e", "%s:%s" % (mb, f), cwd=top):
                git("checkout", mb, "--", f, cwd=top)
            else:
                git("rm", "-qf", "--", f, cwd=top)
    if changed:
        git("commit", "--amend", "--no-edit", "-q", cwd=top)


def subtree_dir(commit, top):
    """The `git-subtree-dir` trailer of a `git subtree` squash commit, or ""."""
    m = re.search(r"^git-subtree-dir: (.+?)\s*$", git("log", "-1", "--format=%B", commit, cwd=top), re.M)
    return m.group(1) if m else ""


def rebase_plan(top, integ):
    """Rebase the plan branch onto `integ`. Returns (CompletedProcess, the subtree dirs the branch merged).

    A plain rebase, with or without --rebase-merges, replays a subtree merge without its prefix: files land at
    the repository root, often with exit 0. So a branch with merges gets an explicit todo list that picks the
    ordinary commits and merges each subtree again under its prefix. Other merges are refused."""
    if git_ok("merge-base", "--is-ancestor", integ, "HEAD", cwd=top):
        return subprocess.CompletedProcess([], 0, "", ""), []
    base = git("merge-base", integ, "HEAD", cwd=top).strip()
    if not git("rev-list", "--merges", "%s..HEAD" % base, cwd=top).strip():
        return subprocess.run(["git", "rebase", integ], capture_output=True, text=True, cwd=top), []
    todo, dirs = [], []
    for line in git("rev-list", "--reverse", "--first-parent", "--parents", "%s..HEAD" % base, cwd=top).splitlines():
        commit, *parents = line.split()
        if len(parents) < 2:
            todo.append("pick " + commit)
            continue
        d = subtree_dir(parents[1], top) if len(parents) == 2 else ""
        if not d:
            raise Fail("%s is a merge that is not a subtree merge; a rebase would drop its conflict resolution, so "
                       "linearize it first" % commit[:9])
        dirs.append(d)
        subject = shlex.quote(git("log", "-1", "--format=%s", commit, cwd=top).strip())
        if len(git("rev-list", "--parents", "-n1", parents[1], cwd=top).split()) > 1:   # a pull
            how = "git merge --no-ff -X %s -m %s" % (shlex.quote("subtree=" + d), subject)
        else:                                                                          # the first add
            how = "git subtree add --prefix=%s -m %s" % (shlex.quote(d), subject)
        todo.append("exec %s %s" % (how, parents[1]))
    path = os.path.join(top, git("rev-parse", "--git-path", "epic-lanes-todo", cwd=top).strip())
    with open(path, "w", newline="\n") as f:
        f.write("\n".join(todo) + "\n")
    env = dict(os.environ, GIT_SEQUENCE_EDITOR="cp " + shlex.quote(path.replace(os.sep, "/")))
    p = subprocess.run(["git", "-c", "rebase.updateRefs=false", "-c", "rebase.autoStash=false",
                        "-c", "rebase.missingCommitsCheck=ignore", "rebase", "-i", "--onto", integ, base],
                       capture_output=True, text=True, cwd=top, env=env)
    return p, sorted(set(dirs))


def pulled_twice(top, base, integ, dirs):
    """A note when the incoming commits changed a subtree this plan also pulled, else ""."""
    both = [d for d in dirs if git("diff", "--name-only", base, integ, "--", d, cwd=top).strip()]
    if not both:
        return ""
    return ("Both this plan and the incoming commits changed %s: the merged tree matches neither pull, so pull a "
            "source tip that holds both, then rerun the gate." % ", ".join(both))


CONFLICT = ("rebase conflict. Resolve it, commit if the conflict was in a subtree merge (`git status` says), "
            "`git rebase --continue`, rerun the gate")


def cmd_rebase(args):
    top = toplevel()
    br = current_branch()
    if rebase_in_progress(top):
        raise Fail("a rebase is in progress: resolve it, then `git rebase --continue`", 4)
    if not br.startswith(CFG["prefix"]):
        raise Fail("not on a plan branch (%s)" % (br or "detached HEAD"))
    if not clean(top):
        raise Fail("uncommitted changes: commit them first")
    integ = CFG["integration"]
    base = git("merge-base", integ, "HEAD", cwd=top).strip()
    p, dirs = rebase_plan(top, integ)
    if p.returncode != 0:
        raise Fail("%s.\n%s" % (CONFLICT, (p.stdout + p.stderr).strip()[-600:]), 5)
    note = pulled_twice(top, base, integ, dirs)
    if note:
        print("REBASED %s onto %s. %s" % (br, integ, note))
        return 6
    print("REBASED %s onto %s" % (br, integ))
    return 0


def refresh_views(top, what):
    """Redraw the views from HEAD; fold them into the last commit."""
    st = State("HEAD")
    write_views(st, os.path.join(top, os.path.dirname(view_files()[0]) or "."), note="as of the landing of %s" % what)
    files = [f for f in view_files() if os.path.exists(os.path.join(top, f))]   # dag.svg is missing if `dot` never ran
    git("add", "--", *files, cwd=top)
    if git("diff", "--cached", "--name-only", cwd=top).strip():
        git("commit", "--amend", "--no-edit", "-q", cwd=top)
        return True
    return False


def park_branch(top):
    """`parking/<name>` for a worktree directory named workspace-N (clean-workspace's convention), else None."""
    name = os.path.basename(top.rstrip("/"))
    return "parking/" + name if re.fullmatch(r"workspace-\d+", name) else None


def cmd_land(args):
    top = toplevel()
    br = current_branch()
    if args.abort:
        if rebase_in_progress(top):
            git("rebase", "--abort", cwd=top)
        print("ABORTED the land of %s" % br)
        return 0
    pre, integ = CFG["prefix"], CFG["integration"]
    if rebase_in_progress(top):
        raise Fail("a rebase is in progress: resolve it, `git rebase --continue`, rerun the gate, then run land again", 4)
    if not br.startswith(pre):
        raise Fail("not on a plan branch (%s)" % (br or "detached HEAD"))
    pid = br[len(pre):]
    if not clean(top):
        raise Fail("uncommitted changes: commit them first")
    here = read_plans("HEAD")
    if pid not in here or here[pid]["status"] != "done":
        raise Fail("the plan file does not say `status: done` on this branch; reconcile the checklist, "
                   "set the status and commit before landing")
    iw = integration_worktree()
    if not clean(iw):
        raise Fail("the integration worktree %s has uncommitted changes; do not edit there" % iw)
    acquire_lock(br)
    try:
        mb = git("merge-base", integ, "HEAD", cwd=top).strip()
        unview(top, mb)
        mb = git("merge-base", integ, "HEAD", cwd=top).strip()
        incoming = git("log", "--oneline", "%s..%s" % (mb, integ), cwd=top).splitlines()
        note = ""
        if incoming:
            mine_paths = git("diff", "--name-only", "%s..HEAD" % mb, cwd=top).splitlines()
            their_paths = git("diff", "--name-only", "%s..%s" % (mb, integ), cwd=top).splitlines()
            graph = crate_graph(top) if CFG["classify"]["graph"] == "cargo" else None
            if CFG["classify"]["graph"] == "cargo" and graph is None:
                print("note: `cargo metadata` failed, so crate paths count as unknown (every incoming commit "
                      "affects the gate)", file=sys.stderr)
            hit = overlap(groups_of(mine_paths, graph), groups_of(their_paths, graph), graph)
            notices = notice_for(mine_paths)
            p, dirs = rebase_plan(top, integ)
            if p.returncode != 0:
                raise Fail("%s, then run `land` again; or `land --abort`. The lock is released.\n%s"
                           % (CONFLICT, (p.stdout + p.stderr).strip()[-600:]), 5)
            twice = pulled_twice(top, mb, integ, dirs)
            tip = git("rev-parse", "--short", integ, cwd=top).strip()
            listing = "\n  " + "\n  ".join(incoming[:20])
            head = "REBASED %s onto %s: %d integration commits came in:%s" % (pid, tip, len(incoming), listing)
            if twice:
                print(head)
                print("RETRY: %s Then run `land` again. Nothing is locked." % twice)
                return 6
            if hit:
                print(head)
                print("RETRY: the incoming commits touch %s, which this plan's gate may cover. Rerun the gate "
                      "(`gate` lists it) for them and their dependents, then run `land` again. Nothing is locked."
                      % ", ".join(hit))
                return 6
            if notices:
                print(head)
                print("RETRY: the incoming commits cannot affect the gate, but the rebase changed this plan's "
                      "commit hashes. %s Commit the fix, then run `land` again. No gate rerun is needed."
                      % " ".join(notices))
                return 6
            note = " (%d independent integration commits came in; the gate is still valid)" % len(incoming)
        try:  # the views are a convenience: never let them fail a landing
            note += "; views redrawn into the last commit" if refresh_views(top, "plan %s" % pid) else "; views unchanged"
        except Exception as e:  # noqa: BLE001
            print("note: could not redraw the views (%s)" % e, file=sys.stderr)
        p = subprocess.run(["git", "merge", "--ff-only", br], capture_output=True, text=True, cwd=iw)
        if p.returncode != 0:
            raise Fail("could not fast-forward %s (it moved outside `land`?): %s" % (integ, (p.stderr or p.stdout).strip()))
        sha = git("rev-parse", "--short", integ, cwd=top).strip()
        park = park_branch(top)
        if park:   # park on a branch, so tools that refuse a detached HEAD can still reclaim this worktree
            git("switch", "-C", park, "--no-track", integ, cwd=top)
        else:      # fallback: the directory is not named workspace-N
            git("switch", "--detach", integ, cwd=top)
        git("branch", "-d", br, cwd=top)
    finally:
        release_lock()
    print("LANDED %s at %s%s; this worktree is now %s at the integration tip"
          % (pid, sha, note, ("parked on " + park) if park else "detached"))
    return 0


def cmd_land_note(args):
    """Land a `note/` branch that changes only the epic directory: evidence and checklist follow-ups, no gate."""
    top, br, integ = toplevel(), current_branch(), CFG["integration"]
    if not br.startswith("note/"):
        raise Fail("not on a note/ branch (%s)" % (br or "detached HEAD"))
    if not clean(top):
        raise Fail("uncommitted changes: commit them first")
    iw = integration_worktree()
    if not clean(iw):
        raise Fail("the integration worktree %s has uncommitted changes; do not edit there" % iw)
    acquire_lock(br)
    try:
        mb = git("merge-base", integ, "HEAD", cwd=top).strip()
        root = epic_rel().rstrip("/") + "/"
        outside = [f for f in git("diff", "--name-only", "%s..HEAD" % mb, cwd=top).splitlines() if not f.startswith(root)]
        if outside:
            raise Fail("land-note takes only files under %s; these need a plan: %s" % (root, ", ".join(outside)))
        unview(top, mb)
        p = subprocess.run(["git", "rebase", "-q", integ], capture_output=True, text=True, cwd=top)
        if p.returncode != 0:
            raise Fail("%s, then run `land-note` again. The lock is released.\n%s"
                       % (CONFLICT, (p.stdout + p.stderr).strip()[-600:]), 5)
        refresh_views(top, "a note")
        p = subprocess.run(["git", "merge", "--ff-only", br], capture_output=True, text=True, cwd=iw)
        if p.returncode != 0:
            raise Fail("could not fast-forward %s: %s" % (integ, (p.stderr or p.stdout).strip()))
        sha = git("rev-parse", "--short", integ, cwd=top).strip()
        park = park_branch(top)
        if park:
            git("switch", "-C", park, "--no-track", integ, cwd=top)
        else:
            git("switch", "--detach", integ, cwd=top)
        git("branch", "-d", br, cwd=top)
    finally:
        release_lock()
    print("LANDED note at %s" % sha)
    return 0


# ---- views ------------------------------------------------------------------------

def short_ws(name):
    m = re.search(r"(\d+)$", name)
    return ("w" + m.group(1)) if m else name[:4]


def dot_quote(x):
    """A DOT string literal. Only quotes are escaped, so `\\n` in a label stays a DOT line break."""
    return '"%s"' % str(x).replace('"', '\\"')


def closeout_sources(st, limit=3):
    """The plans a closeout plan is drawn as waiting on: the final plans, those that no other non-closeout plan
    depends on. Every plan reaches a final plan, so their edges stand for `depends-on: all`, and the picture
    needs one to three arrows instead of one per plan. With more than `limit` final plans, the deepest
    (highest dependency level) are drawn, so the dropped ones sit earlier in the chain."""
    real = [p for p in st.plans if not st.plans[p]["closeout"]]
    depended = {d for p in real for d in st.deps[p]}
    final = [p for p in real if p not in depended]
    deepest = sorted(final, key=lambda p: (-st.lvl[p], natural(p)))[:limit]
    return sorted(deepest, key=natural)


def chain_edges(st):
    """The hot-file waits worth drawing: each plan to the next one in its chain (earlier ones follow by transitivity),
    skipping a pair that `depends-on` already orders, since the solid edges show that wait."""
    def reaches(a, b):   # does b depend, directly or not, on a?
        seen, todo = set(), [b]
        while todo:
            x = todo.pop()
            for d in st.deps.get(x, ()):
                if d == a:
                    return True
                if d not in seen:
                    seen.add(d)
                    todo.append(d)
        return False
    pairs = set()
    for seq in st.chains.values():
        known = [p for p in seq if p in st.plans]
        pairs.update(zip(known, known[1:]))
    return sorted((a, b) for a, b in pairs if not reaches(a, b))


def dag_dot(st, note=""):
    """The plan DAG as Graphviz DOT: left to right, columns are dependency depth, fill is state.
    A closeout plan (`depends-on: all`) does not draw its edge from every plan:
    it draws a dashed edge from each of the few final plans (`closeout_sources`), which stand for the rest.
    A hot-file chain wait that no dependency implies is a dotted red edge (`chain_edges`) with constraint=false:
    it never changes a node's column, even when both plans share one (a flat edge), but it may reorder nodes within a column."""
    kinds = {pid: st.kind(pid) for pid in st.plans}
    counts = {k: sum(1 for x in kinds.values() if x == k) for k in KINDS}
    busy = counts["in-progress"] + counts["orphaned"]
    esc = lambda t: str(t).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    cells = "".join('<TD BGCOLOR="%s" BORDER="1" CELLPADDING="3">%s (%d)</TD>' % (STATE_FILL[k], k, counts[k]) for k in KINDS)
    summary = "%d of %d plans done; %d ready, %d in progress, %d worker(s)%s" % (
        counts["done"], len(st.plans), counts["ready"], busy, len(CFG["workers"]), "; " + note if note else "")
    out = ["digraph plans {",
           "  rankdir=LR; nodesep=0.12; ranksep=0.5; fontname=\"Helvetica\"; labelloc=t; labeljust=l;",
           "  label=<<TABLE BORDER=\"0\" CELLSPACING=\"4\"><TR>"
           "<TD ALIGN=\"LEFT\" COLSPAN=\"5\"><B>%s: plan DAG</B></TD></TR><TR>%s</TR>"
           "<TR><TD ALIGN=\"LEFT\" COLSPAN=\"5\">%s</TD></TR></TABLE>>;" % (esc(CFG["name"]), cells, esc(summary)),
           "  node [shape=box, style=\"filled,rounded\", fontname=\"Helvetica\", fontsize=11, penwidth=1, color=\"#555555\", margin=\"0.06,0.03\"];",
           "  edge [color=\"#999999\", penwidth=0.6, arrowsize=0.5];"]
    for pid in sorted(st.plans, key=natural):
        label = pid
        if kinds[pid] in ("in-progress", "orphaned"):
            w = st.checked_out.get(CFG["prefix"] + pid)
            label += "\\n" + (short_ws(os.path.basename(w)) if w else "orphan")
        out.append("  %s [label=%s, fillcolor=%s];" % (
            dot_quote(pid), dot_quote(label), dot_quote(STATE_FILL[kinds[pid]])))
    for pid in sorted(st.deps, key=natural):
        if st.plans[pid]["closeout"]:
            continue
        for d in sorted(st.deps[pid], key=natural):
            if d in st.plans:
                out.append("  %s -> %s;" % (dot_quote(d), dot_quote(pid)))
    for a, b in chain_edges(st):
        out.append("  %s -> %s [style=dotted, color=\"#c0504d\", constraint=false, arrowsize=0.5, penwidth=0.9];"
                   % (dot_quote(a), dot_quote(b)))
    for pid in sorted(st.deps, key=natural):
        if st.plans[pid]["closeout"]:
            for d in closeout_sources(st):
                out.append("  %s -> %s [style=dashed];" % (dot_quote(d), dot_quote(pid)))
    out.append("}")
    return "\n".join(out) + "\n"


def dag_svg(st, note=""):
    """Render the DAG with Graphviz `dot` (which must be on PATH). The version comment is dropped so that
    the committed file does not change when only the Graphviz version does."""
    try:
        p = subprocess.run(["dot", "-Tsvg"], input=dag_dot(st, note), capture_output=True, text=True)
    except FileNotFoundError:
        raise Fail("Graphviz `dot` is not on PATH (needed to draw %s; brew install graphviz)" % CFG["dag_name"])
    if p.returncode != 0:
        raise Fail("dot failed: %s" % p.stderr.strip())
    return re.sub(r"<!-- Generated by graphviz[^>]*-->\n", "", p.stdout)


def status_md(st, note=""):
    counts = {k: sum(1 for p in st.plans if st.kind(p) == k) for k in KINDS}
    L = ["---", "title: '%s: status'" % CFG["name"],
         "description: 'Generated by epic-lanes: plan states, dependency graph and what is ready.'", "---", "",
         "Generated by `epic-lanes.py views` and committed by `land`; do not edit%s." % (" (" + note + ")" if note else ""),
         "", "%d of %d plans done: %s." % (counts["done"], len(st.plans),
                                            ", ".join("%d %s" % (counts[k], k) for k in KINDS[1:])), "",
         "![](%s)" % CFG["dag_name"], "", "| Plan | Title | Level | State | Waiting on |", "|---|---|---|---|---|"]
    for pid in sorted(st.plans, key=natural):
        k = st.kind(pid)
        wait = ""
        if k == "blocked":
            d, c = st.blockers(pid)
            wait = ", ".join(d + [x + " (hot file)" for x in c if x not in d])
        elif k == "in-progress":
            wait = "in " + os.path.basename(st.checked_out[CFG["prefix"] + pid])
        title = st.plans[pid]["title"].replace("|", "\\|").replace("$", "\\$")
        L.append("| %s | %s | %d | %s | %s |" % (pid, title, st.lvl[pid], k, wait))
    pending = [(p, a) for p in sorted(st.plans, key=natural) for a in st.plans[p]["owner_actions"]]
    L += ["", "## Owner actions pending", ""]
    if pending:
        L += ["| Plan | Action |", "|---|---|"]
        L += ["| %s | %s |" % (p, a.replace("|", "\\|").replace("$", "\\$")) for p, a in pending]
    else:
        L.append("None.")
    L += ["", "```text", "# graph (plan -> plans it unblocks)"]
    succ = {}
    for p, ds in st.deps.items():
        if not st.plans[p]["closeout"]:
            for d in ds:
                succ.setdefault(d, []).append(p)
    for p in sorted(succ, key=natural):
        L.append("%s -> %s" % (p, ", ".join(sorted(succ[p], key=natural))))
    L.append("```")
    return "\n".join(L) + "\n"


def write_views(st, outdir, note=""):
    """Write the status page and the dag drawing (CFG names). A missing or failing `dot` leaves the drawing as it was and returns False
    (the views are a convenience: they never fail a landing)."""
    os.makedirs(outdir, exist_ok=True)
    texts = [(CFG["status_name"], status_md(st, note))]
    ok = True
    try:
        texts.append((CFG["dag_name"], dag_svg(st, note)))
    except Fail as e:
        ok = False
        print("note: %s not redrawn: %s" % (CFG["dag_name"], e), file=sys.stderr)
    for name, text in texts:
        tmp = os.path.join(outdir, name + ".tmp%d" % os.getpid())
        with open(tmp, "w") as f:
            f.write(text)
        os.replace(tmp, os.path.join(outdir, name))
    return ok


def cmd_views(args):
    out = args.out or os.path.join(toplevel(), os.path.dirname(view_files()[0]) or ".")
    if not write_views(State(args.ref), out):
        print("WROTE %s in %s (%s was not drawn)" % (CFG["status_name"], out, CFG["dag_name"]))
        return 1
    print("WROTE %s and %s in %s" % (CFG["dag_name"], CFG["status_name"], out))
    return 0


# ---- prompts, protocol, doctor ------------------------------------------------------

def epic_title():
    """The epic's name in prose: `title` from epic.toml, else the name with hyphens and underscores as spaces."""
    return CFG["title"] or re.sub(r"[-_]+", " ", CFG["name"])


def prompt_for(lane, ws):
    """The paste-ready prompt for one worker, broken into short lines by hand. The protocol is named by
    file, directory and worktree so that no line has to hold one long path."""
    iw = integration_worktree()
    proto = rel_path(CFG["protocol"])
    pdir, pfile = os.path.split(proto)
    return "\n".join([
        "You are lane %s of the %s epic." % (lane, epic_title()),
        "Your worktree is %s." % workspace_path(ws),
        "",
        "A new session starts in the main repository,",
        "so first `cd` to your worktree and work only there.",
        "",
        "Read %s in the directory" % pfile,
        pdir or ".",
        "of the worktree %s" % iw,
        "and run one plan exactly as it says.",
        "",
        "Run unattended. Stop only for a serious design problem",
        "or an implementation blocker.",
        "End with the console handoff.",
    ])


def cmd_prompts(args):
    if not CFG["workers"]:
        raise Fail("no [[workers]] in epic.toml")
    for ws in CFG["workers"]:
        lane = CFG["lanes_by_ws"][ws]
        print("--- lane %s (%s) ---" % (lane, ws))
        print(prompt_for(lane, ws))
        print()
    print(textwrap.fill("If a previous agent's handoff names something for the next agent, paste it after the "
                        "prompt.", width=88))
    return 0


def cmd_protocol(args):
    tpl = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "templates", "worker-protocol.template.md")
    if not os.path.exists(tpl):
        tpl = os.path.join(EPIC_DIR, "worker-protocol.template.md")
    if not os.path.exists(tpl):
        raise Fail("worker-protocol.template.md is not next to this copy of the script. Run `protocol` from the skill's "
                   "own copy: python3 -I ~/.claude/skills/epic-lanes/scripts/epic-lanes.py --dir %s protocol" % EPIC_DIR)
    out = os.path.join(EPIC_DIR, CFG["protocol"])
    if os.path.exists(out) and not args.force:
        raise Fail("%s exists; pass --force to overwrite" % out)
    iw = integration_worktree()
    helper = os.path.join(iw, script_rel())
    workers = "\n".join("| Lane %s | `%s` (%s) |" % (CFG["lanes_by_ws"][w], w, workspace_path(w)) for w in CFG["workers"])
    sub = {
        "name": CFG["name"], "integration_branch": CFG["integration"], "integration_ws": CFG["integration_ws"],
        "integration_path": iw, "prefix": CFG["prefix"], "helper": helper, "epic_dir": epic_rel(),
        "epic_dir_abs": os.path.join(iw, epic_rel()),
        "dag_name": CFG["dag_name"], "status_name": CFG["status_name"],
        "workers_table": workers or "| (none) | |", "branch_example": CFG["prefix"] + "3.2",
        "gate_lines": "\n".join("- `%s`" % c for c in CFG["gate_plan"]) or "- (none configured)",
        "group_gate_lines": "\n".join("- `%s`" % c for c in CFG["gate_block"]) or "- (none configured)",
        "lane_prompt": prompt_for("A", CFG["workers"][0]) if CFG["workers"] else "",
    }
    with open(tpl) as f:
        text = f.read()
    for k, v in sub.items():
        text = text.replace("{{%s}}" % k, v)
    left = re.findall(r"\{\{(\w+)\}\}", text)
    if left:
        raise Fail("unfilled placeholders in the template: %s" % ", ".join(sorted(set(left))))
    with open(out, "w") as f:
        f.write(text)
    print("WROTE %s (add the project's own rules at the marker)" % out)
    return 0


def cmd_doctor(args):
    problems = []
    try:
        iw = integration_worktree()
        if os.path.basename(iw) != CFG["integration_ws"]:
            problems.append("the integration branch is checked out in %s, not %s" % (iw, CFG["integration_ws"]))
        elif not clean(iw):
            problems.append("the integration worktree %s has uncommitted changes" % iw)
    except Fail as e:
        problems.append(str(e))
    if not git_ok("cat-file", "-e", "%s:%s" % (CFG["integration"], script_rel()), cwd=toplevel(EPIC_DIR)):
        problems.append("the helper %s is not on %s: install it (and commit it) before starting workers"
                        % (script_rel(), CFG["integration"]))
    by_name = {os.path.basename(w["path"]): w for w in worktrees()}
    for ws in CFG["workers"]:
        w = by_name.get(ws)
        if not w:
            problems.append("worker worktree %s does not exist (git worktree add)" % ws)
            continue
        if not clean(w["path"]):
            problems.append("%s has uncommitted changes to tracked files" % ws)
        if not w.get("branch"):
            problems.append("%s is on a detached HEAD: park it (git switch -C parking/%s --no-track %s)"
                            % (ws, ws, CFG["integration"]))
        elif w["branch"].startswith(CFG["prefix"]):
            problems.append("%s is on a plan branch (%s): finish or park it" % (ws, w["branch"]))
        if w.get("branch") == CFG["integration"]:
            problems.append("%s has the integration branch checked out" % ws)
    if shutil.which("dot") is None:
        problems.append("Graphviz `dot` is not on PATH: %s cannot be drawn (brew install graphviz)" % CFG["dag_name"])
    for p in problems:
        print("PROBLEM:", p)
    c = CFG["classify"]
    if not c["groups"] and not c["graph"]:
        print("NOTE: no [classify] groups or graph in epic.toml, so every path outside the epic directory counts as "
              "affecting: each landing that follows another one will exit 6 and need a gate rerun")
    print("%d worker(s), %d problems" % (len(CFG["workers"]), len(problems)))
    return 1 if problems else 0


# ---- main -----------------------------------------------------------------------------

def main(argv=None):
    global EPIC_DIR
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--dir", help="the epic directory holding epic.toml (default: this script's directory)")
    ap.add_argument("--ref", default=None, help="read plans at this ref (default: the integration branch)")
    ap.add_argument("--version", action="version", version=VERSION)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for n in ("check", "status", "next", "chains", "observed", "prompts", "doctor"):
        sub.add_parser(n)
    it = sub.add_parser("intake")
    it.add_argument("--apply", action="store_true")
    sc = sub.add_parser("schedule")
    sc.add_argument("--workers", type=int)
    pr = sub.add_parser("protocol")
    pr.add_argument("--force", action="store_true")
    g = sub.add_parser("gate")
    g.add_argument("id", nargs="?")
    v = sub.add_parser("views")
    v.add_argument("--out")
    c = sub.add_parser("claim")
    c.add_argument("id")
    c.add_argument("--resume", action="store_true")
    sub.add_parser("rebase")
    la = sub.add_parser("land")
    la.add_argument("--abort", action="store_true")
    sub.add_parser("land-note")
    args = ap.parse_args(argv)
    if args.dir:
        EPIC_DIR = os.path.abspath(args.dir)
    try:
        load_config()
        return {"check": cmd_check, "status": cmd_status, "next": cmd_next, "claim": cmd_claim, "rebase": cmd_rebase, "land": cmd_land, "land-note": cmd_land_note,
                "views": cmd_views, "intake": cmd_intake, "chains": cmd_chains, "observed": cmd_observed, "schedule": cmd_schedule,
                "protocol": cmd_protocol, "prompts": cmd_prompts, "doctor": cmd_doctor,
                "gate": cmd_gate}[args.cmd](args)
    except Fail as e:
        print("ERROR: %s" % e, file=sys.stderr)
        return e.code


if __name__ == "__main__":
    sys.exit(main())
