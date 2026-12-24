"""Tests for the stale-blob guard, the key scanner and the identity comparison."""

import base64
import importlib.machinery
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]


def load(name):
    loader = importlib.machinery.SourceFileLoader(name.replace("-", "_"), str(SCRIPTS / name))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def blob(keys):
    return base64.b64encode(json.dumps({k: 1 for k in keys}).encode()).decode()


class Tree:
    """A scratch root with one Lua file, four blobs and an allowlist."""

    def __init__(self, lua, keys=("a",), allow=""):
        self.dir = tempfile.TemporaryDirectory()
        self.root = Path(self.dir.name)
        (self.root / "filters").mkdir()
        (self.root / "filters/x.lua").write_text(lua)
        self.blobs = self.root / "blobs"
        self.blobs.mkdir()
        for fmt in ("typst", "html", "docx", "latex"):
            (self.blobs / f"q1-params-{fmt}.b64").write_text(blob(keys))
        self.allow = self.root / "allow.txt"
        self.allow.write_text(allow)

    def check(self):
        return load("check-param-keys").check(self.root, self.blobs, self.allow)[0]


class GuardTest(unittest.TestCase):
    def test_a_new_read_with_no_blob_value_is_red_and_names_the_recapture(self):
        t = Tree('local x = param("a")\nlocal y = param("new-key", false)\n')
        failures = t.check()
        self.assertEqual(len(failures), 4)
        self.assertIn('param("new-key")', failures[0])
        self.assertIn("scripts/capture-q1-params typst --q1-root", failures[0])

    def test_allowlisting_the_key_makes_it_green(self):
        t = Tree('local y = param("new-key")\n', allow="new-key\t*\tunset in a one-line document\n")
        self.assertEqual(t.check(), [])

    def test_an_allowlist_row_for_one_format_covers_only_that_format(self):
        t = Tree('local y = param("new-key")\n', allow="new-key\ttypst\tonly typst\n")
        self.assertEqual(len(t.check()), 3)

    def test_removing_a_key_from_a_blob_is_red(self):
        t = Tree('local x = param("a")\n')
        (t.blobs / "q1-params-docx.b64").write_text(blob(["other"]))
        failures = t.check()
        self.assertEqual(len(failures), 1)
        self.assertIn("docx", failures[0])

    def test_a_blob_key_read_nowhere_is_allowed(self):
        t = Tree('local x = param("a")\n', keys=("a", "unread"))
        self.assertEqual(t.check(), [])

    def test_an_allowlist_row_needs_a_reason(self):
        t = Tree('local x = param("a")\n', allow="a\t*\t\n")
        with self.assertRaises(SystemExit):
            t.check()

    def test_a_glob_key_is_present_when_a_blob_key_matches(self):
        t = Tree('local x = param("crossref-" .. kind .. "-title")\n', keys=("crossref-fig-title",))
        self.assertEqual(t.check(), [])
        t = Tree('local x = param("crossref-" .. kind .. "-title")\n', keys=("other",))
        self.assertEqual(len(t.check()), 4)


class ScanTest(unittest.TestCase):
    def scan(self, lua):
        tree = Tree(lua)
        return load("scan-param-keys").scan(tree.root)

    def test_literal_and_constant_reads(self):
        keys, bad = self.scan('local kFoo = "foo-bar"\nlocal a = param(kFoo, true)\n'
                              'local b = param(_quarto.modules.constants.kFoo)\nlocal c = param(\'baz\')\n')
        self.assertEqual(set(keys), {"foo-bar", "baz"})
        self.assertEqual(bad, {})

    def test_an_alias_of_a_constant_resolves(self):
        keys, _ = self.scan('local kFoo = "foo"\nlocal kBar = require("modules/constants").kFoo\nlocal a = param(kBar)\n')
        self.assertEqual(set(keys), {"foo"})

    def test_a_function_parameter_resolves_through_its_callers(self):
        keys, bad = self.scan('local kA = "a-key"\nfunction read(meta, which)\n  return param(which, {})\nend\nread(m, kA)\nread(m, "b-key")\n')
        self.assertEqual(set(keys), {"a-key", "b-key"})
        self.assertEqual(bad, {})

    def test_a_local_with_a_concatenation_becomes_a_glob(self):
        keys, _ = self.scan('local k = prefix .. "-align"\nlocal a = param(k, 1)\n')
        self.assertEqual(set(keys), {"*-align"})

    def test_the_definition_and_comments_are_not_reads(self):
        keys, _ = self.scan('function param(name, default)\nend\n-- param("commented")\n')
        self.assertEqual(keys, {})

    def test_an_unresolvable_argument_is_reported(self):
        _, bad = self.scan("local a = param(some.call())\n")
        self.assertEqual(list(bad), ["some.call()"])

    def test_the_committed_tree_resolves_every_read(self):
        keys, bad = load("scan-param-keys").scan(SCRIPTS.parent)
        self.assertEqual(bad, {})
        self.assertIn("brand-mode", keys)

    def test_the_committed_tree_and_blobs_pass_the_guard(self):
        failures, _ = load("check-param-keys").check(
            SCRIPTS.parent, SCRIPTS / "ci", SCRIPTS / "ci/q1-params-allowlist.txt")
        self.assertEqual(failures, [])


def entry(name, **kw):
    return dict({"name": name, "display_name": name, "kind": "entry", "traverser": "walk",
                 "flags": [], "plural": False}, **kw)


class CompareTest(unittest.TestCase):
    def setUp(self):
        self.ident = load("check-identity")
        self.q1 = [entry("a"), entry("pre-citation-title"), entry("b", plural=True), entry("post-ast", kind="marker")]

    def test_equal_lists_pass(self):
        self.assertIsNone(self.ident.compare("typst", self.q1, json.loads(json.dumps(self.q1))))

    def test_entries_are_compared_by_the_emitted_name(self):
        # the dump's `name` is the registry key, unique where Quarto 1's names repeat
        repo = json.loads(json.dumps(self.q1))
        repo[1].update(name="pre-citation-title unroll")
        self.assertIsNone(self.ident.compare("typst", self.q1, repo))

    def test_the_repo_side_blob_points_at_the_quarto_1_checkout(self):
        text = json.dumps({"shortcodes": ["/scrubbed/q1/src/resources/extensions/x.lua"]})
        raw = base64.b64encode(text.encode()).decode()
        out = base64.b64decode(self.ident.localize_blob(raw, Path("/q1root"))).decode()
        self.assertEqual(json.loads(out)["shortcodes"], ["/q1root/src/resources/extensions/x.lua"])

    def test_a_missing_entry_names_it_and_the_next_step(self):
        repo = [e for e in self.q1 if e["name"] != "pre-citation-title"]
        msg = self.ident.compare("typst", self.q1, repo)
        self.assertIn("entry 'pre-citation-title' is in Q1's list but absent from the seamed loader's dump", msg)
        self.assertIn("rewrite it with make", msg)

    def test_an_extra_entry_fails(self):
        self.assertIn("'extra'", self.ident.compare("typst", self.q1, self.q1 + [entry("extra")]))

    def test_a_flag_traverser_or_plural_difference_fails(self):
        for change in ({"flags": ["needs_pandoc3"]}, {"traverser": "jog"}, {"plural": True}):
            repo = [dict(e) for e in self.q1]
            repo[0].update(change)
            self.assertIn("element 0 ('a') differs", self.ident.compare("typst", self.q1, repo))

    def test_a_reorder_fails(self):
        repo = [self.q1[1], self.q1[0]] + self.q1[2:]
        self.assertIn("element 0", self.ident.compare("typst", self.q1, repo))


if __name__ == "__main__":
    unittest.main()
