"""The shared Lua must not name anything only one host has.

Quarto 1 runs these trees with no profile, so a reference to a host's module,
flag or function either fails there or silently switches a filter off.
"""

import re
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TREES = ("filters", "formats", "pandoc")
# quarto 2's shim, its probe, and its private flags and globals
HOST_ONLY = re.compile(r"quarto2[-_]shim|quarto_pandoc_shim|\bq2_\w+|\bquarto2_\w+")


def host_only_references(root):
    found = []
    for tree in TREES:
        for path in sorted((root / tree).rglob("*.lua")):
            for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                if HOST_ONLY.search(line):
                    found.append(f"{path.relative_to(root).as_posix()}:{number}: {line.strip()}")
    return found


class HostOnlyNames(unittest.TestCase):
    def test_the_committed_trees_name_nothing_host_only(self):
        self.assertEqual(host_only_references(ROOT), [])

    def test_a_host_only_reference_is_found(self):
        with tempfile.TemporaryDirectory() as tmp:
            filters = Path(tmp) / "filters"
            filters.mkdir()
            (filters / "main.lua").write_text(
                'import("./quarto2-shim.lua")\nflags = { "q2_lua_shortcodes_disabled" }\n',
                encoding="utf-8")
            self.assertEqual(len(host_only_references(Path(tmp))), 2)
