"""Tests for the Quarto 1 harness scripts that need no Quarto 1 checkout."""

import base64
import importlib.machinery
import importlib.util
import json
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]


def load(name):
    loader = importlib.machinery.SourceFileLoader(name.replace("-", "_"), str(SCRIPTS / name))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class ScrubTest(unittest.TestCase):
    def test_scrub_replaces_roots_and_temp_paths(self):
        cap = load("capture-q1-params")
        value = {"a": ["/Users/me/q1/src/x.lua", "/var/folders/ab/T/s/f.json", 3, "relative/path", "/images"],
                 "b": {"c": "C:\\Users\\me\\t.json"}}
        out = cap.scrub(value, [("/Users/me/q1", "/scrubbed/q1")])
        self.assertEqual(out["a"][0], "/scrubbed/q1/src/x.lua")
        self.assertEqual(out["a"][1], "/scrubbed/f.json")
        self.assertEqual(out["a"][2:], [3, "relative/path", "/images"])
        self.assertEqual(out["b"]["c"], "/scrubbed/t.json")

    def test_replacement_names_contain_no_forbidden_path(self):
        cap = load("capture-q1-params")
        out = json.dumps(cap.scrub({"k": "/Users/me/x"}, [("/Users/me", "/scrubbed/user")]))
        for bad in cap.FORBIDDEN:
            self.assertNotIn(bad, out)

    def test_committed_blobs_hold_no_machine_path(self):
        cap = load("capture-q1-params")
        blobs = sorted((SCRIPTS / "ci").glob("q1-params-*.b64"))
        for blob in blobs:
            text = base64.b64decode(blob.read_text()).decode()
            json.loads(text)
            for bad in cap.FORBIDDEN:
                self.assertNotIn(bad, text, f"{blob.name} contains {bad}")


class DifferentialTest(unittest.TestCase):
    def test_allowlist_rows_need_three_fields(self):
        diff = load("q1-differential")
        import tempfile
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f:
            f.write("# comment\nfixture.qmd\tout.tex\n")
        with self.assertRaises(SystemExit):
            diff.read_allowlist(f.name)

    def test_committed_allowlist_holds_only_the_ruled_changes(self):
        # a row is a declared change to Quarto 1's output; adding one needs a ruling
        diff = load("q1-differential")
        rows = diff.read_allowlist(SCRIPTS / "q1-differential-allowlist.txt")
        self.assertEqual(sorted(Path(r[0]).name for r in rows), [
            "all-docx.qmd",
            "all-docx.qmd",
            "book",
            "book",
            "callouts.qmd",
            "extension",
            "extension",
            "mixed.qmd",
            "mixed.qmd",
            "row11-margin-citation.qmd",
            "row16-margin-table.qmd",
            "row17-implicit-figure-alt.qmd",
            "row18-callout-lang.qmd",
            "row19-table-foot-bodyhead.qmd",
            "shortcodes-fold.qmd",
        ])

    def test_status_lines_ignore_lua_source_line_numbers(self):
        # an added line in a filter moves the location a warning reports
        diff = load("q1-differential")
        before = b"WARNING (/r/filters/customnodes/floatreftarget.lua:1254) PowerPoint output"
        after = before.replace(b":1254)", b":1278)")
        self.assertEqual(diff.normalize_status(before), diff.normalize_status(after))
        self.assertNotEqual(diff.normalize_status(before),
                            diff.normalize_status(after.replace(b"PowerPoint", b"Word")))
        # rendered output keeps its numbers
        self.assertEqual(diff.normalize("a.tex", after), after)

    def test_fixture_lines_default_their_formats(self):
        diff = load("q1-differential")
        fixtures = diff.read_fixtures(SCRIPTS / "q1-differential-fixtures.txt")
        self.assertTrue(fixtures)
        self.assertTrue(all(fmts for _, fmts in fixtures))
        formats = {f for _, fmts in fixtures for f in fmts}
        self.assertTrue({"latex", "beamer", "typst"} <= formats)

    def test_every_repo_fixture_exists(self):
        diff = load("q1-differential")
        for rel, _ in diff.read_fixtures(SCRIPTS / "q1-differential-fixtures.txt"):
            if rel.startswith("scripts/"):
                # a directory is a project fixture
                self.assertTrue((SCRIPTS.parent / rel).exists(), rel)

    def test_normalizers_collapse_random_names(self):
        diff = load("q1-differential")
        a = diff.normalize("x", b"see quarto-session0123456789abcdef/ and urn:uuid:2151111c-04e5-464c-860b-9bae6cc9fefc")
        b = diff.normalize("x", b"see quarto-sessionfedcba9876543210/ and urn:uuid:1f443585-cd96-48d5-9e44-fc79353f1dab")
        self.assertEqual(a, b)


class DumperTest(unittest.TestCase):
    def test_dumper_refuses_a_filters_tree_without_the_anchor(self):
        import tempfile
        dump = load("q1-dump-default-list")
        with tempfile.TemporaryDirectory() as t:
            t = Path(t)
            (t / "filters").mkdir()
            (t / "filters/main.lua").write_text("print('no anchor here')\n")
            (t / "pandoc/datadir").mkdir(parents=True)
            blob = t / "b.b64"
            blob.write_text(base64.b64encode(b"{}").decode())
            with self.assertRaises(SystemExit) as cm:
                dump.dump(t, blob, t / "out.json")
            self.assertIn("anchor", str(cm.exception))


if __name__ == "__main__":
    unittest.main()
