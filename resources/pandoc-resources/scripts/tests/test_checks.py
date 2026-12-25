import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from fixture import ENV, ROOT, commit, git, write
from test_release import run

TYPST = "formats/typst/pandoc/quarto"
LIST = 'const c = {\n  partials: [\n    "a.typ",\n    "b.typ",\n  ].map(x),\n};\n'
PDF = ["after-header-includes", "document-metadata", "font-settings", "fonts",
       "hypersetup", "passoptions"]


class Base(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.repo = self.tmp / "repo"
        self.repo.mkdir()


class TypstPartials(Base):
    def setUp(self):
        super().setUp()
        self.q1 = self.tmp / "q1"
        self.q1.mkdir()
        git(self.q1, "init", "-q")
        sha = commit(self.q1, "x\n", {"src/format/typst/format-typst.ts": LIST})
        write(self.repo, "PINS.toml", f'[quarto-cli]\ncommit = "{sha}"\n')
        write(self.repo, f"{TYPST}/template.typ", "$a.typ()$\n$b.typ()$\n")
        write(self.repo, "scripts/ci/q1-declared-partials.txt", "")

    def check(self):
        return run("check-typst-partials", "--repo", self.repo, "--q1", self.q1)[:2]

    def test_dummy_partial_fails_until_declared(self):
        self.assertEqual(self.check()[0], 0)
        write(self.repo, f"{TYPST}/template.typ", "$a.typ()$\n$dummy.typ()$\n")
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertIn("dummy.typ", out)
        write(self.repo, "scripts/ci/q1-declared-partials.txt", "dummy.typ\n")
        self.assertEqual(self.check()[0], 0)


@unittest.skipUnless(shutil.which("pandoc"), "needs pandoc")
class PandocPin(Base):
    def setUp(self):
        super().setUp()
        self.version = subprocess.run(["pandoc", "--version"], capture_output=True,
                                      text=True).stdout.split()[1]
        write(self.repo, "PINS.toml", f'[pandoc]\ntargets = ["{self.version}"]\n')
        write(self.repo, "scripts/ci/pandoc-skew.txt", "")
        for tree, fmt, template, names in (
                ("pdf", "latex", "latex.template", PDF),
                ("beamer", "beamer", "beamer.template", [n for n in PDF if n != "document-metadata"])):
            base = f"formats/{tree}/pandoc"
            write(self.repo, f"{base}/{template}", self.pandoc("-D", fmt))
            write(self.repo, f"{base}/latex.common", self.data("common.latex"))
            for n in names:
                write(self.repo, f"{base}/{n}.latex", self.data(f"{n}.latex"))

    def pandoc(self, *args):
        return subprocess.run(["pandoc", *args], capture_output=True, check=True).stdout

    def data(self, name):
        return self.pandoc("--print-default-data-file", f"templates/{name}")

    def check(self):
        return run("check-pandoc-pin", "--repo", self.repo,
                   "--pandoc", f"{self.version}={shutil.which('pandoc')}")[:2]

    def test_copies_pass_and_drift_fails_unless_skewed(self):
        code, out = self.check()
        self.assertEqual(code, 0, out)
        write(self.repo, "formats/pdf/pandoc/hypersetup.latex", "changed\n")
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertIn("formats/pdf/pandoc/hypersetup.latex", out)
        self.assertIn(self.version, out)
        write(self.repo, "scripts/ci/pandoc-skew.txt",
              f"formats/pdf/pandoc/hypersetup.latex\t{self.version}\trow 20\n")
        self.assertEqual(self.check()[0], 0)

    def test_missing_target_binary_fails(self):
        write(self.repo, "PINS.toml", '[pandoc]\ntargets = ["0.1"]\n')
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertIn("0.1", out)


class RegenerateTemplates(Base):
    def test_copies_the_pdf_and_beamer_blocks(self):
        src = self.tmp / "templates"
        for n in ["default.latex", "default.beamer", "common.latex", "template.typst",
                  *(f"{p}.latex" for p in PDF)]:
            write(src, n, f"new {n}\n")
        for tree in ("pdf", "beamer"):
            write(self.repo, f"formats/{tree}/pandoc/common.latex", "tweaked\n")
        code, out, _ = run("regenerate-templates", "9.9", "--repo", self.repo, "--source", src)
        self.assertEqual(code, 0, out)
        read = lambda p: (self.repo / "formats" / p).read_text()
        self.assertEqual(read("pdf/pandoc/latex.template"), "new default.latex\n")
        self.assertEqual(read("pdf/pandoc/latex.common"), "new common.latex\n")
        self.assertEqual(read("pdf/pandoc/common.latex"), "tweaked\n")
        self.assertEqual(read("pdf/pandoc/document-metadata.latex"),
                         "new document-metadata.latex\n")
        self.assertEqual(read("beamer/pandoc/beamer.template"), "new default.beamer\n")
        self.assertFalse((self.repo / "formats/beamer/pandoc/document-metadata.latex").exists())
        self.assertFalse((self.repo / "formats/typst").exists())


@unittest.skipUnless(shutil.which("luac"), "needs luac")
class BundleChunks(Base):
    def test_every_bundle_loads_and_a_syntax_error_fails(self):
        for name, d in [("main", "."), ("pagebreak", "rmarkdown"), ("quarto-init", "quarto-init"),
                        ("crossref", "crossref"), ("customwriter", "customwriter"),
                        ("qmd-reader", "."), ("llms", "llms"),
                        ("leveloneanalysis", "quarto-internals")]:
            write(self.repo, f"filters/{d}/{name}.lua",
                  '-- [import]\nfunction import(x) end\nimport("../x.lua")\n-- [/import]\nlocal y = x\n'
                  if d != "." else
                  '-- [import]\nimport("x.lua")\n-- [/import]\nlocal y = x\n')
        write(self.repo, "filters/x.lua", "local x = 1\n")
        code, out, _ = run("check-bundle-chunks", "--repo", self.repo)
        self.assertEqual(code, 0, out)
        write(self.repo, "filters/x.lua", "local x = (\n")
        code, out, _ = run("check-bundle-chunks", "--repo", self.repo)
        self.assertEqual(code, 1, out)


class TreeRules(Base):
    def setUp(self):
        super().setUp()
        git(self.repo, "init", "-q")
        commit(self.repo, "x\n", {"filters/main.lua": "-- quarto2 in a comment\nlocal a\n"})

    def check(self):
        return run("check-trees", "--repo", self.repo)[:2]

    def test_clean_then_cr_then_q2_entry(self):
        self.assertEqual(self.check()[0], 0)
        commit(self.repo, "cr\n", {"filters/b.lua": "a\r\n"})
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertIn("filters/b.lua", out)
        commit(self.repo, "q2\n", {"filters/b.lua": "a\n",
                                   "filters/main.lua": '{ name = "quarto2-shim" }\n'})
        code, out = self.check()
        self.assertEqual(code, 1, out)
        self.assertIn("quarto2", out)


class Workflows(unittest.TestCase):
    def test_expected_red_jobs_do_not_fail_the_workflow(self):
        """publish-splits needs the whole of ci.yml, so a job that is expected to
        fail must not fail the run."""
        text = (ROOT / ".github/workflows/ci.yml").read_text()
        red = re.search(r"EXPECTED_RED: (.*)", text)[1].strip('"').split()
        jobs = dict(re.findall(r"^  ([\w-]+):\n((?:(?:    .*)?\n)+)", text, re.M))
        for name, body in jobs.items():
            self.assertEqual("    continue-on-error: true\n" in body, name in red, name)
        self.assertTrue(set(red) <= set(jobs))


if __name__ == "__main__":
    unittest.main()
