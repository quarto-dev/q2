---
title: '07a-1 - Quarto 1 takes the shared repo as subtrees (proof of concept with the seams)'
date: 2026-12-01
description: 'A local, unpushed quarto-cli branch proves that Quarto 1 can take each resource tree from quarto-pandoc-resources as a git subtree at its existing prefix, with its layout, behavior and tests unchanged except for a declared allow-list. It gates the repo''s first push; real adoption (07b) is outside the epic.'
status: draft
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** a local quarto-cli branch, never pushed (07a-1). Real adoption (07b, the last section) is outside the epic.
**Starts when done:** [08b seam consumers](08b-seam-consumers.md), [08c q2 Rust rows](08c-q2-rust-rows.md), [01c identity job](01c-identity-job.md)
**Blocks:** [09](09-gates-and-first-push.md)
**Done when:** steps 1 to 8 (steps 1, 2, 6 and 8 as in [07a-0](07a0-null-seam-rehearsal.md), steps 3, 4, 5 and 7 below) pass on the local branch at the final repo commit, including the `format-typst.ts` line and its negative control (exit 97 without it), the smoke subset with html, revealjs, dashboard, JATS and asciidoc, and every difference on the allow-list. Record the repo SHA the run used and the six split ids (the Gate 4 evidence, as plan 09 specifies).

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 50: Q1\'s `COPYRIGHT` gap is raised in the 07b conversation, and the README says nothing about the relicense.
- 59: The repo ships a Q1-side subtree check.
- 61: Gate evidence is bound to commits.
- 72: The release manifest is a `manifest.json` asset.
- 108: Plan 07a-1 checks that new luaunit files run in Q1.
- 129: `scripts/q1-differential` takes `--q1-patch <name>`.
- 130: The differential allow-list takes only row 11.
- 137: Plan 07a-0 and 07a-1 housekeeping.
- 147: Plan 07a-1 builds on the pin, `cda410214`, not on Q1\'s head.

## Overview

Q1 adopts the shared repo after the seams exist. This plan does not depend on the pruning loop (plans 06a and 06b). Q1 has no host profile, so it runs its current full
list, and its behavior must not change, apart from the allow-list below. The seams land in the repo\'s
public history, and a seam that changes Q1\'s output cannot be unpublished; the repo\'s CI has no Q1
binary and cannot prove Q1-neutrality. So the proof happens before the first push, on a local
quarto-cli branch (07a-1). **07a-1 is a gate** (epic, "Gates before the repo\'s first push"; plan 09). What happens
after, a conversation with Q1\'s maintainers and a real pull request (07b), is outside this epic and
is the user\'s to run. The null-seam half of the proof, run early with the harness and the params blobs, is plan
[07a-0](07a0-null-seam-rehearsal.md).

## What Q1 expects today (verified against v1.11.6, rechecked at v1.12.3 where noted)

- Locations: the filters at `src/resources/filters`, the data directory at
  `src/resources/pandoc/datadir`, the Typst partials at `src/resources/formats/typst/pandoc/quarto`,
  the LaTeX and Beamer partials at `src/resources/formats/{pdf,beamer}/pandoc`. Each is a whole directory
  (verified at v1.12.3: 221, 27, 8, 25 and 24 files); their siblings (`pandoc/highlight-styles`,
  `formats/typst/pandoc/typst.template`, `formats/pdf/pdfjs` and others) are not part of any tree. Q1
  finds the entry point as `resourcePath("filters/main.lua")` (`src/command/render/filters.ts`) and
  `formatResourcePath(to, "pandoc/template.tex")` (`src/format/pdf/format-pdf.ts`, the `formatResourcePath` call: line 275 at the pin, 280 at `07cd4e352`); `resourcePath` is a
  single-root join (`src/core/resources.ts`); its tests set `QUARTO_SHARE_PATH=$QUARTO_ROOT/src/resources`.
- Distribution: `package/src/common/prepare-dist.ts` deletes the copied `share/filters` and rebuilds it from `filtersToInline`
  (lines 280-289: `main`, `pagebreak` in `rmarkdown`, `quarto-init`, `crossref`, `customwriter`, `qmd-reader`, `llms`,
  `leveloneanalysis` in `quarto-internals`) through `buildFilter` (lines 291-303), then copies `modules/` verbatim (305-313).
  `buildFilter` (`package-filters.ts`) strips the `-- [import]...-- [/import]` block and concatenates each imported file in order
  with no scoping. `main`, `crossref` and `quarto-init` are three separate chunks with their own 200-local budgets (measured with
  Q1\'s real `buildFilter` on the inlined chunks: 175 used and 25 spare, 107 used and 93 spare, and 10 used and 190 spare for
  `quarto-init`). The CI `test-bundle` job is the only place the limit shows; its cost was not measured.
- **Q1\'s own pandoc bump workflow touches these paths.** `update-pandoc.ts` (the `[latexOutdir]` and `[beamerOutdir]` entries, lines 294 and 305 at the pin)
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
- Tests: luaunit in `tests/unit-lua/` (four files; three are in `LUA_TESTS`, the fourth runs as a `--lua-filter`), run by `tests/smoke/lua-unit/lua-unit.test.ts` from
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

- The repo\'s CI publishes a split branch per tree and a split tag per release,
  `split/<release>/<tree>` (plan 01b). Each Q1 row
  points at a tag, so all six come from one release. Re-splitting is deterministic (same commit id), and
  `git subtree add` and `pull` at nested prefixes leave sibling files untouched.
- **Commits per update:** Q1\'s tool skips a row whose tree did not change (a re-split of an untouched
  tree gives the same commit id, so there is nothing past the last split). A changed tree costs one
  `git subtree pull --squash`, which is two commits (a squash commit and a merge commit). A filter-only
  change is therefore two commits in Q1; a pandoc bump that touches pdf and beamer is four.
- **Partial pulls** can leave trees at different releases (a pull of only `filters`). Pull all rows from
  one release tag, and have Q1\'s CI check that every prefix\'s last `git-subtree-split` belongs to the
  same release (the repo publishes the release-to-split mapping with the tag: the release\'s `manifest.json`
  asset, decision 72, which `commit-map` accompanies as another asset).
- **Contribution flow:** change the repo, release, pull. Q1\'s existing rule already forbids editing a
  subtree path directly.
- **Pandoc bumps move to the repo, and `update-pandoc.ts` is split, not moved.** The pdf and beamer
  template blocks become the repo\'s regenerate script (plan 01b, `scripts/regenerate-templates`), including
  `document-metadata.latex`, which `update-pandoc.ts` does not write today (hand-maintained in Q1; verified). The
  same function also writes html, revealjs, jats, asciidoc and the typst top-level files, which are outside the
  mirrored trees and stay with Q1. Whoever bumps pandoc first runs the script; the other consumer\'s pin check
  (plan 01b) flags any drift. At Q1\'s head both pin pandoc 3.13 (Q1 pinned 3.10 through v1.12.1), and
  the unmodified pandoc-derived partials are identical across both (verified). The merged procedure is
  in plan 02a.
- **What Q1\'s drift check needs:** the release tag and the repo commit it names, recorded by the subtree
  trailers, plus the release-to-split mapping check above.
- **Asymmetry to state plainly:** q2 takes one subtree because it chooses its own prefix and embeds
  only what it needs; Q1 takes six because its layout is fixed.

## The steps of the proof

On a fresh, full clone of quarto-cli (a clone of the local checkout `external-sources/quarto-cli` is full and current, so it needs
no network; the pin stays `cda410214`), at the commit plan 00 recorded, on a branch that is never pushed, at the final repo commit
(after plans 08b and 08c):

**Step 1.** Add the six rows and add each subtree. Full text in [07a-0](07a0-null-seam-rehearsal.md), step 1;
repeated here with the split refs of the final repo commit.

**Step 2.** Byte identity at the base commit. Full text in [07a-0](07a0-null-seam-rehearsal.md), step 2; the
rerun here uses the final repo commit for step 3.

**Step 3. Seams only.** At the final repo commit, the diff is the seams and the allow-listed changes, and
nothing else, and every difference in Q1\'s output is on the allow-list. The step also writes `Q1-DIFF.md` (a
`git diff --stat` per tree against `cda410214`, plus the hunks grouped into four labeled classes (a hunk gets the first class that fits): **seam** (the loader, contract, profile-discovery and service code plan 03a adds, and the `main.lua` bootstrap hunks), **registry refactor** (a list entry moved into the registry or a bundle split into members, plan 05), **allow-listed output change** (a hunk that an entry of `scripts/q1-differential-allowlist.txt` names) and **repo-added file** (a file Q1 has no counterpart for), and one list of every Q1-side edit outside the six subtrees: the `format-typst.ts` line, the `LUA_TESTS` entries, and the `SUBTREES` rows), which is saved as `09-evidence/Q1-DIFF.md` and attaches to the 07b PR (decision 137), so a
Q1 reviewer has one consumable list of what changed.

**Step 4. luaunit** through `tests/smoke/lua-unit`. There are four files; three run from `LUA_TESTS` and the fourth runs as a `--lua-filter` with
`--data-dir` and a params blob (plan 01b). A check fails the step when a `*.test.lua` file under `tests/unit-lua/` (the `luaunit.lua` library is not a test) is neither in `LUA_TESTS` nor run by its own
`.test.ts` (`tests/timing-for-ci.txt` is regenerated by Q1's `update-test-timing.yml` bot, so this plan neither edits nor checks it; decision 108).

**Step 5. Packaging.** The distribution build (`prepare-dist`) and `test-bundle` pass with the seam\'s locals
recorded under the 200-local limit; the installed layout still has `share/filters/quarto-init/quarto-init.lua`,
`share/filters/crossref/crossref.lua`, `share/filters/qmd-reader.lua` and `share/pandoc/datadir`; the
editor\'s invocation (pandoc with a defaults file loading them) still works.

**Step 6. Smoke subset, differential.** Full text in [07a-0](07a0-null-seam-rehearsal.md), step 6; here with the
seams present, so every difference is on the allow-list below, and the sample includes html, revealjs, dashboard,
JATS and asciidoc.

**Step 7. Extra Typst partial.** `editorial-marks.typ` (plan 08c, row 14) is picked up by `typst-gather.toml`\'s discovery and
`tools/copy-typst-partials.ts` without breaking either. In the scratch Q1, add `"editorial-marks.typ"` to the partial list in `format-typst.ts` (lines 138-144 at the pin, 139-145 at `07cd4e352`) (the 07b change) and check that Q1\'s Typst
output is unchanged (it is only when the guard is glued to the last directive of `definitions.typ`, plan 08c row 14); apply the
declared carry patch (the one-line `format-typst.ts` addition of decision 52, not an allow-list entry) with `scripts/q1-differential --q1-patch format-typst-partials` (decision 129); the negative control is
the same run without the flag, which must fail with exit 97. The null-seam rehearsal (07a-0) adds no files, so only this step can
show the failure.

**Step 8.** Tool behavior. Full text in [07a-0](07a0-null-seam-rehearsal.md), step 8.

## Test specification (first)

- [ ] **No behavior change, except the allow-list.** With no profile, Q1\'s luaunit tests pass and the
  smoke subset above matches before and after, **except** for these intentional changes, each citing its
  source (the epic\'s Q1 bug ledger, or a decision): (1) plan 08a row 11, `citeproc: true` Typst documents
  print `(Borges 1941)` where Q1 printed `\(Borges 1941)` in the `.typ` text (the PDF is unchanged); quarto-cli#15408 (appendix chapters in EPUB gain `epub:type="appendix"`) is stage 2 of row 12, outside this epic (decision 130), so it appears in no differential and not in the allow-list.
- [ ] **Packaging unchanged.** Q1\'s distribution build produces an inlined `share/filters` that
  compiles under the 200-local limit (the seam\'s cost recorded) and renders a smoke document; the
  filters Q1 ships are the same set as before.
- [ ] **Cross-project contract.** `quarto-init.lua`, `crossref.lua` and `qmd-reader.lua` exist at the
  same relative paths and run standalone with the documented `QUARTO_FILTER_PARAMS`; a test
  reproduces the editor\'s invocation (pandoc with a defaults file loading them).
- [ ] **Seams-only diff** at the final commit (07a-1, step 3). The subtree byte identity at the base commit
  (step 2) is in [07a-0](07a0-null-seam-rehearsal.md).
- [ ] **Release consistency.** Every prefix\'s last `git-subtree-split` belongs to the same release tag; the
  repo\'s `scripts/verify-q1-subtrees` (decision 59, reading the release\'s `manifest.json` asset, decision 72) is
  the check, run in the 07a-1 branch after each pull.
- [ ] **New luaunit files run in Q1 (decision 108).** The step 4 check passes on the real tree and fails when a scratch `zz.test.lua` is added to `tests/unit-lua/` without a `LUA_TESTS` entry or its own `.test.ts`; `luaunit.lua` is not flagged.
- [ ] `prepare-dist`, `quarto check` (after `mv src/quarto.ts src/quarto1.ts`, as `test-bundle.yml` does) and
  `validate-bundle` pass locally with the seams (the branch is never pushed, so no Actions job runs), and
  `main.lua` holds exactly one `-- [import]` / `-- [/import]` pair (`buildFilter` strips from the first marker to the
  last, so a second marker in a comment would swallow code).

## Checklist

- [ ] 07a-1 step 3 also writes `Q1-DIFF.md` (a `git diff --stat` per tree against `cda410214`, plus the hunks grouped into the four
  classes that step 3 defines, and one list of every Q1-side edit outside
  the six subtrees: the `format-typst.ts` line, the `LUA_TESTS` entries, and the `SUBTREES` rows) and attaches it to the 07b PR, so a Q1 reviewer has one consumable list of what changed.
- [ ] 07a-1, after plans 08b and 08c: steps 1 to 8 above, including the `format-typst.ts` line and its negative
  control (exit 97 without it), the smoke subset with html, revealjs, dashboard, JATS and asciidoc, and every
  difference on the allow-list.
- [ ] **Head re-check (decision 147).** This plan builds on the pin, `cda410214`. Before the 07b PR, in a scratch clone of Q1\'s current `main`, re-run `prepare-dist`, step 7 and `scripts/verify-q1-subtrees`, and record the Q1 head commit and the result here. Q1\'s TypeScript is moving (the `deno_ral` migration, and `tools/check-runtime-boundary.ts`, which ratchets `Deno.*` use), so any new Q1 TypeScript this plan adds avoids `Deno.*`.
- [ ] Run `scripts/verify-q1-subtrees` on the 07a-1 branch after each pull (it reads a `manifest.json` built locally by `scripts/make-manifest` from the `split-trees` refs, because no release exists yet; decision 137); record the repo SHA 07a-1 ran on and the six split ids that the first release must reproduce (decision 61; plan 10, step 4), and the Gate 4 evidence as plan 09 specifies.

## What the proof builds on, and what it cannot show

- `test-bundle.yml` checks out with `fetch-depth: 0`, then runs `prepare-dist`, `quarto check` and `validate-bundle`;
  `prepare-dist.ts` inlines eight filters, copies `modules/` verbatim and deletes the copied `share/filters` first. Subtrees
  change nothing there, but any repo file under `filters/modules/` ships in Q1\'s dist (benign for `crossref_numbering.lua` and
  `profile_contract.lua`), and the packaged-mode "no profile" path is untested until a real `prepare-dist` output is exercised
  (read, not run). `LUA_TESTS` in `tests/smoke/lua-unit/lua-unit.test.ts` lists three files (`mediabag`, `path`, `typst-css`);
  `quarto-version-repr` runs from its own test; the paths are unchanged with `tests/unit-lua` as a subtree. New luaunit files the
  repo adds under `tests/unit-lua/` do not run in Q1, because `LUA_TESTS` is an explicit list; 07b question 2 says so.
- Q1 is mid-migration off Deno (`dev-docs/runtime-migration/`, about 37 planned PRs); `pull-git-subtree`
  is a Deno `dev-call` and may be rewritten, so 07b\'s "add rows to `SUBTREES`" is a moving target (the
  git semantics stay).
- **Q1-neutrality of the entries Rust pre-empts** (`pre-shortcodes-filter`, `pre-contents-shortcode-filter`,
  `crossref-preprocessTheorems`, `pre-combined-hidden`) cannot be shown by replay, because no q2-rendered input reaches them
  (plans 04a and 04b). `post-render-docx-fixups` is **not** in this list: q2 does reach it, through `fig-alt` (plans 04a and 04b).
  Show the four with Q1\'s own pipeline, where Rust does not pre-empt them.
- **What 07a-1 still cannot show:** the packaged no-profile loader (a real `prepare-dist` plus `validate-bundle` run is already
  shown green at a null seam); Windows and macOS checkouts of squashed subtree content (line endings, long paths for
  `formats/typst/pandoc/quarto/...`); a real GitHub fetch of published tags and the Actions job; Q1\'s full smoke surface (1,614
  `smoke-all` `.qmd` files at head, 348 of them with an engine marker; of the 1,266 without one, 1,096 need neither an extension
  nor TeX, by a heuristic count; an allow-list diff shows only what the chosen fixtures exercise, and row 11 changed 4 of 20 typst
  documents); Q1\'s review of a PR with twelve subtree commits; and behavior with the real filter-repo history shape.

## Feasibility with the seam present (verified unless marked)

- **Readers of the five trees in Q1 at v1.11.6** (`git grep`): `filters.ts` (`filters/main.lua`; line 218 at v1.11.6, 219 at the pin, 220 at `07cd4e352`),
  `pandoc.ts:1021,1029` (`customwriter`, `qmd-reader`), `website-llms.ts:337`,
  `editor-support/crossref.ts:103-110`, `core/resources.ts:88` (`--data-dir pandoc/datadir`),
  `level-one-headings.ts:17`, `normalize.ts:14`; package: `prepare-dist.ts:221-313`,
  `package-filters.ts`, `update-pandoc.ts` (`[latexOutdir]`, `[beamerOutdir]`), `typst-gather.toml:2` (`discover =
  formats/typst/pandoc/quarto`), `tools/copy-typst-partials.ts:3-5`; tests and configuration:
  `tests/smoke/lua-unit` with `tests/unit-lua` (an explicit `LUA_TESTS` list), `.luarc.json`
  (`src/resources/lua-types`, outside the five trees), `.gitattributes` (`src/** text eol=lf`),
  `.github/workflows/test-bundle.yml` and the four `.claude/rules/filters/*.md`. Two filters
  reference paths outside the trees (`lightbox.lua:320-321`, `runemulation.lua:148`; HTML and
  profiling only). None of these moves under per-tree subtrees.
- **The 200-local budget:** 25 spare at v1.11.6, v1.11.7 and v1.12.3 (a replica of `buildFilter` plus `load()`); a `do ... end`
  seam costs nothing. With the prototype seam at head the real `prepare-dist` main chunk uses 167 and has 33 spare (verified; the
  seam frees 8).
- **The profile loader in packaged mode:** with no profile the loader finds no file and does nothing; it
  uses no `package.path`, so Q1\'s document-directory working directory and the `init.lua` require
  wrapper cannot affect it (plan 03a).
- **luaunit:** four files; the fourth (`quarto-version-repr`) runs as a `--lua-filter` with `--data-dir` and
  `QUARTO_FILTER_PARAMS`.

## 07b: real adoption (outside the epic; the user\'s conversation)

These are notes for the user\'s conversation with Quarto 1\'s maintainers, not tasks of this epic:

1. Will they take per-tree subtrees through new `pull-git-subtree` rows, pulled from release tags?
2. Who owns `tests/unit-lua`: the repo (as a sixth subtree), or Q1\'s explicit `LUA_TESTS` list? (New luaunit files the repo adds
   there do not run in Q1 until the list names them.)
3. Can `update-pandoc.ts` be split, with the pdf and beamer template work moving to the repo?
4. Will they accept a behavior-neutral refactor of `main.lua` and the normalize and bundle code into a registry, with
   a profile loader on top (no profile file, no change; proven by the identity test and the differential)?
5. Will they take the one-line addition of `editorial-marks.typ` to the Typst partial list in
   `format-typst.ts` (plan 08c, row 14; it must land with or before the subtree pull, or every Q1 Typst render
   fails)?
6. How do they hold back repo changes they do not want (the pin is a release tag, reviewed in a pull)?
7. Where does the contract live: `dev-docs/cross-project-dependencies.md` and `.claude/rules`, or the
   repo\'s `CONTRACT.md`?
8. Should `quarto-dev/quarto` and `rstudio/rstudio` be told? They read installed paths only, and per-tree
   subtrees leave those paths alone.
9. At which commit or tag is the repo\'s base recorded, and who keeps it current until adoption (the
   repo\'s import script, plan 01b)?
10. Do they accept the allow-listed output changes (the Typst citeproc parenthesis; decision 130 puts the epub appendix mark, quarto-cli#15408, outside the epic)?
11. Where do filter changes land after adoption, and how do Q1 releases pin the repo? The Q1 doc on
    cross-project consumers and the `chore/pandoc-*` bump checklists change.
12. Which `dev-docs` and `.claude/rules` updates are needed, and should Q1\'s agent instructions point at the new repo? These go
    stale: `dev-docs/cross-project-dependencies.md`, `dev-docs/subtree-extensions.md` (it treats subtrees as extensions),
    `dev-docs/update-pandoc-checklist.md`, `llm-docs/lua-filter-bundle-local-limit.md`, `.claude/rules/filters/*.md`,
    `.claude/rules/formats/pandoc-templates.md` and `.claude/skills/updating-pandoc/*`.
13. How are filter fixes backported to Q1 release branches? Q1 backports them (v1.4 carries 34 six-path commits,
    v1.3 five), and after adoption a fix on `main` is a subtree squash that cannot be cherry-picked to `v1.N`.
14. The PR must be merged with a merge commit, not squashed: `pull-git-subtree` finds the last split from the
    trailers in commit bodies. Its evidence would be the byte-identity at the base tag, the differential, and the
    locals (33 spare).
15. Will they fill the empty "exceptions noted below" section of Q1\'s `COPYRIGHT` from the repo\'s `NOTICE`
    (decision 50)? The trees already carry Apache-2.0, ISC-style, public-domain, rxi MIT and pandoc-derived
    (GPL-2.0-or-later or BSD-3-Clause) material, and per-tree subtrees never carry the repo\'s `NOTICE` to Q1. A
    small Q1 PR, independent of the subtree change.

`formats/docx` is in q2\'s hashed share tree but outside the mirrored trees; Q1\'s subtrees do not touch it.
