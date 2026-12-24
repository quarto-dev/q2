"""A synthetic quarto-cli checkout and the history seeded from it.

The seed is built by running git-filter-repo the way the real seed was built
(see README.md), so the tests exercise the real rewrite rules. Requires the
pinned git-filter-repo on PATH.
"""

import os
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / "scripts" / "check-history"
SPLIT = ROOT / "scripts" / "split-trees"
RULES = ROOT / "scripts" / "replace-message.txt"

Q1_PATHS = [
    "src/resources/filters",
    "src/resources/pandoc/datadir",
    "src/resources/formats/typst/pandoc/quarto",
    "src/resources/formats/pdf/pandoc",
    "src/resources/formats/beamer/pandoc",
    "tests/unit-lua",
]
TREES = [p.removeprefix("src/resources/") for p in Q1_PATHS]

AUTHOR = "author@example.com"

CALLBACK = """msg = commit.message
if not msg.endswith(b"\\n"): msg += b"\\n"
commit.message = msg + b"\\nQuarto-CLI-Commit: quarto-dev/quarto-cli@" + commit.original_id + b"\\n"
"""

ENV = dict(
    os.environ,
    GIT_CONFIG_GLOBAL=os.devnull,
    GIT_CONFIG_NOSYSTEM="1",
    GIT_AUTHOR_NAME="Author",
    GIT_AUTHOR_EMAIL=AUTHOR,
    GIT_COMMITTER_NAME="Author",
    GIT_COMMITTER_EMAIL=AUTHOR,
)


def git(cwd, *args, env=None, input=None):
    r = subprocess.run(
        ["git", "-C", str(cwd), *args],
        env=dict(ENV, **(env or {})),
        input=input,
        capture_output=True,
        text=True,
    )
    if r.returncode != 0:
        raise AssertionError(f"git {' '.join(args)} failed: {r.stderr}")
    return r.stdout.strip()


def write(repo, path, content):
    f = Path(repo) / path
    f.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(content, str):
        content = content.encode()
    f.write_bytes(content)


def commit(repo, message, files=None):
    for path, content in (files or {}).items():
        write(repo, path, content)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "--allow-empty", "-F", "-", input=message)
    return git(repo, "rev-parse", "HEAD")


def make_q1(where):
    """A Q1 stand-in: a root, a side branch, a merge, and an unrelated commit."""
    q1 = Path(where) / "q1"
    q1.mkdir()
    git(q1, "init", "-q", "-b", "main")
    commit(q1, "Start the filters (#1)\n", {f"{p}/a.lua": "a\n" for p in Q1_PATHS})
    git(q1, "switch", "-q", "-c", "side")
    commit(q1, "Fix bad argument #1 to 'concat', fixes #2 by @someone\n",
           {f"{p}/b.lua": "b\n" for p in Q1_PATHS})
    git(q1, "switch", "-q", "main")
    commit(q1, "See owner/repo#3 and https://github.com/owner/repo/pull/4\n",
           {f"{p}/c.lua": "c\n" for p in Q1_PATHS})
    git(q1, "merge", "-q", "--no-ff", "-m", "Merge pull request #5 from side", "side")
    commit(q1, "Unrelated (#6)\n", {"src/other.ts": "x\n"})
    commit(q1, "Last change\n\nCo-authored-by: A <a@example.com>\n",
           {f"{p}/a.lua": "a2\n" for p in Q1_PATHS})
    return q1


def make_seed(where, q1):
    """Seed a repo from q1 with the real filter-repo command; tag q1/base."""
    base = git(q1, "rev-parse", "HEAD")
    work = Path(where) / "seed"
    git(where, "clone", "-q", "--no-local", "--no-tags", str(q1), str(work))
    git(work, "switch", "-q", "-C", "base", base)
    for ref in git(work, "for-each-ref", "--format=%(refname)").splitlines():
        if ref != "refs/heads/base":
            git(work, "update-ref", "-d", ref)
    args = ["filter-repo", "--force", "--refs", "base"]
    for p in Q1_PATHS:
        args += ["--path", p]
    args += ["--path-rename", "src/resources/:", "--replace-message", str(RULES),
             "--commit-callback", CALLBACK]
    git(work, *args)
    git(work, "tag", "q1/base", "base")
    return work


def make_config(where):
    cfg = Path(where) / "config"
    cfg.mkdir()
    (cfg / "emails.txt").write_text(f"{AUTHOR}\n")
    (cfg / "allow-at.txt").write_text("# none\nallowed\n")
    return cfg


def copy(src, where, name):
    dst = Path(where) / name
    shutil.copytree(src, dst, symlinks=True)
    return dst
