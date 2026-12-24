"""Tests for scripts/gen-host-lock and scripts/check-host-contract (CONTRACT.md).

Each case runs the real scripts on a scratch copy of the repository's trees
with one thing broken. Lua runs through `pandoc lua`.
"""

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CONTRACT = "filters/modules/profile_contract.lua"
LOCK = "filters/modules/profile_contract.lock"
LOCK_MESSAGE = ("host schema changed without a lock edit; "
                "run scripts/gen-host-lock and commit the lock file")

Q1_MAIN = "\n".join(
    f"local quarto_{name}_filters = {{}}"
    for name in ["init", "normalize", "pre", "post", "finalize", "layout", "crossref"]) + "\n"


def git(cwd, *args):
    subprocess.run(["git", "-C", str(cwd), "-c", "user.name=a", "-c", "user.email=a@example.com",
                    "-c", "commit.gpgsign=false", *args], check=True, capture_output=True)


class Scratch(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "repo"
        for tree in ["filters", "pandoc", "formats", "scripts"]:
            shutil.copytree(ROOT / tree, self.root / tree,
                            ignore=shutil.ignore_patterns("__pycache__"))
        for name in ["CONTRACT.md", "PINS.toml"]:
            shutil.copy(ROOT / name, self.root / name)
        self.q1 = Path(tmp.name) / "q1"
        self.make_q1(Q1_MAIN)

    def make_q1(self, main):
        shutil.rmtree(self.q1, ignore_errors=True)
        f = self.q1 / "src/resources/filters/main.lua"
        f.parent.mkdir(parents=True)
        f.write_text(main)
        git(self.q1, "init", "-q")
        git(self.q1, "add", "-A")
        git(self.q1, "commit", "-qm", "seed")

    def run_script(self, name, *args):
        return subprocess.run([sys.executable, "-I", str(self.root / "scripts" / name), *args],
                              capture_output=True, text=True)

    def check(self):
        return self.run_script("check-host-contract", "--q1", str(self.q1), "--q1-ref", "HEAD")

    def edit(self, path, old, new):
        f = self.root / path
        text = f.read_text()
        self.assertIn(old, text)
        f.write_text(text.replace(old, new, 1))

    def assertRed(self, message):
        r = self.check()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn(message, r.stdout)

    def assertGreen(self):
        r = self.check()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


class Committed(Scratch):
    def test_the_repository_passes(self):
        self.assertGreen()


class Lock(Scratch):
    def test_a_schema_edit_without_a_lock_edit(self):
        self.edit(CONTRACT, "api_version = 1,", "api_version = 1, -- edited")
        self.assertRed(LOCK_MESSAGE)
        self.assertEqual(self.run_script("gen-host-lock").returncode, 0)
        self.assertGreen()

    def test_a_hand_edit_of_the_param_table(self):
        self.edit(CONTRACT, 'key = "enable-crossref"', 'key = "enable-crossreg"')
        self.assertRed(LOCK_MESSAGE)
        self.assertRed("param table is stale")
        self.assertEqual(self.run_script("gen-host-lock").returncode, 0)
        self.assertGreen()

    def test_a_new_param_read_changes_the_table(self):
        with open(self.root / "filters/common/url.lua", "a") as f:
            f.write('\nlocal _ = param("a-new-key", 3)\n')
        self.assertRed("param table is stale")
        self.assertEqual(self.run_script("gen-host-lock").returncode, 0)
        self.assertIn('{ key = "a-new-key", default = "3" }', (self.root / CONTRACT).read_text())
        self.assertGreen()

    def test_line_endings_do_not_change_the_hash(self):
        f = self.root / CONTRACT
        f.write_bytes(f.read_bytes().replace(b"\n", b"\r\n"))
        self.assertGreen()


class Document(Scratch):
    def test_a_schema_name_missing_from_the_document(self):
        self.edit("CONTRACT.md", "`inline_css`", "`inline-css`")
        self.assertRed("CONTRACT.md does not name the service 'inline_css'")

    def test_a_documented_name_missing_from_the_schema(self):
        self.edit("CONTRACT.md", "| `assembly` |", "| `assembly` |\n| `wibble` |")
        self.assertRed("CONTRACT.md lists the profile key 'wibble'")


class Internals(Scratch):
    def test_a_renamed_global(self):
        self.edit("filters/crossref/format.lua", "function refPrefix(", "function referencePrefix(")
        self.assertRed("refPrefix")

    def test_a_changed_arity(self):
        self.edit("filters/crossref/equations.lua", "function renderEquation(eq, label, alt, order)",
                  "function renderEquation(eq, label, order)")
        self.assertRed("renderEquation takes 3 parameters, the contract says 4")

    def test_a_removed_name(self):
        self.edit("filters/mainstateinit.lua", "using_theorems = false", "usingTheorems = false")
        self.assertRed("crossref.using_theorems")


class Accessor(Scratch):
    def test_a_name_that_is_not_in_the_schema(self):
        self.edit("filters/normalize/astpipeline.lua", 'service("inline_css")', 'service("inline")')
        self.assertRed('_quarto.host.service("inline")')

    def test_a_name_that_is_not_a_literal(self):
        self.edit("filters/normalize/astpipeline.lua", 'service("inline_css")', "service(name)")
        self.assertRed("_quarto.host.service(name)")


class Markers(Scratch):
    """quarto-cli deletes everything from the first import marker to the last."""

    def test_a_second_pair(self):
        with open(self.root / "filters/main.lua", "a") as f:
            f.write("-- [import]\n-- [/import]\n")
        self.assertRed("filters/main.lua")

    def test_a_marker_in_a_comment(self):
        with open(self.root / "filters/modules/host.lua", "a") as f:
            f.write("-- see the -- [import] block\n")
        self.assertRed("filters/modules/host.lua")

    def test_imports_without_a_pair(self):
        self.edit("filters/crossref/crossref.lua", "-- [/import]", "-- end of imports")
        self.assertRed("filters/crossref/crossref.lua")


class ConstructionOrder(Scratch):
    def test_two_swapped_definitions(self):
        lines = Q1_MAIN.split("\n")
        lines[1], lines[2] = lines[2], lines[1]
        self.make_q1("\n".join(lines))
        self.assertRed("construction_order")


if __name__ == "__main__":
    unittest.main()
