---
title: '07 - Quarto 1 takes the shared repo as subtrees (proof of concept)'
date: 2026-11-19
date-modified: 2026-11-20
description: 'A local, unpushed quarto-cli branch proves that Quarto 1 can take each resource tree from quarto-pandoc-resources as a git subtree at its existing prefix, with its layout, behavior and tests unchanged except for a declared allow-list. It gates the repo''s first push; real adoption is outside the epic.'
status: draft  # Rewritten 2026-11-20: per-tree subtrees replace the path-preserving sync; 07a is a gate before the first push, 07b is the user's conversation and outside the epic.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** a local quarto-cli branch, never pushed (07a). Real adoption (07b) is outside the epic.
**Depends on:** [03 registry and profile seam](03-registry-and-assembly.md) and
[08 patches](08-patches-to-extension-points.md), not on pruning
**Runs:** 07a after plan 08 and before the repo\'s first push

## Overview

Q1 adopts the shared repo after the seams exist. Q1 has no host profile, so it runs its current full
list, and its behavior must not change, apart from the allow-list below. The seams land in the repo\'s
public history, and a seam that changes Q1\'s output cannot be unpublished; the repo\'s CI has no Q1
binary and cannot prove Q1-neutrality. So the proof happens before the first push, on a local
quarto-cli branch (07a). **07a is a gate** (epic, "Gates before the repo\'s first push"). What happens
after, a conversation with Q1\'s maintainers and a real pull request (07b), is outside this epic and
is the user\'s to run.

## What Q1 expects today (verified against v1.11.6, rechecked at v1.12.3 where noted)

- Locations: the filters at `src/resources/filters`, the data directory at
  `src/resources/pandoc/datadir`, the Typst partials at `src/resources/formats/typst/pandoc/quarto`,
  the LaTeX and Beamer partials at `src/resources/formats/{pdf,beamer}/pandoc`. Each is a whole directory
  (verified at v1.12.3: 221, 27, 8, 25 and 24 files); their siblings (`pandoc/highlight-styles`,
  `formats/typst/pandoc/typst.template`, `formats/pdf/pdfjs` and others) are not part of any tree. Q1
  finds the entry point as `resourcePath("filters/main.lua")` (`src/command/render/filters.ts`) and
  `formatResourcePath(to, "pandoc/template.tex")` (`src/format/pdf/format-pdf.ts:275`); `resourcePath` is a
  single-root join (`src/core/resources.ts`); its tests set `QUARTO_SHARE_PATH=$QUARTO_ROOT/src/resources`.
- Distribution: `package/src/common/prepare-dist.ts` deletes the copied `share/filters` and rebuilds
  it from `filtersToInline` (lines 280-289: `main`, `pagebreak` in `rmarkdown`, `quarto-init`,
  `crossref`, `customwriter`, `qmd-reader`, `llms`, `leveloneanalysis` in `quarto-internals`) through
  `buildFilter` (lines 291-303), then copies `modules/` verbatim (305-313). `buildFilter`
  (`package-filters.ts`) strips the `-- [import]...-- [/import]` block and concatenates each imported
  file in order with no scoping. `main`, `crossref` and `quarto-init` are three separate chunks with
  their own 200-local budgets (measured: 175, 107, at most 50). The CI `test-bundle` job is the only
  place the limit shows; its cost was not measured.
- **Q1\'s own pandoc bump workflow touches these paths.** `update-pandoc.ts` (lines 222-235)
  writes the unchanged pandoc partials and the reference copies into `formats/{pdf,beamer}/pandoc`;
  `dev-docs/update-pandoc-checklist.md` uses the reference copies as the "Pandoc\'s" side of a manual
  diff. After adoption those paths are subtrees, so the pdf and beamer work moves to the repo (below).
- Standalone consumers read installed paths (verified from the actual sources through `gh api`):
  `quarto-dev/quarto` `packages/editor-server/src/core/xref.ts:194-239` (`from` is
  `filters/qmd-reader.lua` if it exists, else `markdown`; `data-dir` is `<resourcePath>/pandoc/datadir`;
  filters are `filters/quarto-init/quarto-init.lua` then `filters/crossref/crossref.lua`; the env
  carries `QUARTO_FILTER_PARAMS` and `QUARTO_SHARE_PATH`); `rstudio/rstudio`
  `SessionQuartoXRefs.cpp:165-236` (the same, in a `defaults.yml`); and Q1\'s own editor support
  (`src/command/editor-support/crossref.ts:103-110`). A layout change breaks the installed paths
  `share/filters/quarto-init/quarto-init.lua`, `share/filters/crossref/crossref.lua`,
  `share/filters/qmd-reader.lua` and `share/pandoc/datadir`. `qmd-reader.lua` is optional for both
  (dropping it falls back to different parsing silently). Per-tree subtrees leave all of these paths
  where they are.
- Tests: luaunit in `tests/unit-lua/` (four files), run by `tests/smoke/lua-unit/lua-unit.test.ts` from
  an explicit `LUA_TESTS` list with `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;`
  (the tests mock `param` and `_quarto`; three also run under plain `pandoc lua` 3.13), plus
  `tests/docs/smoke-all` `.qmd` tests via `tests/run-tests.sh`. See
  [research-q1-parity-testing.md](research-q1-parity-testing.md).
- Q1 docs that go stale: `dev-docs/cross-project-dependencies.md`, the four `.claude/rules/filters/*.md`,
  `llm-docs/lua-filter-bundle-local-limit.md` (its 199 figure is branch-specific; the margin at v1.11.6
  and at Q1 `main` is 175 of 200), and `dev-docs/update-pandoc-checklist.md`.
- Two filters reference paths outside the filter tree (`../formats/html/glightbox/...`,
  `tools/profiler/...`).
- **Other constraints:** `PANDOC_SCRIPT_FILE` drives path discovery at `main.lua:9`, `crossref.lua:11`,
  `normalize.lua:12`, `quarto-init.lua:9` and is overridden in `common/wrapped-filter.lua:48` and
  `quarto-pre/shortcodes-handlers.lua:50`; filter files use `import()` and modules use
  `require("modules/...")` (`.claude/rules/filters/lua-development.md:24-56`); `normalize/normalize.lua`
  is not shipped (not in `filtersToInline`) though `src/command/render/normalize.ts:14` names it (no
  live caller found, not confirmed dead).

## Direction: one subtree per tree

Q1 already uses git subtrees: `src/resources/extension-subtrees`, driven by `quarto dev-call
pull-git-subtree` (rows of name, prefix, remote URL and branch; it runs `git subtree add --squash` for a
new row and `git subtree pull --squash` otherwise, and skips a row whose fetched ref has no commits past
the last recorded split), with a rule not to rebase a branch that contains subtree pulls (verified at
v1.12.3). `git subtree` maps one remote ref to one prefix, and Q1\'s five trees sit in five directories,
each wholly one tree, so Q1 takes **one subtree per tree** (six with `tests/unit-lua`), each at its
existing prefix. That keeps Q1\'s layout, dev mode, packaging, the editor-facing installed paths, the
luaunit path and `update-pandoc.ts` unchanged. A single subtree at a new prefix was rejected: it would
need Q1 code changes (a multi-root `resourcePath`, or `prepare-dist` mapping the prefix back; dev mode
and the tests that assume `QUARTO_SHARE_PATH=src/resources`, `typst-gather.toml`, `update-pandoc.ts`,
the luaunit path and `.luarc`).

How it works (verified in a scratch repo with three nested prefixes and sibling files):

- The repo\'s CI publishes a split branch per tree and a split tag per release (plan 01). Each Q1 row
  points at a tag, so all six come from one release. Re-splitting is deterministic (same commit id), and
  `git subtree add` and `pull` at nested prefixes leave sibling files untouched.
- **Commits per update:** Q1\'s tool skips a row whose tree did not change (a re-split of an untouched
  tree gives the same commit id, so there is nothing past the last split). A changed tree costs one
  `git subtree pull --squash`, which is two commits (a squash commit and a merge commit). A filter-only
  change is therefore two commits in Q1; a pandoc bump that touches pdf and beamer is four.
- **Partial pulls** can leave trees at different releases (a pull of only `filters`). Pull all rows from
  one release tag, and have Q1\'s CI check that every prefix\'s last `git-subtree-split` belongs to the
  same release (the repo publishes the release-to-split mapping with the tag).
- **Contribution flow:** change the repo, release, pull. Q1\'s existing rule already forbids editing a
  subtree path directly.
- **Pandoc bumps move to the repo, and `update-pandoc.ts` is split, not moved.** The pdf and beamer
  template blocks become the repo\'s regenerate script (plan 01), including `document-metadata.latex`,
  which `update-pandoc.ts` does not write today (hand-maintained in Q1; verified). The same function
  also writes html, revealjs, jats, asciidoc and the typst top-level files, which are outside the mirrored
  trees and stay with Q1. Whoever bumps pandoc first runs the script; the other consumer\'s pin check
  (plan 01) flags any drift. At Q1\'s head both pin pandoc 3.13 (Q1 pinned 3.10 through v1.12.1), and
  the unmodified pandoc-derived partials are identical across both (verified). The merged procedure is
  in plan 02.
- **What Q1\'s drift check needs:** the release tag and the repo commit it names, recorded by the subtree
  trailers, plus the release-to-split mapping check above.
- **Asymmetry to state plainly:** q2 takes one subtree because it chooses its own prefix and embeds
  only what it needs; Q1 takes six because its layout is fixed.

## 07a: the local proof of concept (the gate)

On a fresh, full clone of quarto-cli (the local checkout is shallow and behind), at the commit plan 00
recorded, on a branch that is never pushed:

1. Add six rows to `pull-git-subtree`\'s `SUBTREES` (prefix = the Q1 path; remote = the local repo
   clone; branch or tag = the split ref), `git rm -r` each of the six directories, and run the tool so
   each is added as a subtree.
2. **Byte identity.** At a repo commit equal to Q1\'s trees (the base commit, before any seam), the diff of
   `src/resources` and `tests/unit-lua` against Q1\'s head is empty.
3. **Seams only.** At the final repo commit, the diff is the seams and the allow-listed changes, and
   nothing else, and every difference in Q1\'s output is on the allow-list.
4. **luaunit** through `tests/smoke/lua-unit` (four files, one needing `--data-dir` and a params blob).
5. **Packaging.** The distribution build (`prepare-dist`) and `test-bundle` pass with the seam\'s locals
   recorded under the 200-local limit; the installed layout still has `share/filters/quarto-init/quarto-init.lua`,
   `share/filters/crossref/crossref.lua`, `share/filters/qmd-reader.lua` and `share/pandoc/datadir`; the
   editor\'s invocation (pandoc with a defaults file loading them) still works.
6. **Smoke subset, differential.** A before and after render in a real Q1 dev build, using the recipe in
   plan 08, "Evidence": docx, typst, pptx, callouts, crossrefs, books and TeX, byte-compared with
   `SOURCE_DATE_EPOCH` (epub normalized), every difference on the allow-list.
7. **Extra Typst partial.** `editorial-marks.typ` (plan 08, row 14) is picked up by `typst-gather.toml`\'s
   discovery and `tools/copy-typst-partials.ts` without breaking either or changing Q1\'s Typst output.
8. **Tool behavior.** A second run of the pull tool with nothing new prints "No new commits to merge" for
   every row; a change in one tree pulls only that row.

## Test specification (first)

- [ ] **No behavior change, except the allow-list.** With no profile, Q1\'s luaunit tests pass and the
  smoke subset above matches before and after, **except** for these intentional changes, each citing its
  source (the epic\'s Q1 bug ledger, or a decision): (1) plan 08 row 11, `citeproc: true` Typst documents
  print `(Borges 1941)` where Q1 printed `\(Borges 1941)` in the `.typ` text (the PDF is unchanged); (2)
  quarto-cli#15408, appendix chapters in EPUB gain `epub:type="appendix"`, once that fix lands in the
  repo.
- [ ] **Packaging unchanged.** Q1\'s distribution build produces an inlined `share/filters` that
  compiles under the 200-local limit (the seam\'s cost recorded) and renders a smoke document; the
  filters Q1 ships are the same set as before.
- [ ] **Cross-project contract.** `quarto-init.lua`, `crossref.lua` and `qmd-reader.lua` exist at the
  same relative paths and run standalone with the documented `QUARTO_FILTER_PARAMS`; a test
  reproduces the editor\'s invocation (pandoc with a defaults file loading them).
- [ ] **Subtree byte identity** at the base commit and **seams-only diff** at the final commit (07a, 2
  and 3).
- [ ] **Release consistency.** Every prefix\'s last `git-subtree-split` belongs to the same release tag.
- [ ] The Q1 `test-bundle` CI job passes.

## Feasibility with the seam present (verified 2026-11-20 unless marked)

- **Readers of the five trees in Q1 at v1.11.6** (`git grep`): `filters.ts:218` (`filters/main.lua`),
  `pandoc.ts:1021,1029` (`customwriter`, `qmd-reader`), `website-llms.ts:337`,
  `editor-support/crossref.ts:103-110`, `core/resources.ts:88` (`--data-dir pandoc/datadir`),
  `level-one-headings.ts:17`, `normalize.ts:14`; package: `prepare-dist.ts:221-313`,
  `package-filters.ts`, `update-pandoc.ts:222-235`, `typst-gather.toml:2` (`discover =
  formats/typst/pandoc/quarto`), `tools/copy-typst-partials.ts:3-5`; tests and configuration:
  `tests/smoke/lua-unit` with `tests/unit-lua` (an explicit `LUA_TESTS` list), `.luarc.json`
  (`src/resources/lua-types`, outside the five trees), `.gitattributes` (`src/** text eol=lf`),
  `.github/workflows/test-bundle.yml` and the four `.claude/rules/filters/*.md`. Two filters
  reference paths outside the trees (`lightbox.lua:320-321`, `runemulation.lua:148`; HTML and
  profiling only). None of these moves under per-tree subtrees.
- **The 200-local budget:** 25 spare at v1.11.6, v1.11.7 and v1.12.3 (a replica of `buildFilter` plus
  `load()`); a `do ... end` seam costs nothing.
- **The profile loader in packaged mode:** with no profile the loader finds no file and does nothing; it
  uses no `package.path`, so Q1\'s document-directory working directory and the `init.lua` require
  wrapper cannot affect it (plan 03).
- **luaunit:** four files; the fourth (`quarto-version-repr`) needs `--data-dir` and
  `QUARTO_FILTER_PARAMS`.

## 07b: real adoption (outside the epic; the user\'s conversation)

These are notes for the user\'s conversation with Quarto 1\'s maintainers, not tasks of this epic:

1. Will they take per-tree subtrees through new `pull-git-subtree` rows, pulled from release tags?
2. Who owns `tests/unit-lua`: the repo (as a sixth subtree), or Q1\'s explicit `LUA_TESTS` list?
3. Can `update-pandoc.ts` be split, with the pdf and beamer template work moving to the repo?
4. Will they accept a behavior-neutral loader seam in `main.lua` (a file looked up next to it; no file,
   no change)?
5. How do they hold back repo changes they do not want (the pin is a release tag, reviewed in a pull)?
6. Where does the contract live: `dev-docs/cross-project-dependencies.md` and `.claude/rules`, or the
   repo\'s `CONTRACT.md`?
7. Should `quarto-dev/quarto` and `rstudio/rstudio` be told? They read installed paths only, and per-tree
   subtrees leave those paths alone.
8. At which commit or tag is the repo\'s base recorded, and who keeps it current until adoption (the
   repo\'s import script, plan 01)?
9. Do they accept the allow-listed output changes (the Typst citeproc parenthesis; the epub appendix
   mark, quarto-cli#15408)?
10. Where do filter changes land after adoption, and how do Q1 releases pin the repo? The Q1 doc on
    cross-project consumers and the `chore/pandoc-*` bump checklists change.
11. Which `dev-docs` and `.claude/rules` updates are needed, and should Q1\'s agent instructions point at
    the new repo?

`formats/docx` is in q2\'s hashed share tree but outside the mirrored trees; Q1\'s subtrees do not touch it.
