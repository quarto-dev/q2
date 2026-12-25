"""What the repository's scripts share: the six trees, git, the message rules."""

import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# In the order of scripts/split-trees.
TREES = [
    "filters",
    "pandoc/datadir",
    "formats/typst/pandoc/quarto",
    "formats/pdf/pandoc",
    "formats/beamer/pandoc",
    "tests/unit-lua",
]


def q1_path(tree):
    """Where quarto-cli keeps a tree."""
    return tree if tree.startswith("tests/") else f"src/resources/{tree}"


Q1_PATHS = [q1_path(t) for t in TREES]

COMMIT_KEY = "Quarto-CLI-Commit:"
IMPORT_TO_KEY = "Quarto-CLI-Import-To:"
TRAILER_VALUE = re.compile(r" quarto-dev/quarto-cli@([0-9a-f]{40})")


class GitError(RuntimeError):
    pass


def git(cwd, *args, input=None, ok=(0,), env=None, raw=False):
    r = subprocess.run(
        ["git", "-C", str(cwd), "-c", "core.quotePath=false", *args],
        input=input, capture_output=True, env=dict(os.environ, **(env or {})))
    if r.returncode not in ok:
        raise GitError(f"git {' '.join(args)} failed: {r.stderr.decode('utf-8', 'replace')}")
    return r.stdout if raw else r.stdout.decode("utf-8", "replace").strip()


def status(cwd, *args):
    return subprocess.run(["git", "-C", str(cwd), *args], capture_output=True).returncode


def is_ancestor(repo, a, b):
    return status(repo, "merge-base", "--is-ancestor", a, b) == 0


def trailers(message, key):
    """The quarto-cli ids of every `key` trailer line; None for a malformed one."""
    found = []
    for line in message.split("\n"):
        if line.startswith(key):
            m = TRAILER_VALUE.fullmatch(line[len(key):])
            found.append(m[1] if m else None)
    return found


def rewrite_message(message, rules=ROOT / "scripts" / "replace-message.txt"):
    """Apply replace-message.txt to bytes, as git-filter-repo did to the seed."""
    for line in Path(rules).read_bytes().splitlines():
        if line.startswith(b"regex:"):
            pattern, replacement = line[len(b"regex:"):].rsplit(b"==>", 1)
            message = re.sub(pattern, replacement, message)
    return message


def pins_commit(text):
    m = re.search(r'^commit\s*=\s*"([0-9a-f]{40})"', text, re.M)
    return m[1] if m else None


def selected_commits(q1, old, new):
    """The quarto-cli commits an import of old..new applies, in order."""
    return git(q1, "rev-list", "--reverse", "--topo-order", "--no-merges",
               f"{old}..{new}", "--", *Q1_PATHS).split()


def host_keys(repo, rev, paths):
    """The `param()` keys and `import()` targets the Lua under `paths` reads."""
    found = set()
    patterns = {"param": r"""(?<![\w.:])param\(\s*["']([^"']+)["']""",
                "import": r"""(?m)^\s*import\(\s*["']([^"']+)["']"""}
    names = git(repo, "ls-tree", "-r", "--name-only", rev, "--", *paths).split("\n")
    names = [n for n in names if n.endswith(".lua") and not n.startswith("tests/")]
    batch = "".join(f"{rev}:{n}\n" for n in names).encode()
    out = git(repo, "cat-file", "--batch", input=batch, raw=True)
    pos = 0
    for _ in names:
        end = out.index(b"\n", pos)
        size = int(out[pos:end].split()[2])
        text = out[end + 1:end + 1 + size].decode("utf-8", "replace")
        pos = end + size + 2
        for kind, pattern in patterns.items():
            found.update(f"{kind} {m}" for m in re.findall(pattern, text))
    return found


def key_diff(before, after):
    return ([f"+ {k}" for k in sorted(after - before)]
            + [f"- {k}" for k in sorted(before - after)])
