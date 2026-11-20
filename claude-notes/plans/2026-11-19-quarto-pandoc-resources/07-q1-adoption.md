---
title: '07 - Quarto 1 adopts the shared repo (stub)'
date: 2026-11-19
description: 'Stub: quarto-cli takes the filters, data directory, and Typst partials from quarto-pandoc-resources with its full default assembly, leaving its behavior, packaging, cross-project consumers, and tests unchanged.'
status: draft  # Stub. The work happens in quarto-dev/quarto-cli; planned here by the user's choice.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repo changed:** `quarto-dev/quarto-cli`
**Depends on:** [03 registry and assembly](03-registry-and-assembly.md) (not on pruning)

## Overview

Q1 adopts the shared repo after the assembly seam exists. Q1's assembly is its current full list,
so q1 behavior must not change. This is the point where the epic touches other people's code, so
it needs the most care and probably a conversation with Q1 maintainers before any pull request.

## What Q1 expects today (verified 2026-11-19 against v1.11.6)

- The filters live at `src/resources/filters`, the data directory at `src/resources/pandoc/datadir`,
  the Typst partials at `src/resources/formats/typst/pandoc/quarto`. Q1 locates the entry point as
  `resourcePath("filters/main.lua")` (`src/command/render/filters.ts`), and its tests set
  `QUARTO_SHARE_PATH=$QUARTO_ROOT/src/resources`.
- Distribution: `package/src/common/prepare-dist.ts` deletes the copied `share/filters` and
  rebuilds it from a fixed list plus `modules/` through `buildFilter`, which concatenates the
  `-- [import]` files into one chunk (200-local limit; margin was 199 on 2026-07-16).
- Standalone consumers: `quarto-dev/quarto` and `rstudio/rstudio` load `quarto-init.lua`,
  `crossref.lua`, and `qmd-reader.lua` by path from the installed share tree.
- Tests: luaunit tests in `tests/unit-lua/` (run by `tests/smoke/lua-unit/lua-unit.test.ts` from
  an explicit list), plus `tests/docs/smoke-all` `.qmd` smoke tests run with
  `tests/run-tests.sh`. See [research-q1-parity-testing.md](research-q1-parity-testing.md).
- Q1's own docs describe the filter system and the rules for changing it
  (`.claude/rules/filters/*.md`, `dev-docs/cross-project-dependencies.md`,
  `llm-docs/lua-filter-bundle-local-limit.md`); those would need updating.
- Two filters reference paths outside the filter tree (`../formats/html/glightbox/...`,
  `tools/profiler/...`).

## Test specification (first)

- [ ] **No behavior change.** With Q1's default assembly, Q1's luaunit tests pass and a
  representative smoke-all subset (docx, typst, pptx, callouts, crossrefs, books) matches before
  and after.
- [ ] **Packaging unchanged.** Q1's distribution build produces an inlined `share/filters` that
  compiles under the 200-local limit and renders a smoke document; the filters Q1 ships are the same
  set as before.
- [ ] **Cross-project contract.** `quarto-init.lua`, `crossref.lua`, `qmd-reader.lua` exist at the
  same relative paths and run standalone with the documented `QUARTO_FILTER_PARAMS`; a test reproduces
  the editor's invocation (pandoc with a defaults file loading them).
- [ ] The Q1 `test-bundle` CI job passes.

## Open design questions

- **How does Q1 consume the repo?** `git subtree add` is built for a prefix that does not exist; Q1's
  three trees live inside existing directories (`src/resources/...`) that also hold other files
  (`formats/typst/` has more than the partials). The refusal on an existing prefix is from memory and
  needs verifying. Options: one subtree per tree; a submodule at a new path with a build step that
  copies or links into `src/resources`; or Q1 keeps a vendored copy refreshed by a script (same
  pattern as q2 had). Each has a different effect on contributor workflow and on `prepare-dist`.
- **Contribution flow.** Q1 contributors today edit `src/resources/filters` directly in
  quarto-cli. After adoption, where do filter changes land, and how do Q1 releases pin the shared
  repo? The Q1 doc on cross-project consumers and the `chore/pandoc-*` bump checklists would change.
- **Which of q2's patches go upstream** to Q1 (see the
  [patch inventory](research-q2-patch-inventory.md)), and in what order relative to adoption.
- **Release coupling.** If a q2-driven change lands in the shared repo, how does Q1 avoid taking it
  unintentionally?
- **Is adoption proposed as an issue or discussion first?** Probably yes; involve the maintainers
  of the filter system and the packaging scripts.
- **The `dev-docs` and `.claude/rules` updates**, and whether Q1's agents instructions point at the
  new repo.

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read the code or the actual consumer source; inferred
means deduced.

**The "refusal on an existing prefix is from memory" is now verified.** `git subtree add` fails with
`fatal: prefix ... already exists` on an existing directory (tested in a scratch repo). Q1\'s trees
live inside directories that hold other files, so one subtree per tree needs the old directory
removed first, and `formats/typst/` holds more than the partials.

**Q1 packaging contract** (read at v1.11.6, `package/src/common/prepare-dist.ts` and
`package-filters.ts`):

- `supportingFiles()` wipes `share/filters` and `inlineFilters` rebuilds it from a fixed list:
  `main`, `pagebreak` (dir `rmarkdown`), `quarto-init`, `crossref`, `customwriter`, `qmd-reader`,
  `llms`, `leveloneanalysis` (dir `quarto-internals`), plus `modules/` copied verbatim. Anything
  not on that list or under `modules/` does not ship.
- `buildFilter` strips the `-- [import]...-- [/import]` block and concatenates each imported file in
  order with no scoping. `main`, `crossref` and `quarto-init` are three separate chunks, each with
  its own 200-local budget (measured: 175, 107, at most 50).
- **Adoption cannot change the shape of that list or of the import blocks** without changing
  `prepare-dist.ts`, and q2\'s patched `main.lua` does not fit the main chunk (plan 03 findings).
- The test-bundle CI job in Q1 is the check for the 200-local limit; its cost was not measured. A
  cheap stand-in for the shared repo is to concatenate the import blocks as `buildFilter` does and
  run `luac -p` (a reviewer did this in a few lines of Lua and reproduced q2\'s overflow).

**Cross-project consumers** (read from the actual sources through `gh api`):

- `quarto-dev/quarto`, `packages/editor-server/src/core/xref.ts:194-239`: `filtersPath` is
  `<resourcePath>/filters`; `from` is `filters/qmd-reader.lua` if it exists, else `markdown`;
  `data-dir` is `<resourcePath>/pandoc/datadir`; `filters` lists
  `filters/quarto-init/quarto-init.lua` then `filters/crossref/crossref.lua`; the env carries
  `QUARTO_FILTER_PARAMS` (base64 of `{"crossref-index-file":"index.json","crossref-input-type":
  "qmd"}`) and `QUARTO_SHARE_PATH`.
- `rstudio/rstudio`, `SessionQuartoXRefs.cpp:165-236`: the same two filters in `defaults.yml`
  (lines 186-189), `--from` as above (218-226), `--data-dir <resources>/pandoc/datadir` (232-234).
- Q1\'s own editor support (`src/command/editor-support/crossref.ts:103-110`) uses the same paths.
- **What breaks:** the installed paths `share/filters/quarto-init/quarto-init.lua`,
  `share/filters/crossref/crossref.lua`, `share/filters/qmd-reader.lua` and `share/pandoc/datadir`.
  The repo\'s own layout is invisible to the consumers if Q1\'s packaging maps it back to those
  paths. `qmd-reader.lua` is optional for both consumers (fallback `markdown`), so dropping it
  fails silently into different parsing. The epic listed three file names; `pandoc/datadir` is
  also a consumer-visible path.

**Constraints the plan did not record:**

- **`PANDOC_SCRIPT_FILE`** is used for path discovery at `main.lua:9`, `crossref.lua:11`,
  `normalize.lua:12` and `quarto-init.lua:9`, and overridden in `common/wrapped-filter.lua:48` and
  `quarto-pre/shortcodes-handlers.lua:50` to run extension filters. A moved entry file changes
  discovery.
- **`import()` versus `require()` rule** (Q1 `.claude/rules/filters/lua-development.md:24-56`):
  filter files use `import()`, modules use `require("modules/...")`. A new file outside `modules/`
  and the import list will not ship.
- **luaunit lives outside the three scoped paths.** `tests/unit-lua/` and `tests/smoke/lua-unit/`
  hold the tests; `lua-unit.test.ts` lists `LUA_TESTS` explicitly (three files) and sets
  `LUA_PATH = tests/unit-lua/?.lua;filters/modules/?.lua;filters/?.lua;;`. The tests mock `param`
  and `_quarto`. If the filters move, that `LUA_PATH` must follow, and new tests must be added to
  the list. They also run with plain `pandoc lua` 3.13 (verified: 2, 3 and 54 tests passing).
- **`normalize/normalize.lua` is not shipped**, though `src/command/render/normalize.ts:14` names
  it; no live caller found (not confirmed dead).
- **Q1 docs that go stale:** `dev-docs/cross-project-dependencies.md`, the four
  `.claude/rules/filters/*.md` files, and `llm-docs/lua-filter-bundle-local-limit.md`, whose 199
  figure is branch-specific (the margin at v1.11.6 and at Q1 `main` is 175 of 200).
- **The two layouts disagree on templates.** If the repo mirrors Q1\'s paths for all five trees
  (epic decision 10), Q1 needs no path change for them, which is an argument for mirroring.
- **Base tag.** Upstream moved after v1.11.6 (12 changed filter files by v1.11.9, 19 by v1.12.3,
  with four and five of them in q2\'s patched set). Which tag Q1 adopts from is part of the
  compatibility question; the local `external-sources/quarto-cli` is at `v1.11.5-1`, not v1.11.6.

## Decided direction (2026-11-20): path-preserving sync, not a subtree

Whether Q1\'s maintainers accept this is **open** and is the user\'s to raise upstream. The
direction, with the reasons, so the conversation can start from it:

- **A subtree cannot do it** (verified or reasoned from Q1 v1.11.6): `git subtree` maps one repo to
  one prefix, but the five trees land in five places in `src/resources`. Some of those directories
  hold other files: `formats/typst/pandoc/` also holds pandoc\'s own `definitions.typst`,
  `template.typst` and `typst.template`, and `formats/pdf/` holds pdfjs. A subtree at
  `src/resources` is refused because the prefix exists (tested in a scratch repo).
- **A submodule at a new path** would need changes to Q1\'s resource resolution
  (`src/core/resources.ts`) and packaging (`prepare-dist.ts`).
- **A path-preserving sync needs no Q1 code change.** The repo mirrors `src/resources/` exactly
  (epic decision 13). A script in quarto-cli copies the five subpaths into `src/resources`, records
  the repo commit, and CI fails if the synced paths differ from that commit. Dev mode,
  `prepare-dist.ts`, the luaunit `LUA_PATH`, `update-pandoc.ts` and the checklist keep working
  unchanged.
- **Contribution flow:** change the repo, then bump the pin in Q1. A direct edit to a synced path
  fails the drift check, and the message says where to edit.
- **Pandoc bumps move to the repo.** The template blocks of `update-pandoc.ts` become the repo\'s
  regenerate script. Whoever bumps pandoc first runs it; the other consumer\'s pin check (plan 01)
  flags any drift.
- **Asymmetry to state plainly:** q2 takes a subtree because it chooses its own prefix; Q1 takes a
  sync because its layout is fixed.

Open: the maintainers\' acceptance; whether the sync tool lives in quarto-cli or the repo; who owns
the drift check\'s message and the pin file; whether a later Q1 layout change would make a subtree
possible.
