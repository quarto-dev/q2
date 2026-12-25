"""A toy quarto-cli plus the repository seeded from it, for the import tests."""

from fixture import Q1_PATHS, commit, git, make_q1, make_seed, write

PINS = """schema = 1

[quarto-cli]
commit   = "{commit}"   # all quarto-cli changes up to here are imported
describe = "{describe}"
[pandoc]
targets = ["3.13"]
"""


def make_pair(where):
    """quarto-cli tagged v1.0.0, and a repo seeded from it with a pin."""
    q1 = make_q1(where)
    commit(q1, "Add the pandoc pin\n",
           {"configuration": "export DENO=v1\nexport PANDOC=3.13\n",
            "src/resources/filters/main.lua":
                'import("./a.lua")\nlocal x = param("alpha", 1)\n'})
    # As in quarto-cli, the pinned release is past the last commit on the trees.
    commit(q1, "Release notes\n", {"news/changelog.md": "1.0\n"})
    git(q1, "tag", "v1.0.0")
    repo = make_seed(where, q1)
    git(repo, "switch", "-q", "-c", "main")
    base = git(q1, "rev-parse", "HEAD")
    commit(repo, "Add the pins\n",
           {"PINS.toml": PINS.format(commit=base, describe="v1.0.0"),
            "README.md": "readme\n"})
    return q1, repo


def q1_commit(q1, message, path, content):
    return commit(q1, message, {f"src/resources/{path}": content})


def pins_commit(repo):
    text = git(repo, "show", "HEAD:PINS.toml")
    return text.split('commit   = "')[1].split('"')[0]
