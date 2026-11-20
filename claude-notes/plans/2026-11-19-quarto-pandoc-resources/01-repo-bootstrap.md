---
title: '01 - Bootstrap the quarto-pandoc-resources repo'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Seeds the empty public repo from Quarto 1''s head with preserved history and Quarto 1''s own resource trees at Quarto 1''s paths, adds the license, notices, README, CI, split-branch publishing and the import script, and leaves q2-specific behavior to plans 03 and 08.'
status: draft  # Rewritten 2026-11-20 with the settled design: base is Q1's head (plan 00), six mirrored paths, CI publishes per-tree splits for Q1's subtrees.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** `quarto-dev/quarto-pandoc-resources` (and nothing in q2)
**Runs:** after plan 00, before plan 02

## Overview

The repo exists, is public, and is empty. This plan fills it so that q2 (plan 02) can consume it
as one subtree and Quarto 1 (plan 07) can consume it as per-tree subtrees. The base is Quarto 1\'s
own bytes at the commit that plan 00 recorded, in Q1\'s own paths, with Q1\'s history. q2\'s patches do
not land as patches on top: each becomes a change that is safe for Q1 as written, or an allow-listed
Q1 change, and lands in plan 08 as its own commit (see [plan 08](08-patches-to-extension-points.md)).

## Decisions already made

- **Layout: six paths mirroring Q1\'s layout exactly:** `filters/`, `pandoc/datadir/`,
  `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/`, `formats/beamer/pandoc/` (each a whole
  directory in Q1, verified at v1.12.3: 221, 27, 8, 25 and 24 files) and `tests/unit-lua/`. The repo
  root also holds repo-level files: `README.md`, `LICENSE`, `NOTICE`, `CONTRACT.md`, `PINS.toml`,
  `scripts/`, `.github/` and its own `.gitattributes`. Mirroring is what lets Q1 take each tree as a
  subtree at its existing prefix (plan 07).
- **History for all six paths** is kept (filter-repo on Q1\'s paths), including the Typst, LaTeX and
  Beamer partials.
- **Reference copies stay.** `formats/pdf/pandoc/` holds 25 files and `formats/beamer/pandoc/` 24,
  including `latex.template`, `latex.common` and `beamer.template`. Q1 uses them as the pristine
  baseline for a manual diff at each pandoc bump (`dev-docs/update-pandoc-checklist.md`, "Pandoc\'s"
  against "Ours"). The cost lands on q2 (plan 02), which skips them at stage time.
- **No q2-only files, with one exception.** The shim, probe, profile and services live in q2
  (`crates/quarto-core/filter-host/`, plan 02). The manifests (`latex-template.sha256`,
  `beamer-template.sha256`) are q2 test artifacts and stay in q2. The exception is
  `formats/typst/pandoc/quarto/editorial-marks.typ`, a shared partial that q2 uses and Q1 ships
  unused (plan 08, row 14). It is the only repo-only file inside a mirrored tree, so the import script
  (below) applies patches and never mirrors.
- **`crossref_numbering.lua` stays in the repo** (plan 03); it is not a q2-only file.
- **License MIT**, copyright Posit Software, PBC, matching Quarto 1\'s `COPYING.md`, plus a notices
  file (below).
- **History:** preserve Q1\'s blame with `git filter-repo` on a fresh, full clone of quarto-cli. The
  repo is public, so this must be right before the first push.
- **Compatibility:** no renames of `main.lua`, `quarto-init.lua`, `crossref.lua`, `qmd-reader.lua`.
  The tree is the one Q1 packages and the editor and RStudio read by path.
- **The base is Q1\'s head**, the commit recorded by plan 00 (`origin/main` was `cda410214`,
  2026-11-17, whose five trees equal v1.12.3\'s; pandoc 3.13). Q1\'s pin is frozen from plan 00 until
  the first push.

## The carry branch (a working branch, never pushed)

Plan 02 switches q2 to the subtree before plans 05, 03 and 08 refactor the filters, and that switch
has to be byte-identical to q2\'s vendored tree after plan 00, which includes q2\'s patches. So the
repo keeps an unpushed working branch, `q2-carry`, that adds q2\'s patches on top of the pure Q1 base
**as a stack, one commit per patch row** (rows 1 to 12 and 14; row 13 is gone at Q1\'s head). The stack
matters because the carry mixes q2-only parts (shim, probe, flag patches) with Q1-safe fixes (rows 1 to
4, 8, 10 and 14\'s partial) that must land in the repo, so "the carry disappears" cannot mean "drop it".
The Q1-safe rows move to `main` (cherry-picked or reordered; `git revise` folds fixups into the right
row), and the q2-only rows are dropped as their seams land. Plan 02 pulls the subtree from the tip of
the stack, from a local path. Plans 05, 03 and 08 replace the carried patches step by step, with the
oracle of plan 04 proving identical output. The first push to `main` happens only after the carry is
gone and plan 07a is green: `main` holds the pure Q1 base plus the final commits. The public history
therefore has no Q1-unsafe intermediate states.

## Publishing the per-tree splits (for Quarto 1\'s subtrees)

Quarto 1 takes each tree as a subtree at its existing prefix (plan 07), and `git subtree` needs a
branch whose root is the tree. The repo\'s CI publishes, on every push to `main` and on every release
tag, one split branch per tree, `split/<tree>`, made with `git subtree split --prefix=<tree>`, and a
split tag per release, `<release>/<tree>`, so Q1 can pull all trees from one release. Verified in a
scratch repo: the split is deterministic (re-splitting gave the same commit id), a tree a commit did
not touch gets no new split commit (so Q1\'s tool skips that row), and `git subtree add` and `pull` at
nested prefixes leave sibling files untouched. Release naming and cadence are decided at
implementation. The mapping from a release to its split commits is published with the tag so a Q1 CI
check can verify that every prefix came from one release.

## Tracking Quarto 1 until it adopts the repo

Until Q1 takes the repo, Q1 keeps changing the six paths and the repo is downstream. A documented
script, `scripts/import-from-q1 <q1-commit>`, takes `git format-patch` of the six paths between the
recorded Q1 pin and the new one, renames the paths to the repo\'s root-relative layout, applies them
with `git am`, and updates the pin in `PINS.toml`. It applies patches and never mirrors, so repo-only
files survive. It is run by whoever advances the base; there is no schedule, and it is frozen from
plan 00 until the first push. Re-running `filter-repo` after the first push is not an option, because
the history is public.

## Test specification (first)

Checks the finished repo must pass; write them as scripts or CI steps before the final history is
pushed.

- [ ] The tree at the base commit is byte-identical to `git archive <commit>` of the six Q1 paths
  (a script diffs the two and fails on any difference).
- [ ] `git log --follow` on a sample of files (for example `filters/crossref/crossref.lua`) reaches
  Q1\'s original history.
- [ ] A license check: `LICENSE` is MIT, `NOTICE` names every third-party header found by grep
  (list in the [license note](research-license-and-notices.md)), and no file carries a header that
  contradicts the notices.
- [ ] The README states the pins (the Q1 commit, the pandoc versions each consumer targets) and the
  update procedure, and links `CONTRACT.md`.
- [ ] **Pandoc-pin check.** The target set is the `pandoc-targets` list in `PINS.toml` (below).
  For each listed pandoc version, CI runs over an explicit partial list (including
  `document-metadata.latex`) and the reference copies: each partial that Q1 copies unchanged from
  pandoc must equal `pandoc --print-default-data-file templates/<name>.latex`, `latex.template`
  must equal `pandoc -D latex`, and the beamer set likewise. The check names the consumer whose
  version drifts. A partial that is legitimately version-specific needs an explicit `skew` entry.
  Verified 2026-11-20 with pandoc 3.13 at both Q1 v1.11.6 and v1.12.3: `after-header-includes`,
  `fonts`, `hypersetup`, `font-settings`, `passoptions` and `document-metadata` are identical (beamer
  likewise, minus `document-metadata`), only the tweaked `common.latex` differs, `latex.template`
  equals `pandoc -D latex` and `beamer.template` equals `pandoc -D beamer`. Q1 pins 3.10 through
  v1.12.1 and 3.13 from v1.12.2 (verified, `configuration`, line 16), so at Q1\'s head the targets
  agree and `pandoc-targets` has one entry for now; keep the list so the check survives the next skew.
- [ ] **`PINS.toml`** at the repo root records the facts the repo owns: the Q1 commit and
  `pandoc-targets`. q2 and Q1 read it; neither owns it (see plan 02, "Where the pins live").
- [ ] **`CONTRACT.md`, `filters/modules/profile_contract.lua` and a lock file** (plan 03): the host
  contract in prose and as a machine-readable schema; CI fails when one changes without the other.
  The direction-2 guards (plan 03) also run here.
- [ ] **Q1 default-list identity.** The resolved list with no profile equals a recorded list of
  Q1\'s (a fixture). The output side of this claim needs a Q1 binary, which this CI does not have; plan
  07a proves it. The fixture needs a `QUARTO_FILTER_PARAMS` blob captured from a real Q1 render at the
  absorbed head: the spike died at `main.lua:832` on sparse hand-made params, and q2\'s recordings carry
  q2\'s params, not Q1\'s. Regenerate it whenever the base advances.
- [ ] luaunit: Q1\'s `tests/unit-lua` has **four** test files (`path`, `mediabag`, `typst-css`,
  `quarto-version-repr`). Three run with plain `pandoc lua` 3.13 and
  `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;` (verified: 2, 3 and 54
  tests, all passing, 0.3 s). The fourth needs `--data-dir` and a `QUARTO_FILTER_PARAMS` blob
  (without them `param` is nil under plain `pandoc lua`; verified); CI supplies both.
- [ ] **Split publishing.** A test re-splits each tree and checks that the split is deterministic, that
  its content equals the path\'s, and that an untouched tree gets no new split commit.
- [ ] **Line endings.** The repo carries its own `.gitattributes` (Q1\'s `src/** text eol=lf`
  rewritten to the repo paths, since `git filter-repo` drops Q1\'s file). The mirrored trees hold no
  binaries (verified; two empty files only: `formats/pdf/pandoc/before-bib.tex` and
  `filters/layout/epub.lua`). A CI step fails on any CR in the trees.

## Checklist

- [ ] Record the Q1 head commit (plan 00 does this) and freeze it.
- [ ] Prerequisites (verified 2026-11-20): `git filter-repo` is **not installed** on this machine, and
  the local `external-sources/quarto-cli` is a shallow clone (only 63 commits reach `v1.11.6`), so
  neither it nor `git log --follow` there can show real history. Install the tool and make a fresh,
  full clone of quarto-cli.
- [ ] Run `git filter-repo` on that fresh clone (never in `external-sources/quarto-cli`) with `--path`
  for the six paths and `--path-rename src/resources/:` for the five resource trees, so the repo is
  root-relative (`tests/unit-lua` keeps its path). Record the exact command in the README.
- [ ] Inspect the result before any push: commit count, authors, size, no unrelated paths, the base
  commit matches the recorded Q1 commit.
- [ ] Add `LICENSE`, `NOTICE`, `README.md` (what the repo is, how q1 and q2 consume it, the pins, how to
  import from Q1, how to regenerate the pandoc-derived files at a bump), `PINS.toml` and `.gitattributes`.
- [ ] Build `q2-carry` as the per-row stack (above) from q2\'s tree after plan 00.
- [ ] Add `scripts/import-from-q1` (above).
- [ ] Add `scripts/regenerate-templates <pandoc-version>`, owned by this repo. Scope (verified
  against Q1\'s `update-pandoc.ts`): only the `formats/pdf/pandoc` and `formats/beamer/pandoc`
  blocks, including `document-metadata.latex`. That file is **not** written by `update-pandoc.ts`
  (it lists `default.latex`, `common.latex` and four partials around lines 222-235), so it is
  hand-maintained in Q1 today, and a script that copied Q1\'s list would miss it. The function in
  `update-pandoc.ts` also writes html, revealjs, jats, asciidoc and the typst top-level files
  (`typst.template`, `template.typst`), which are outside the mirrored trees and stay with Q1, so Q1
  would have to split that function (a note for the user\'s conversation, plan 07b). The script
  downloads pandoc\'s source archive (`github.com/jgm/pandoc/archive/refs/tags/<version>.zip`,
  `data/templates`), as Q1 does. Plan 02 holds the merged bump procedure.
- [ ] Add CI: luaunit (four files, 0.3 s, verified); `luac -p` over every `.lua` file (0.25 s,
  verified); the bundle-chunk check over the three inlined chunks, `main`, `crossref` and
  `quarto-init`, replicating `buildFilter` and calling `load()` (0.3 s for `main`, verified); the
  classification, identity, contract and direction-2 tests; the pandoc-pin check (one pandoc install
  per target, about 10-20 s, inferred); a grep that Q1\'s default list never names a q2-only entry; the
  notices and line-ending checks; and the split publishing job. Q1 smoke tests are not run here; plan
  07a does that locally. The proof that a repo change is safe for q2 is the q2 pull itself (plan 02); a
  repo-side cross-repo trigger is not used.
- [ ] Ask the user before the first push (after the gates in the epic); push `main` and the split
  branches and verify with `git ls-remote`.
- [ ] Note the commit in the epic.

## Open design questions

- **Release tag naming and cadence** for the split tags (decided at implementation; q2 and Q1 both
  pull from tags).
- **Who runs `scripts/import-from-q1`** and when to advance the base before adoption (no schedule
  until the first push; after it, the user decides).

## Notices (from the 2026-11-20 license review)

Third-party headers that a bare MIT `LICENSE` does not cover (verified by grep; table in the
[license note](research-license-and-notices.md)): Apache-2.0 (Google `prettify.js` and
`lang-lua.js` under `pandoc/datadir/luacov/reporter/html/`), the ISC-style `pagebreak.lua` header,
rxi\'s MIT in `_json.lua`, the public-domain `base64.lua` and `latexdiv.lua`, MIT headers in
`jog.lua`, `logging.lua` and `listtable.lua` that refer to a `LICENSE` file that does not exist, and
Typst and TeX partials derived from pandoc\'s dual-licensed (GPL-2.0-or-later or BSD-3-Clause)
templates. The TeX trees\' `.latex` partials were not checked for pandoc derivation; do so before
the repo ships them under MIT.
