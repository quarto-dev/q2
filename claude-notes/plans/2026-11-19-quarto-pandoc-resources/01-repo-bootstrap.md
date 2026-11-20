---
title: '01 - Bootstrap the quarto-pandoc-resources repo'
date: 2026-11-19
description: 'Seeds the empty public repo from Quarto 1 v1.11.6 with preserved history, adds q2''s patches as separate commits, and sets up the license, README, and layout.'
status: draft  # Decisions made; mechanics and CI scope still to review.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** `quarto-dev/quarto-pandoc-resources` (and nothing in q2)

## Overview

The repo exists, is public, and is empty. This plan fills it so that q2 (plan 02) can consume it
and so that Q1 (plan 07) can later adopt it. The base of the repo is Quarto 1's own files at the
tag q2 is pinned to; q2's modifications go on top as separate, reviewable commits so each can be
judged for upstreaming (see
[research-q2-patch-inventory.md](research-q2-patch-inventory.md)).

## Decisions already made

- Scope: filters, pandoc data directory, and the Typst template partials, at Q1's `src/resources/`
  relative paths (`filters/`, `pandoc/datadir/`, `formats/typst/pandoc/quarto/`).
- License: MIT, copyright Posit Software, PBC, matching Quarto 1's `COPYING.md`.
- History: preserve Q1's blame with `git filter-repo`. The repo is public, so this must be right
  before the first push.
- Compatibility: no renames of `main.lua`, `quarto-init.lua`, `crossref.lua`, `qmd-reader.lua`.

## Test specification (first)

These are checks the finished repo must pass; write them as scripts or CI steps before the final
history is pushed.

- [ ] The tree at the base commit is byte-identical to `git archive v1.11.6` of the three Q1 paths
  (a script that diffs the two and fails on any difference).
- [ ] After the q2 patch commits, the tree is byte-identical to q2's current
  `resources/pandoc-filters/` (mapped through the layout, including the `typst-template/`
  rename decision).
- [ ] `git log --follow` on a sample of files (for example `filters/crossref/crossref.lua`) reaches
  Q1's original history.
- [ ] A license check: `LICENSE` is MIT text, and no file under the repo carries a conflicting
  header (grep for GPL and for per-file notices).
- [ ] The README states the pin (Q1 tag, pandoc version) and the update procedure.

## Checklist

- [ ] Choose the Q1 base: tag `v1.11.6` (what q2 pins). Confirm q2's pin from
  `resources/vendored.toml` (`pandoc-filters`) at the time of execution.
- [ ] Run `git filter-repo` on a fresh clone of quarto-cli with `--path src/resources/filters`,
  `--path src/resources/pandoc/datadir`, and `--path src/resources/formats/typst/pandoc/quarto`,
  rewriting paths to drop the `src/resources/` prefix. Record the exact command in the repo's
  README. Do this in a scratch clone, never in `external-sources/quarto-cli`.
- [ ] Inspect the result before any push: commit count, authors, size, that no unrelated paths
  leaked, that the base commit matches the tag.
- [ ] Add `LICENSE` (MIT) and a short `README.md` (what the repo is, how q1 and q2 consume it, the
  pin, how to update from Q1).
- [ ] Add q2's changes as separate commits, one per logical patch, each message naming the q2
  commit or issue it came from. The inventory note lists the 15 modified and 3 added files.
- [ ] Decide and apply the `typst-template/` path question (see below).
- [ ] Add CI (scope per the open question below).
- [ ] Ask the user before the first push; push `main` and verify with `git ls-remote`.
- [ ] Link the clone in `external-sources/` (already done) and note the commit in the epic.

## Open design questions

- **Where do q2's patches live relative to Q1's history?** Options: on top of the Q1 base as
  ordinary commits on `main` (recommended direction, simplest to consume), or on a long-lived
  `q2` branch that `main` merges from. Affects how q1 adopts later.
- **Resolved 2026-11-20: the shim, probe, `crossref_numbering.lua` and q2\'s assembly stay in q2 (plan 03, "Decided design"). Does the repo carry q2-only files at all?** `quarto2-shim.lua`, `quarto2-shim-probe.lua`, and
  `modules/crossref_numbering.lua` exist only in q2, and `typst-template/editorial-marks.typ` too.
  The shim is the q2 entry into the filter chain; if it lives in the shared repo, Q1's tree gains
  dead files, and if it lives in q2, the assembly in the shared repo must refer to a file that is
  not there. Needs a decision, probably with plan 03.
- **The `typst-template/` path.** Mirroring Q1's `formats/typst/pandoc/quarto/` is the decided
  direction, but q2 embeds `.../typst-template/`. Either q2's embedding path changes (and the share
  tree hash with it, see plan 02) or the repo keeps a different name for that directory.
- **CI scope** (review question 6, not yet agreed). Recommendation: luaunit tests (Q1's
  `tests/unit-lua`, which `require` the filters) plus the registry-classification lint from plan 03,
  and no Q1 smoke tests in this repo because they need a quarto-cli checkout and its build. The
  cost: a break against Q1 only shows at adoption time.
- **Should `filter-repo` also keep the Typst partials' history, or only the two Lua trees?** The
  partials come from a different Q1 path with its own history; including it is consistent with
  "mirror Q1" but grows the repo.
- **Branch protection, ownership, and review rules** for the repo (who can merge; whether q1
  maintainers review changes made for q2). Not discussed.

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read or ran it; inferred means deduced.

- **Scope is five trees, not three** (verified from `feature/tex-output`). The TeX epic adds
  `latex-template/` (23 files, from Q1 `src/resources/formats/pdf/pandoc/`) and `beamer-template/`
  (22 files, from `src/resources/formats/beamer/pandoc/`), unmodified, with sibling `.sha256`
  manifests. Add both Q1 paths to the `git filter-repo` command, and decide whether the manifests
  travel (they are q2-only test artifacts, so probably they stay in q2). Upstream\'s reference copies
  `latex.template`, `latex.common` and `beamer.template` are skipped by q2; the repo should decide
  whether to carry them.
- **Template directory names (decided 2026-11-20):** the three template directories take Q1\'s paths
  in the repo. This resolves the `typst-template/` open question above. The share-tree hash does not
  cover these directories (plan 02), so the rename has no golden cost.
- **Pandoc-division partials track Pandoc\'s own template** at `PANDOC_PIN` (seven `.latex` files in
  the pdf tree, six in beamer). The README\'s update procedure must say that a pandoc bump, not
  only a quarto-cli bump, can require a refresh.
- **`tests/unit-lua/` is outside the three filter-repo paths** (verified). Q1\'s luaunit tests
  (`tests/unit-lua/`, bundled BSD `luaunit.lua`) and their runner `tests/smoke/lua-unit/` are not
  in the repo scope, so the CI recommendation (luaunit in the new repo) needs a scope change: add
  `tests/unit-lua/` to the filter-repo paths or copy it. The tests run with plain `pandoc lua`
  3.13 and `LUA_PATH` set (verified: 2, 3 and 54 tests, all passing).
- **Q1\'s runner lists tests explicitly.** `LUA_TESTS` in `lua-unit.test.ts` names three files, and a
  fourth runs from its own `.test.ts`. If the filters move, that file\'s `LUA_PATH` must follow
  (plan 07).
- **Third-party notices** (verified by header grep): the repo needs notices for Apache-2.0 (Google
  `prettify.js` and `lang-lua.js` under `pandoc/datadir/luacov/reporter/html/`), the ISC-style
  `pagebreak.lua` header, `rxi`\'s MIT in `_json.lua`, and others; see
  [research-license-and-notices.md](research-license-and-notices.md). A bare MIT `LICENSE` is not
  enough, and no `LICENSE` file exists in the vendored tree that the per-file headers can refer to.
- **Upstream drift** (verified by file list, hunks not diffed): from v1.11.6 to v1.11.9, 12 filter
  files changed upstream and four overlap q2\'s patched set (`main.lua`, `import_all.lua`,
  `astpipeline.lua`, `docx.lua`); to v1.12.3, 19 changed, five overlapping (those four plus
  `floatreftarget.lua`). Choosing the base tag is therefore not free: v1.11.6 keeps q2 byte-stable,
  a newer tag starts a three-way merge. The local `external-sources/quarto-cli` checkout is at
  `v1.11.5-1` (ahead 34, behind 264 of its origin) and is not at v1.11.6, so run `filter-repo` from
  a scratch clone at the tag.
- **The shim cannot live in Q1\'s import list** (plan 03): `quarto2-shim.lua` pushes the main chunk
  past 200 locals. That bears on the "does the repo carry q2-only files" question above: it can
  live in the repo only if it loads by `require` from `modules/`, not by `import`.

### TeX pass (2026-11-20, against the rebased branch)

- **Reference copies.** Q1\'s `formats/pdf/pandoc/` has 25 files including `latex.template` and
  `latex.common`, and `formats/beamer/pandoc/` 24 including `beamer.template` and `latex.common`.
  q2\'s `latex_template_manifest` and `beamer_template_manifest` tests assert those are absent and
  assert exactly 23 and 22 flat files. If the repo mirrors Q1\'s directories unfiltered,
  `include_dir!` would embed all of them and the tests fail. Options: the repo omits the reference
  copies (a deliberate difference from Q1), or the tests drop the absence assertion and q2 filters
  at stage time. This resolves the earlier "do the reference copies travel" question to a choice.
- **Manifests are q2-only test artifacts.** `resources/pandoc-filters/{latex,beamer}-template.sha256`
  are `include_str!`ed by path from the two tests, and sit inside what would be the subtree prefix.
  They cannot live in a pure subtree; move them to a q2-owned directory and update the two
  `include_str!` paths.
- **`.gitattributes:17`** (`resources/pandoc-filters/** text eol=lf`) pins LF on the template bytes
  and manifests; template trees moved outside that glob lose the pin (inferred; matters for
  checksum equality on Windows autocrlf, which CI does not cover).
- **Stale text not to copy.** The TeX branch\'s comments in `mod.rs:64-65,74` and the README\'s
  "nothing renders with it yet" are out of date (`pandoc_target/tex.rs` wires both trees), and
  `params.rs` comments cite `main.lua:718` and `main.lua:737-752` where the guard is at
  `main.lua:749-765`. Rewrite them in plan 02 instead of carrying them into the repo.

### Decided 2026-11-20: reference copies stay

The reference-copy question above is resolved. The repo mirrors Q1\'s `formats/pdf/pandoc/` and
`formats/beamer/pandoc/` unfiltered, including `latex.template`, `latex.common` and
`beamer.template`. Q1 uses them as the pristine baseline for a manual diff at each pandoc bump
(`dev-docs/update-pandoc-checklist.md`, "Pandoc\'s" against "Ours"), and `update-pandoc.ts`
(lines 222-235) writes them. Omitting them would break that process and make the repo differ from
Q1\'s tree. The cost lands on q2 (plan 02), not on the repo.

**CI candidate (from the same finding).** A pandoc-pin check: for each consumer\'s pandoc version
(Q1 pins 3.10, q2 pins 3.13), the partials that Q1 copies unchanged from pandoc must equal
`pandoc --print-default-data-file templates/<name>.latex`. Verified once on 2026-11-20 against
pandoc 3.13: `after-header-includes`, `fonts`, `hypersetup`, `font-settings`, `passoptions` and
`document-metadata` are byte-identical, `latex.template` equals `pandoc -D latex`, and only the
tweaked `common.latex` differs. So the two pins show no skew today (the local Q1 checkout is near
v1.11.6, not the tag). The check keeps it that way and names whichever consumer drifts first.
