"""Owner actions on the status page, and `land-note` for follow-ups written after a plan has landed.

Run: python3 -m unittest scripts/test_epic_lanes_notes.py
"""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from test_epic_lanes_subtree import Epic  # noqa: E402

PLAN = """---
id: p
title: P
status: done
---

## Deferred to the owner

- [ ] Push the thing
- [x] Already pushed

## Later

- [ ] An ordinary checklist item
"""


class NoteTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.e = Epic(self.tmp.name, vendored=False)
        self.e.commit(self.e.iw, "epic/p.md", PLAN)
        self.e.git(self.e.ws, "switch", "-q", "-C", "note/n", "integ")

    def status_page(self):
        return self.e.git(self.e.iw, "show", "integ:epic/status.md")

    def test_views_list_only_unchecked_owner_actions(self):
        out = Path(self.tmp.name) / "out"
        self.e.epic("views", "--out", str(out))
        page = (out / "status.md").read_text()
        self.assertIn("## Owner actions pending", page)
        self.assertIn("| p | Push the thing |", page)
        self.assertNotIn("Already pushed", page)
        self.assertNotIn("ordinary checklist", page)

    def test_land_note_fast_forwards_and_redraws(self):
        self.e.commit(self.e.ws, "epic/p.md", PLAN.replace("- [ ] Push", "- [x] Push"))
        self.e.commit(self.e.iw, "other", "o\n")
        p = self.e.epic("land-note")
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("- [x] Push the thing", self.e.git(self.e.iw, "show", "integ:epic/p.md"))
        self.assertNotIn("| p | Push", self.status_page())
        self.assertEqual(self.e.git(self.e.iw, "status", "--porcelain"), "")

    def test_land_note_refuses_files_outside_the_epic(self):
        self.e.commit(self.e.ws, "code", "c\n")
        before = self.e.git(self.e.iw, "rev-parse", "integ")
        p = self.e.epic("land-note")
        self.assertNotEqual(p.returncode, 0)
        self.assertIn("code", p.stderr)
        self.assertEqual(self.e.git(self.e.iw, "rev-parse", "integ"), before)

    def test_land_note_refuses_a_plan_branch(self):
        self.e.git(self.e.ws, "switch", "-q", "-C", "plan/p", "integ")
        p = self.e.epic("land-note")
        self.assertNotEqual(p.returncode, 0)
        self.assertIn("note/", p.stderr)


if __name__ == "__main__":
    unittest.main()
