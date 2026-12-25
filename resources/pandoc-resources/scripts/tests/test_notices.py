"""NOTICE names every third-party header, and LICENSE is MIT."""

import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from fixture import ROOT, TREES, git, write

HEADER = re.compile(
    r"(Copyright|\(c\)|©)[ ,:(c)©]*[0-9]{4}|License:|released under|see LICENSE"
    r"|[Pp]ublic domain|Permission is hereby|Licensed under")


def covered_entries(notice):
    return re.findall(r"^  - (\S+)$", notice, re.M)


def matches(path, entry):
    if entry.endswith("/**"):
        return path.startswith(entry[:-2])
    return path == entry


def check(repo):
    """Return the problems with NOTICE in `repo`."""
    repo = Path(repo)
    entries = covered_entries((repo / "NOTICE").read_text())
    files = git(repo, "ls-files", "--", *TREES).splitlines()
    problems = []
    for path in files:
        text = (repo / path).read_bytes().decode("utf-8", "replace")
        if HEADER.search(text) and not any(matches(path, e) for e in entries):
            problems.append(f"header not covered: {path}")
    for entry in entries:
        if not any(matches(path, entry) for path in files):
            problems.append(f"stale entry: {entry}")
    return problems


class Notices(unittest.TestCase):
    def test_license_is_mit(self):
        text = (ROOT / "LICENSE").read_text()
        self.assertTrue(text.startswith("MIT License\n"))
        self.assertIn("Posit Software, PBC", text)

    def test_notice_covers_the_tree(self):
        self.assertEqual(check(ROOT), [])

    def test_pandoc_derived_trees_are_covered(self):
        entries = covered_entries((ROOT / "NOTICE").read_text())
        self.assertIn("formats/pdf/pandoc/**", entries)
        self.assertIn("formats/beamer/pandoc/**", entries)
        for name in ("template", "typst-template", "typst-show", "biblio", "definitions"):
            self.assertIn(f"formats/typst/pandoc/quarto/{name}.typ", entries)

    def test_new_header_is_red(self):
        with tempfile.TemporaryDirectory() as tmp:
            clone = Path(tmp) / "clone"
            git(tmp, "clone", "-q", "--no-local", str(ROOT), str(clone))
            (clone / "NOTICE").write_text((ROOT / "NOTICE").read_text())
            self.assertEqual(check(clone), [])
            write(clone, "filters/new.lua", "-- Copyright (c) 2020 Someone\n")
            git(clone, "add", "filters/new.lua")
            self.assertEqual(check(clone), ["header not covered: filters/new.lua"])


class LineEndings(unittest.TestCase):
    def test_autocrlf_checkout_has_no_cr(self):
        with tempfile.TemporaryDirectory() as tmp:
            clone = Path(tmp) / "clone"
            git(tmp, "clone", "-q", "--no-local", "-c", "core.autocrlf=true",
                "-c", "core.eol=crlf", str(ROOT), str(clone))
            # git says which files are text; a PNG holds CR LF by design.
            crlf = [line.split("\t", 1)[1] for line in git(clone, "ls-files", "--eol").splitlines()
                    if line.split()[1] in ("w/crlf", "w/mixed")]
            self.assertEqual(crlf, [])

    def test_no_cr_in_blobs(self):
        r = subprocess.run(["git", "-C", str(ROOT), "grep", "-I", "-l", "-P", r"\r$",
                            "HEAD", "--", "."], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (1, ""))


if __name__ == "__main__":
    unittest.main()
