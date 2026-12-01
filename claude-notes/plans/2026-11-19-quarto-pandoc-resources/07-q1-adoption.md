---
title: '07 - Quarto 1 takes the shared repo as subtrees (proof of concept)'
date: 2026-11-19
date-modified: 2026-11-24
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
  their own 200-local budgets (measured with Q1\'s real `buildFilter` on the inlined chunks, 2026-11-30: 175 used and 25 spare,
  107 used and 93 spare, and 10 used and 190 spare for `quarto-init`). The CI `test-bundle` job is the only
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

- The repo\'s CI publishes a split branch per tree and a split tag per release,
  `split/<release>/<tree>` (plan 01). Each Q1 row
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

## 07a-0: the null-seam rehearsal (ruled 2026-11-24; runs right after plan 01)

The harness is otherwise built last, after weeks of seam work, and its recipe was verified only for typst
and docx at Q1\'s head with Deno 2.7.14 (pin 2.9.8), while Q1 is mid-migration off Deno. So, as soon as
plan 01 has produced the repo, run 07a\'s steps 1, 2, 6 and 8 with **no seam** (six subtrees at the
byte-identical base commit), plus a real `prepare-dist` and `validate-bundle`, which also measures the
200-local budget with Q1\'s real `buildFilter` instead of the replica. It costs about a day, most of it writing
the harness and the differential: a scratch run on 2026-11-30 took under 3 minutes of compute (Q1\'s own
`pull-git-subtree` added the six rows in 11 s under Deno 2.9.8; `prepare-dist` 25.6 s; `validate-bundle` 4.4 s;
typst, docx, html, revealjs and JATS renders 1 to 2.5 s each) and showed the real `prepare-dist` and
`validate-bundle` green with a null seam and the replica of `buildFilter` agreeing with the real one (175 and 107).
Two traps it found: the first run of Q1\'s wrapper in a root whose `package/dist/config/deno-version` does not
equal `configuration`\'s `DENO` re-runs `configure` and downloads Deno and tools (393 MB); and `prepare-dist`
deletes `package/dist/config` ("Cleaning config"), so a root used for both rendering and packaging loses
`dev-config` afterward (rewrite it, or use separate roots; CI\'s `test-bundle.yml` also runs
`mv src/quarto.ts src/quarto1.ts` before `quarto check`). A third trap, found in round 4: a root without
`package/dist/config/dev-config` makes Q1\'s TypeScript call `reconfigureQuarto` (`src/core/devconfig.ts:140-151`),
which runs `configure.sh`, and `configure.sh` repoints the user\'s `~/bin/quarto` symlink (it happened in rounds 3
and 4). The harness writes both `deno-version` and `dev-config` (and copies the wrapper) before the first run, and
never runs `configure.sh`. Q1\'s own smoke runner, `tests/run-tests.sh`, is not usable here: before any test it
configures R (needs `rig`), Python (needs `uv`), Julia (installs and precompiles into `~/.julia`) and TinyTeX
(stops at an update prompt), so the harness renders a deterministic sample of `tests/docs/smoke-all` with the dev
wrapper instead. Add a **files-added** variant: put a dummy module under `filters/modules/` and a dummy Typst partial (named in
a `definitions.typ` reference, as row 14 does) into the subtrees, then render typst, html and docx. Q1 copies
`modules/` wholesale (`prepare-dist.ts`), so the module must be harmless, while the partial must fail without the
`format-typst.ts` list line; this finds any other place where Q1 enumerates files the repo adds (found in
round 3 only by hand, for row 14). Round 4 ran it at Q1\'s head: html and docx render with the dummy module, Typst
fails with exit 97 on the dummy partial, and `typst-gather` (5 skipped, 0 failed) and
`tools/copy-typst-partials.ts` (it names two files) tolerate added files, so the `format-typst.ts` list is the only
place that breaks (verified).

**Round 4 ran 07a\'s whole shape at Q1\'s head** (`cda410214`, a full `git archive`; the round-3 seam rebased onto
head with rows 5, 9, 10, 11 and 14; scratch only). The six subtrees added through Q1\'s own tool are byte-identical
at the null-seam tag; a second run prints "No new commits to merge" six times; a seam release pulls only the two
trees it touches. The differential over 56 fixtures (typst, docx, latex, html, epub, pptx, gfm, revealjs, JATS,
asciidoc, a dashboard, a book in five formats and a filter-and-shortcode extension) is identical in 58 of 59
comparisons, the one difference being row 11 (allow-listed); 99 of 103 outputs of 101 engine-free `smoke-all`
documents are identical and the other 4 differ only in random temp names and a mermaid timestamp. Without the
`format-typst.ts` line every Typst render fails with exit 97. `prepare-dist` (34.8 s), `quarto check` and
`validate-bundle` pass, and the packaged renders equal the dev-mode ones. Two things it found are now in plans 03
and 08: the round-3 default list had lost two head entries, and row 14\'s guard on its own lines changes every
Q1 Typst output. These are rehearsal results; the gate is the run at the end of plan 08. It leaves behind the differential harness (`scripts/q1-differential`) that plans 05, 03 and 08 re-run at their
end (decision 40). The rehearsal\'s real result goes in this plan.

## 07a: the local proof of concept (the gate)

On a fresh, full clone of quarto-cli (the local checkout is shallow and behind), at the commit plan 00
recorded, on a branch that is never pushed:

1. Add six rows to `pull-git-subtree`\'s `SUBTREES` (prefix = the Q1 path; remote = the local repo
   clone; branch or tag = the split ref), `git rm -r` each of the six directories, commit the rows and
   the removals (`git subtree add` requires a clean tree), and run the tool once per row name (it takes exactly
   one name per invocation; verified in round 4) so each is added as a subtree. Without names the tool also processes the two existing rows (`julia-engine`,
   `orange-book`), which fail in a `git archive` scratch for lack of subtree history (verified 2026-11-30).
2. **Byte identity.** At a repo commit equal to Q1\'s trees (the base commit, before any seam), the diff of
   `src/resources` and `tests/unit-lua` against Q1\'s head is empty.
3. **Seams only.** At the final repo commit, the diff is the seams and the allow-listed changes, and
   nothing else, and every difference in Q1\'s output is on the allow-list.
4. **luaunit** through `tests/smoke/lua-unit` (four files; the fourth runs as a `--lua-filter` with `--data-dir` and
   a params blob, plan 01).
5. **Packaging.** The distribution build (`prepare-dist`) and `test-bundle` pass with the seam\'s locals
   recorded under the 200-local limit; the installed layout still has `share/filters/quarto-init/quarto-init.lua`,
   `share/filters/crossref/crossref.lua`, `share/filters/qmd-reader.lua` and `share/pandoc/datadir`; the
   editor\'s invocation (pandoc with a defaults file loading them) still works.
6. **Smoke subset, differential.** A before and after render in a real Q1 dev build, using the recipe in
   plan 08, "Evidence": docx, typst, pptx, callouts, crossrefs, books and TeX, **plus html, revealjs,
   dashboard, JATS and asciidoc samples** (the seams reach members that only run in those formats:
   `bootstrap_panel_*`, `line_numbers`, `responsive`, `reveal` and the `finalize-*` bundles, and the key
   order across `combineFilters` keys can change in a rebuild; Q1 uses HTML most; take them from Q1\'s
   engine-free smoke documents, rendered by the harness\'s sampler, not `tests/run-tests.sh`), byte-compared with `SOURCE_DATE_EPOCH` (epub normalized; docx and pptx need
   the share root at the same absolute path or normalized, because callout icons put it into `descr`), every
   difference on the allow-list. `scripts/q1-differential` names its normalizers (random temporary-directory names
   and the mermaid timestamp, the 4 of 103 rehearsal outputs that differed for those reasons alone) and its sample
   rule (a fixed list of fixture paths checked into the harness, not a random draw), so the gate is a command with
   a pass or fail, not a judgment.
7. **Extra Typst partial.** `editorial-marks.typ` (plan 08, row 14) is picked up by `typst-gather.toml`\'s
   discovery and `tools/copy-typst-partials.ts` without breaking either. In the scratch Q1, add
   `"editorial-marks.typ"` to the partial list at `format-typst.ts:134-142` (the 07b change, ruled 2026-11-30) and
   check that Q1\'s Typst output is unchanged (it is only when the guard is glued to the last directive of
   `definitions.typ`, plan 08 row 14); first render without that line as a negative control, which must
   fail with exit 97. The null-seam rehearsal (07a-0) adds no files, so only this step can show the failure.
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
- [ ] **Release consistency.** Every prefix\'s last `git-subtree-split` belongs to the same release tag; the
  repo\'s `scripts/verify-q1-subtrees` (decision 59) is the check, run in the 07a branch after each pull.
- [ ] `prepare-dist`, `quarto check` (after `mv src/quarto.ts src/quarto1.ts`, as `test-bundle.yml` does) and `validate-bundle` pass locally (the branch is never pushed, so no Actions job runs), and `main.lua` holds exactly one `-- [import]` / `-- [/import]` pair (`buildFilter` strips from the first marker to the last, so a second marker in a comment would swallow code).

## Checklist

- [ ] 07a-0, right after plan 01: steps 1, 2, 6 and 8 with no seam, a real `prepare-dist` and `validate-bundle`, and the
  200-local measurement; record the result in this plan.
- [ ] **Capture the Q1 params blobs** (decision 67, moved from plan 00): from the Q1 dev tree 07a-0 prepares
  (a fake root built from `git archive cda410214`, a full archive, with the wrapper copied, `deno-version` and `dev-config` written, `QUARTO_NO_TYPECHECK=1` and `QUARTO_PANDOC` set to `scripts/pandoc-capture.sh` with `PANDOC_CAPTURE_REAL` naming pandoc 3.13, as the traps above describe; never the checkout\'s own `package/dist`, whose working tree is an older commit with Deno v2.7.14; a wrong version downloads 393 MB and a missing dev config runs `configure.sh`, which repoints `~/bin/quarto`, so follow the traps
  above), render a one-line document per format (typst, html, docx, latex) with `QUARTO_PANDOC` pointed at q2\'s
  `scripts/pandoc-capture.sh`, read `QUARTO_FILTER_PARAMS` from the captured `env.txt`, scrub the path-valued keys
  (`quarto-cli-path`, `quarto-environment.paths.TinyTexBinDir` and any other absolute path) because the file lands in
  a public repo, and hand the four base64 files to plan 01 as `scripts/ci/q1-params-<format>.b64`. Done when, for each format, (a) the identity dump of Q1\'s own `main.lua` with the blob lists the same 94 entries as the head list, (b) `grep -F` for `$HOME`, `/Users/`, `/private/` and `/tmp/` finds nothing in the decoded JSON, and (c) the scrubbed blob produces the same dump as the unscrubbed one. A decoded, non-empty dump is not enough: it is satisfied by a blob that lacks the conditional keys. Name the document that produces each format\'s keys (the typst and latex keys need a document that sets them).
- [ ] The files-added variant (a dummy module and a dummy Typst partial) and its result.
- [ ] Build the differential harness and hand it to plan 01 to commit as `scripts/q1-differential`; plans 05, 03 and
  08 each re-run it at their end (decision 40) and record the result in their own notes.
- [ ] 07a step 3 also writes `Q1-DIFF.md` (a `git diff --stat` per tree against `cda410214` plus one line per hunk class) and attaches it to the 07b PR, so a Q1 reviewer has one consumable list of what changed.
- [ ] 07a, after plan 08: steps 1 to 8 above, including the `format-typst.ts` line and its negative control (exit
  97 without it), the smoke subset with html, revealjs, dashboard, JATS and asciidoc, and every difference on the
  allow-list.
- [ ] Run `scripts/verify-q1-subtrees` on the 07a branch and record the repo SHA 07a ran on and the six split ids
  that the first release must reproduce (decision 61; epic, "Landing" step 4).

## What the 2026-11-24 review verified about Q1\'s tool and the local proof

Run in scratch repos with a bash port of `pullSubtree()` (same git calls, same order; the real
`cmd.ts` imports cliffy from deno.land and needs Q1\'s import map and a network cache, and it is
byte-identical at `origin/main` and in the local checkout). Six `git subtree add`s at the real prefixes
gave six trees byte-identical to `git archive cda410214`, and `diff -r` was empty for each.

- A second run of a release prints "No new commits" for all six rows; a one-tree change pulls one row; a
  pdf-plus-beamer change pulls two (four commits, as stated above). `git fetch` of annotated,
  lightweight, unqualified and `refs/tags/...` names all work, including multi-slash names. A split from
  a fresh clone gives the same commit id as one in place, and an unchanged tree gets the **same** commit
  for two releases, so a recorded `git-subtree-split` sha can belong to several releases. The release
  consistency check therefore reads: there exists a release R such that every prefix\'s recorded sha
  equals that release\'s split tag for the tree (`git ls-remote origin 'refs/tags/split/*'` supplies the
  data in one call; the tags are `split/<release>/<tree>`, ruled in plan 01).
- Quirks of the tool at head: after an add it sets `lastSplit = FETCH_HEAD^` (the tip\'s parent), so it
  runs one extra no-op pull (harmless); if the fetched tip is a **root** commit, `rev-parse FETCH_HEAD^`
  fails and the row is reported failed after the add was committed, so every split tip must have a parent
  (true for the real filter-repo history, where every tree has many commits; a one-commit scratch history
  hit it); a pull to an **older** tag than the last split is silently skipped, so a rollback is by hand;
  `git subtree pull` takes no `-m`.
- A row bumped to a split of the same release made with another `git-filter-repo` build pulls with no error, though
  `findLastSplit`\'s commit is not an ancestor of the new tip: the tool never checks ancestry, and a squash pull
  applies only the tree difference, so no split history is duplicated. The pdf row gained an empty squash-and-merge
  pair; the beamer row, whose 2.45.0 tree lacks 20 files, deleted them with no conflict and exit 0 (spike item 7,
  verified 2026-12-01). Plan 01\'s tree assertion at publish and its re-split guard prevent this. The
  release-consistency check above flags the mixed state only because the re-split carried another tag name; a wrong
  tree published under the release\'s own name would pass it. On the Q1 side, the repo\'s
  `scripts/verify-q1-subtrees` (decision 59) covers these traps after a pull: it compares each prefix\'s tree id with
  the release manifest (a wrong tree, a partial pull), requires all six rows from one release, and refuses a
  rollback that the pull tool skips silently. `CONTRACT.md`\'s Q1 pull runbook carries the written rules (merge
  commits only: never squash-merge or rebase the pull\'s PR; the tool\'s own `--squash` pull is expected).
- `findLastSplit` reads trailers from the commit bodies, so a PR **squash-merge** that drops them makes
  the tool try `subtree add` again. Q1\'s history uses merge commits for subtree updates today, so it
  works, but it is a standing constraint for 07b (alongside "do not rebase").
- `test-bundle.yml` checks out with `fetch-depth: 0`, then runs `prepare-dist`, `quarto check` and
  `validate-bundle`; `prepare-dist.ts` inlines eight filters, copies `modules/` verbatim and deletes the
  copied `share/filters` first. Subtrees change nothing there, but any repo file under `filters/modules/`
  ships in Q1\'s dist (benign for `crossref_numbering.lua` and `profile_contract.lua`), and the
  packaged-mode "no profile" path is untested until a real `prepare-dist` output is exercised (read, not
  run). `LUA_TESTS` in `tests/smoke/lua-unit/lua-unit.test.ts` lists three files (`mediabag`, `path`,
  `typst-css`); `quarto-version-repr` runs from its own test; the paths are unchanged with
  `tests/unit-lua` as a subtree.
- **Q1 smoke recipe at Q1\'s head works** (about 1 s per render; setup costs 1.7 s for
  `git archive cda410214 src configuration version.txt`, 74 MB): copy (not symlink) the dev tree\'s
  `package/dist/bin/quarto` wrapper into a fake root so `QUARTO_ROOT` is the fake root; symlink the dev
  tree\'s `package/dist/bin/deno_cache` and `tools`; write `package/dist/config/deno-version`
  (`v2.9.8`) and `package/dist/config/dev-config` (the md5s of the wrapper and of `src/import_map.json`,
  from head\'s `configuration`) so Q1 does not try to run `configure.sh`; set `QUARTO_NO_TYPECHECK=1`,
  `QUARTO_PANDOC=<pandoc 3.13>` and `SOURCE_DATE_EPOCH`. The recipe depends on the dev tree\'s older `deno_cache`
  and Deno 2.7.14 with `deno-version` holding the text `v2.9.8`; with a partial archive (`src` only) and a
  `deno_cache` that Q1\'s own `configure` created under 2.9.8 it fails (`npm package not found in cache: "acorn",
  --cached-only`, verified 2026-11-30). With a full-repo archive and a fresh `configure` it works. The harness uses the second (full archive, fresh `configure`), because only it works on another machine. 07a-0 therefore needs: Deno at the version Q1\'s `configuration` names (v2.9.8), network for the Deno, npm and tool downloads, pandoc 3.13 on `PATH`, `git-filter-repo` 2.47.0 (`pipx install git-filter-repo==2.47.0`; the repo\'s split asserts that build), about 1 GB of disk, and a full clone of Q1 (the `external-sources/` checkout is shallow). `scripts/q1-differential` takes `--q1-root` and prints the Deno, pandoc and Q1 commit ids as the first lines of its report, so a gate run is attributable. `quarto render --to typst` and `--to docx`
  succeeded at head\'s TypeScript and filters (Deno 2.7.14 rather than the pinned 2.9.8; head\'s remote
  imports were all in the dev tree\'s `deno_cache`). A second fake root whose `src/resources/filters`
  came from the subtree-built scratch repo rendered the same `.typ` (identical md5), so a before/after
  differential is meaningful. Plan 08\'s "Environment recipe" gets this head variant.
- Q1 is mid-migration off Deno (`dev-docs/runtime-migration/`, about 37 planned PRs); `pull-git-subtree`
  is a Deno `dev-call` and may be rewritten, so 07b\'s "add rows to `SUBTREES`" is a moving target (the
  git semantics stay).
- **Q1-neutrality of the entries Rust pre-empts** (`pre-shortcodes-filter`,
  `pre-contents-shortcode-filter`, `crossref-preprocessTheorems`, `pre-combined-hidden`) cannot be shown by
  replay, because no q2-rendered input reaches them (plan 04, rulings of 2026-11-24).
  `post-render-docx-fixups` is **not** in this list: q2 does reach it, through `fig-alt` (plan 04). Show the
  four with Q1\'s own pipeline, where Rust does not pre-empt them.
- **What 07a still cannot show:** the packaged no-profile loader (a real `prepare-dist` plus `validate-bundle` run
  is already shown green at a null seam, 2026-11-30); Windows and macOS checkouts of squashed subtree content (line endings, long paths for
  `formats/typst/pandoc/quarto/...`); a real GitHub fetch of published tags and the Actions job; Q1\'s full
  smoke surface (1,614 `smoke-all` `.qmd` files at head, 348 of them with an engine marker; of the 1,266 without one,
  1,096 need neither an extension nor TeX, by a heuristic count in round 4; an allow-list diff shows
  only what the chosen fixtures exercise, and row 11 changed 4 of 20 typst documents); Q1\'s review of a PR
  with twelve subtree commits; and behavior with the real filter-repo history shape.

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
  `load()`); a `do ... end` seam costs nothing. With the round-3 seam at head the real `prepare-dist` main chunk
  uses 167 and has 33 spare (verified in round 4; the seam frees 8).
- **The profile loader in packaged mode:** with no profile the loader finds no file and does nothing; it
  uses no `package.path`, so Q1\'s document-directory working directory and the `init.lua` require
  wrapper cannot affect it (plan 03).
- **luaunit:** four files; the fourth (`quarto-version-repr`) runs as a `--lua-filter` with `--data-dir` and
  `QUARTO_FILTER_PARAMS`.

## 07b: real adoption (outside the epic; the user\'s conversation)

These are notes for the user\'s conversation with Quarto 1\'s maintainers, not tasks of this epic:

1. Will they take per-tree subtrees through new `pull-git-subtree` rows, pulled from release tags?
2. Who owns `tests/unit-lua`: the repo (as a sixth subtree), or Q1\'s explicit `LUA_TESTS` list?
3. Can `update-pandoc.ts` be split, with the pdf and beamer template work moving to the repo?
4. Will they accept a behavior-neutral loader seam in `main.lua` (a file looked up next to it; no file,
   no change)?
5. Will they take the one-line addition of `editorial-marks.typ` to the Typst partial list in
   `format-typst.ts` (plan 08, row 14; it must land with or before the subtree pull, or every Q1 Typst render
   fails)?
6. How do they hold back repo changes they do not want (the pin is a release tag, reviewed in a pull)?
7. Where does the contract live: `dev-docs/cross-project-dependencies.md` and `.claude/rules`, or the
   repo\'s `CONTRACT.md`?
8. Should `quarto-dev/quarto` and `rstudio/rstudio` be told? They read installed paths only, and per-tree
   subtrees leave those paths alone.
9. At which commit or tag is the repo\'s base recorded, and who keeps it current until adoption (the
   repo\'s import script, plan 01)?
10. Do they accept the allow-listed output changes (the Typst citeproc parenthesis; the epub appendix
    mark, quarto-cli#15408)?
11. Where do filter changes land after adoption, and how do Q1 releases pin the repo? The Q1 doc on
    cross-project consumers and the `chore/pandoc-*` bump checklists change.
12. Which `dev-docs` and `.claude/rules` updates are needed, and should Q1\'s agent instructions point at
    the new repo? Round 4 found these go stale: `dev-docs/cross-project-dependencies.md`,
    `dev-docs/subtree-extensions.md` (it treats subtrees as extensions), `dev-docs/update-pandoc-checklist.md`,
    `llm-docs/lua-filter-bundle-local-limit.md`, `.claude/rules/filters/*.md`,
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
