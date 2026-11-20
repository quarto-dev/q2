---
title: 'Epic: Shared pandoc resources repo for Quarto 1 and Quarto 2'
date: 2026-11-19
description: 'Moves the Quarto 1 Lua filters, the pandoc data directory, and the Typst template partials into quarto-dev/quarto-pandoc-resources, consumed by both implementations through separate filter assemblies, with q2 adopting it first.'
status: draft  # Shape draft from the 2026-11-19 planning session; the per-filter decisions are deliberately open.
---

**Date:** 2026-11-19
**Repo:** [quarto-dev/quarto-pandoc-resources](https://github.com/quarto-dev/quarto-pandoc-resources) (public, MIT, empty as of this writing)
**Related:** [`../designs/pandoc-hybrid-architecture.md`](../designs/pandoc-hybrid-architecture.md), [`2026-08-20-pandoc-hybrid-epic.md`](2026-08-20-pandoc-hybrid-epic.md), [`../research/2026-07-09-q1-filter-catalog.md`](../research/2026-07-09-q1-filter-catalog.md), [`../research/2026-10-05-q1-lua-filter-survey.md`](../research/2026-10-05-q1-lua-filter-survey.md)

This epic spans three repositories (q2, the new `quarto-pandoc-resources`, and
`quarto-dev/quarto-cli`). It is planned here, in one place. Work in each repo has its own child
plan in the subdirectory [`2026-11-19-quarto-pandoc-resources/`](2026-11-19-quarto-pandoc-resources/)
(see "Phases and child plans" below), and each child plan says which repo it changes.

## Goal

Quarto 1 (q1, TypeScript) and Quarto 2 (q2, this repo) both run Quarto 1's Lua filter stack inside
pandoc for non-HTML output. Today q2 holds a vendored, patched copy and runs the whole Q1 filter
chain, neutralizing individual pieces with gate parameters when they collide with q2's Rust
front-end. The goal is:

1. One source of truth for the filters, the pandoc data directory, and the Typst template
   partials, in its own repo, that both q1 and q2 consume.
2. Each implementation names exactly the filters it runs, as an ordered list (an *assembly*),
   instead of one flat chain controlled by flags. q1's assembly stays the full current list; q2's
   shrinks to what q2 needs.
3. q2 adopts the repo first. q1 adoption comes after the assembly seam exists, and it must leave
   q1's behavior and tests unchanged.

## How this started

A session named `principled-lua-pipeline` (Oct 4-5, 2026) asked whether q2 runs all of Q1's Lua
filters and disables pieces, or runs only the back-end ("post-quarto", format-specific) ones. That
session is archived in agentsview (`~/.agentsview/sessions.db`; session id
`b2e89931-61c0-41a9-83ac-4b152e0d7a97`, 127 messages). Its original `.jsonl` is no longer in
`~/.claude/projects/`, so agentsview's SQLite copy is the only record. The session produced a
static audit, a registry spike, a trace commit, and a 92-entry survey, but it ended before any plan
was written. This epic is that missing plan. The 2026-11-19 session recovered the conversation,
re-verified what it could, and wrote this plan set.

What that session found, in one paragraph: q2 runs Q1's entire `main.lua` chain
(`init, shim, normalize, quarto-pre, crossref, layout, quarto-post, finalize`) and neutralizes
pieces through `QUARTO_FILTER_PARAMS` and a few patches. The real cut between front-end and
back-end work lives on the Rust side (the B1-B4 buckets of the hybrid design), not in the Lua
assembly. A 92-entry survey then found that the cut is not a single line: the tail of the list is
clean back-end work, but the pre and init groups mix front-end and back-end entries. The details are
in the research stubs and the survey note linked below.

## Current state (2026-11-19)

- **New repo:** `quarto-dev/quarto-pandoc-resources` exists, public, with no commits, no README, no
  license file. It was created as `quarto-lua-filters` and renamed the same day because the repo
  will hold more than Lua. Local clone: `~/src/quarto-pandoc-resources`, linked as
  `external-sources/quarto-pandoc-resources` in the main q2 checkout.
- **License:** MIT, matching Quarto 1 since 2023-11-15 (commit `28cdb28f9`, "mit license") and q2.
  q2's `resources/vendored.toml` and the filters README wrongly said GPL-2.0 for the Quarto-derived
  assets; the correction is in this branch (see "Branch and worktree state" and
  [the license note](2026-11-19-quarto-pandoc-resources/research-license-and-notices.md)).
- **Trace foundation (merged):** PR [#1271](https://github.com/quarto-dev/q2/pull/1271) records the
  exact pandoc invocation (input AST, decoded filter params, argv) in the pipeline trace. It is the
  first piece of [child plan 04](2026-11-19-quarto-pandoc-resources/04-replay-oracle.md). It merged
  on 2026-11-19 at 21:58 UTC as `0ac753bd8` with every check green (verified with `gh pr view`,
  2026-11-20). This branch does not contain it yet (it forked from `f9936b08d`); it arrives when `feature/tex-output` is rebased onto
  `main` (the planning assumption, decision 11).
- **Planning baseline (decided 2026-11-20):** this epic lands after the TeX-output epic
  (`feature/tex-output`, worktree `.worktrees/workspace-2`). Plan against that integration branch,
  not against `main`, and rebase this epic onto it before any q2-side work starts. That epic adds
  resources in this epic\'s scope; see "Scope addition from the TeX epic" below.
- **Spike (throwaway):** branch `spike/filter-registry` (local only, worktree
  `.worktrees/spike-filter-registry`) proves that a filter registry plus an assembly list
  reproduces Q1's pipeline exactly. Commits: `67b5eac4c` (trace, superseded by PR #1271),
  `58f53899e` (registry and `q2-assembly.lua`), `6fc1a7274` and `f58d591b0` (research, now copied
  into this branch).
- **Survey research:** committed on this branch under
  `claude-notes/research/2026-10-05-q1-lua-filter-survey*`. It is unverified model output; see
  [the verification-status note](2026-11-19-quarto-pandoc-resources/research-survey-spot-check.md).

## Branch and worktree state

| Thing | Where |
|---|---|
| Integration branch for this epic | `feature/quarto-pandoc-resources`, worktree `.worktrees/workspace-1` (planning baseline is `feature/tex-output`, which this epic lands after) |
| Uncommitted on that branch | the license-label edits (`resources/vendored.toml`, `resources/pandoc-filters/README.md`), the copied survey research, and these plans |
| Trace PR branch | `feature/pandoc-invocation-trace` (remote), worktree `.worktrees/pandoc-invocation-trace`, PR #1271 |
| Spike branch | `spike/filter-registry`, worktree `.worktrees/spike-filter-registry`, never pushed |
| New repo clone | `~/src/quarto-pandoc-resources` (empty) |

Nothing from this epic has been pushed except PR #1271. The epic's first pushes need the user's
permission, as always.

## Decisions made

These were settled with the user on 2026-11-19. The reasons are recorded so a later session does
not re-litigate them.

1. **Repo name `quarto-pandoc-resources`.** It names what the repo holds (the resources Quarto
   feeds to pandoc) and stays accurate for q1, where the filters run the whole pipeline, and for
   q2, where they are only the back end. Names with "shared" or "core" were rejected as too vague.
2. **Scope: all three trees**, mirroring Q1's `src/resources/` paths: `filters/`,
   `pandoc/datadir/`, and the Typst partials (Q1 path `formats/typst/pandoc/quarto/`). The Lua and
   the Typst partials pin the same `@preview` Typst package versions, so splitting them would force
   a cross-repo agreement check. Consequence to resolve in child plans 01 and 02: q2 calls its copy
   `typst-template/`, so mirroring Q1 changes q2's path.
3. **License MIT.**
4. **q2 consumes the repo through a git subtree synced by an xtask**, following the
   `extension-subtrees` precedent (`cargo xtask pull-extension-subtree`). `include_dir!` needs the
   files in the q2 tree, and the build-reproducibility rule forbids reading `external-sources/`, so
   submodules do not fit. How q1 consumes the repo is decided in child plan 07.
5. **History:** build the repo with `git filter-repo` on Q1's `src/resources/filters` (and the
   other two paths) to keep blame. The repo is public, so history is hard to rewrite after the
   first push.
6. **Compatibility constraint:** `main.lua`, `quarto-init.lua`, `crossref.lua`, and
   `qmd-reader.lua` keep their paths, and the `QUARTO_FILTER_PARAMS` protocol is unchanged. Q1's
   own docs call these a de facto public API (see "Constraints discovered").
7. **Trace additions are separate commits.** Any further trace data the replay work needs goes in
   its own foundational, cherry-pickable commits, never mixed with spike edits. The first one is
   PR #1271.
8. **Spike work is throwaway.** The registry spike and the pruning loop run on branches that are
   cherry-picked from later; only durable infrastructure lands as its own commits.
9. **No per-filter decisions in this planning round.** See the next section.
10. **Rename q2\'s template directories to Q1\'s paths** (decided 2026-11-20, conditional on
    helping this effort). `typst-template/`, `latex-template/` and `beamer-template/` move to the
    repo paths `formats/typst/pandoc/quarto/`, `formats/pdf/pandoc/` and
    `formats/beamer/pandoc/`. None of the three is in `share_tree_version` (the share tree hashes
    only `filters/`, `pandoc/datadir/` and `formats/docx`; verified in `share.rs`), so the rename
    changes no request golden. It changes the `include_dir!` paths, the README, the lints and the
    registry entry (plan 02).
11. **Planning baseline is `feature/tex-output`.** This epic lands after it (2026-11-20). This
    branch is rebased onto it (2026-11-20). `feature/tex-output` does not contain PR #1271 today, but
    that epic will be rebased onto `main`, which has it, so plan 04 may assume the trace
    foundation is in the baseline (user, 2026-11-20).
13. **The repo mirrors Q1\'s `src/resources/` exactly, reference copies included** (decided
    2026-11-20). Q1 uses `latex.template`, `latex.common` and `beamer.template` for a manual review
    when pandoc bumps (`dev-docs/update-pandoc-checklist.md`; `update-pandoc.ts` generates them),
    so they stay. q2 embeds the directories as they are and skips a named list of reference copies
    at stage time; q2\'s manifest tests change from "absent" to "present and ignored". q2 consumes
    the repo as a subtree. Q1 adopts through a path-preserving sync into `src/resources`, not a
    subtree (plan 07). Whether Q1\'s maintainers accept that is left open.
14. **One host profile; land in the repo, Q1 adopts** (decided 2026-11-20). A single
    `param("quarto-profile")` module carries the assembly and the services. The seams land in the
    shared repo and Q1 adopts them through plan 07, so every patch landing there must pass the
    Q1-safe check in plan 08.
12. **q2 owns its assembly and its shim; the shared repo gets one generic seam** (decided
    2026-11-20; details in plan 03, "Decided design"). `main.lua` selects an assembly by
    `param("quarto-assembly")` and `require`s it; with no param, Q1\'s concatenation runs
    unchanged. q2\'s `assembly.lua`, `quarto2-shim.lua`, the probe and `crossref_numbering.lua`
    live in a q2-only overlay directory that `share_tree_entries()` collects as a fourth
    `include_dir!` under logical `filters/` paths. The overlay is hashed into `share_tree_version`
    by construction.

## Decisions deliberately not made

The user wants to understand these before deciding, and will review them in independent sessions.
This plan set records the facts and the questions, not answers.

- **Which individual filters q2 keeps, drops, ports to Rust, or hosts in a pampa Lua stage.** The
  survey's "Tier 2" list (front-end features that only Lua implements today) is recorded in
  [research-tier2-front-end-features.md](2026-11-19-quarto-pandoc-resources/research-tier2-front-end-features.md)
  without destinations.
- **Subfloat support itself is out of scope.** It is tracked outside this epic by `bd-plcqhfcn` and
  the draft plan `2026-11-09-subfloat-parity-draft.md` (on `origin/main`). This epic only has to
  keep the shared Lua filters compatible with a future Rust parent model: no per-filter decision
  may drop an entry that reads `float.parent_id`, `has_subfloats` or `ref-parent`. See
  [research-subfloat-numbering-gap.md](2026-11-19-quarto-pandoc-resources/research-subfloat-numbering-gap.md).
- **CI scope in the new repo** (question 6 of the review). Recommendation on file: luaunit tests
  plus a registry-classification lint there, Q1 smoke tests only in quarto-cli CI at adoption time.
  Not yet agreed.
- **How each q2 patch becomes an extension point** (plan 08). Direction decided: every patch should
  work unchanged in Q1 and Q2, with the shared repo leaving the open points and q2 filling them in.
  Mechanism choices (a single host-profile module, a services registry, the shape of the accessors)
  are open.
- Everything under "Open design questions" in each child plan.

## Scope addition from the TeX epic

The TeX-output epic (`feature/tex-output`, `.worktrees/workspace-2`) vendors two more template
trees into `resources/pandoc-filters/` and records them in the same `pandoc-filters` registry
entry (verified 2026-11-20 from `git diff main...HEAD -- resources/`):

| Tree | Q1 source | Files |
|---|---|---|
| `latex-template/` (+ `latex-template.sha256`) | `src/resources/formats/pdf/pandoc/` | 23, unmodified |
| `beamer-template/` (+ `beamer-template.sha256`) | `src/resources/formats/beamer/pandoc/` | 22, unmodified |

So the epic\'s "all three trees" is now five: `filters/`, `pandoc/datadir/`, and three template
trees. Consequences, carried into plans 01, 02 and 03:

- The seven (pdf) and six (beamer) `.latex` partials override Pandoc\'s built-in partials by name,
  so they track Pandoc\'s own template at `PANDOC_PIN`, not only quarto-cli. A refresh follows a
  pandoc bump, and the new repo\'s README and CI must say so.
- The TeX branch edits the one `pandoc-filters` registry entry (two upstream paths, two guards,
  notes). Plan 02\'s registry rewrite starts from that version.
- New gates for byte-identity: `latex_template_manifest` and `beamer_template_manifest`.
- `resources/tex-fixup-source/` is a README only (no bytes). It pins the Q1 TypeScript
  (`format-pdf.ts`, `output-tex.ts`) that `crates/quarto-core/src/tex_fixup/` ports. It pairs
  Lua markers in `filters/` with a Rust text pass, so a filter change in the new repo can break
  one half of a marker pair. Plan 03\'s ordering invariants should name it. The code stays in q2.
- **Correction (2026-11-20):** the patch inventory called the `#14913` patches upstream backports.
  That PR is **closed**, not merged (plan 08). They are q2-carried and are the first design target.
- **Resolved 2026-11-20 (decision 13). Mirroring Q1\'s template paths needs care.** Q1\'s `formats/pdf/pandoc/` holds 25 files and
  `formats/beamer/pandoc/` 24, including the reference copies `latex.template`, `latex.common` and
  `beamer.template`. q2\'s manifest tests assert those are absent and that each tree has exactly 23
  or 22 files and is flat, and `include_dir!` has no exclude (inferred). So the shared repo either
  omits the reference copies or q2\'s embed and tests change.
- The TeX branch changed no Lua under `filters/`, `pandoc/` or `typst-template/`, so the patch
  inventory is unaffected. It did find that only the vendored `init.lua` has
  `quarto.paths.tinytex_bin_dir()`; pampa\'s `quarto.paths` has only `typst()`.

## Shape of the target

- **Repo layout** (decided direction, details in plan 01): `filters/`, `pandoc/datadir/`, and the
  Typst partials at their Q1 paths, plus the new assembly files. Filters keep their Q1 names.
- **Registry and assembly** (plan 03): `main.lua` stays the entry point. The filter groups publish
  every named entry in a registry; an assembly is an ordered list of registry names. The default
  assembly is Q1's current list. q2 selects its own. An unclassified registry name fails a test.
- **Consumption:** q2 through a subtree (plan 02); q1 through a mechanism decided in plan 07.
- **q2's assembly** starts equal to Q1's and shrinks only through the evidence-gated loop in
  plan 06, never by hand-deleting names.

## Constraints discovered

Each of these shapes the child plans. "Verified" means checked against code in the 2026-11-19
session; "inferred" means deduced from reading and not tested.

- **Q1 packages a fixed subset, inlined into one file.** `package/src/common/prepare-dist.ts`
  deletes the copied `share/filters` and rebuilds it from a fixed list (`filtersToInline`:
  `main, pagebreak, quarto-init, crossref, customwriter, qmd-reader, llms, leveloneanalysis`) plus
  the `modules/` directory. `buildFilter` (`package-filters.ts`) parses the `-- [import]` block at
  the top of `main.lua` and textually concatenates every listed file. Verified (read in quarto-cli
  at v1.11.6).
- **The 200-local-variable limit.** Because the inlined bundle is one Lua chunk, the sum of
  top-level `local` declarations across all inlined files must stay at or under 200. Q1's
  `llm-docs/lua-filter-bundle-local-limit.md` measured 199 on 2026-07-16, and the limit has been
  tripped before. New files imported into the bundle (for example assembly files) spend this
  budget. **Correction (2026-11-20, measured):** the 199 figure is branch-specific. The doc
  measured `chore/pandoc-3.10` at a commit that is not in the local clone, and the doc is the same
  at v1.11.6 and at Q1 `main`. Inlining Q1 v1.11.6\'s `main.lua` with a copy of `buildFilter` gives
  175 locals (25 spare). Inlining **q2\'s patched** `main.lua` fails with "too many local variables
  (limit is 200)", because `quarto2-shim.lua` (27 top-level locals) is imported at `main.lua:212`.
  Q1 inlines three separate chunks (`main` 175, `crossref` 107, `quarto-init` at most 50), each with
  its own budget. The shim therefore cannot sit in Q1\'s `-- [import]` list; it can only load by
  `require` from `modules/`, or stay in q2.
- **Therefore `dofile` of an assembly file would not survive Q1's packaging.** The spike loaded
  `q2-assembly.lua` with `dofile(path .. ...)`, which works in dev mode but not in the inlined
  bundle, where only files in the `-- [import]` list exist. Verified from the Q1 code
  (`prepare-dist.ts` wipes `share/filters` and rebuilds it from `filtersToInline` plus `modules/`);
  not run against a real package build. Plan 03 must
  settle how an assembly is selected and loaded so that it works both in a source tree and in the
  inlined single file.
- **Standalone consumers outside Q1.** `quarto-dev/quarto` (the visual editor,
  `packages/editor-server/src/core/xref.ts`) and `rstudio/rstudio`
  (`SessionQuartoXRefs.cpp`) run pandoc directly against the installed share tree, loading
  `quarto-init.lua`, `crossref.lua`, and `qmd-reader.lua` with
  `QUARTO_FILTER_PARAMS = {crossref-index-file, crossref-input-type: qmd}`. Renaming or moving those
  files, or dropping them from the inline list, breaks both. Verified (Q1's
  `dev-docs/cross-project-dependencies.md`).
- **Two filters reach outside their directory.** `layout/lightbox.lua` references
  `../formats/html/glightbox/...` and `ast/runemulation.lua` references
  `tools/profiler/convert-to-perfetto.ts`. Verified by grep; whether either matters for the
  non-HTML assemblies is not analyzed.
- **User-filter entry points live in the filter list.** Q1 splices user filters into `main.lua`\'s
  single list at the named markers (`pre-quarto`, `post-render`, and so on) with `table.insert`;
  q2 empties the entry points (`quarto-filters: { entryPoints: [] }`) because it runs user filters
  in Rust. An assembly mechanism must keep the markers for q1. Verified in q1's
  `.claude/rules/filters/overview.md` and by q2's `params.rs`.
- **Q1 overrides the global `error`.** `common/log.lua` redefines `error(message, offset)` as a
  logger that writes to stderr and does not throw, so new assembly code must use
  `assert(false, ...)` or `fail`. Verified in the vendored file.
- **Q1 has a duplicate filter name.** Two entries are named `"manuscript filtering"` in the layout
  group (`main.lua` lines 654 and 658 of the vendored copy). A registry requires unique names; the
  spike renamed the second to `"manuscript filtering (unroll)"`. Verified.
- **The share tree has a content hash.** `PandocRequest.share_tree_version` is a SHA-256 over the
  sorted `(path, bytes)` entries of the share tree, and the request golden includes it. Renaming a
  path (for example `typst-template/` to the Q1 path) changes the hash even if no byte changes.
  **Verified 2026-11-20** (`crates/quarto-core/src/pandoc_request/share.rs:37-67`): the hash covers
  only `filters/`, `pandoc/datadir/` and `formats/docx` (logical share paths, not on-disk prefixes).
  `typst-template/`, `latex-template/` and `beamer-template/` are not in it. Moving the subtree
  prefix, or renaming a template directory, leaves the hash and the request golden unchanged.
  Any byte change to the three hashed trees changes it, and `golden_file_is_structurally_current`
  then fails; the recordings under `tests/fixtures/pandoc-recordings/` hold a 1.9 MB copy of the
  share tree and need `cargo xtask capture-pandoc-recordings` (Unix only).
- **q2's embedding.** `crates/quarto-core/src/pandoc_filters/mod.rs` embeds three trees with
  `include_dir!`: `resources/pandoc-filters/filters`, `.../pandoc/datadir`, and
  `.../typst-template`. The runtime layout needs `filters/` and `pandoc/datadir/` as siblings
  under one root (`init.lua:257` climbs two levels from the data directory). Verified in the
  vendored README.
- **Pins and lints.** The filters are pinned with a pandoc version (`PANDOC_PIN` in
  `crates/quarto-core/src/pandoc_filters/mod.rs`, currently 3.13 per `vendored.toml`), and
  `callout.lua` and `theorem.lua` emit `@preview/...` Typst imports that must match
  `resources/typst-packages`. The `vendored-pandoc-filters` and `pandoc-pin-agreement` xtask lints,
  and the "Ours vs. pinned" README section, would all be affected by replacing the vendored tree.
- **q2's drift from Q1 v1.11.6 is small.** 15 files under `filters/` differ (about 375 changed
  lines) and three files are q2-only. See
  [research-q2-patch-inventory.md](2026-11-19-quarto-pandoc-resources/research-q2-patch-inventory.md).
  Verified by `diff -r` against `git archive v1.11.6`.

## Phases and child plans

Proposed order is 01, 02, then 03 and 04 in parallel, then 05, 06, and 07. Plan 07 depends on plan
03 only, not on pruning: q1 can adopt the repo with its full list before q2's list shrinks.
Confirm the order in review.

- [ ] [01 Repo bootstrap](2026-11-19-quarto-pandoc-resources/01-repo-bootstrap.md) (repo:
  quarto-pandoc-resources) - history, layout, license, README, q2 patches as separate commits
- [ ] [02 q2 consumes the repo](2026-11-19-quarto-pandoc-resources/02-q2-consumes-repo.md) (repo:
  q2) - subtree, xtask, embedding paths, registry and lints, byte-identical output
- [ ] [03 Registry and assembly](2026-11-19-quarto-pandoc-resources/03-registry-and-assembly.md)
  (repos: quarto-pandoc-resources, then q2) - behavior-neutral refactor, classification test
- [ ] [04 Replay oracle](2026-11-19-quarto-pandoc-resources/04-replay-oracle.md) (repos: q2,
  quarto-pandoc-resources) - trace PR #1271, replay harness, corpus, census, mutation check
- [ ] [05 Bundle splitting](2026-11-19-quarto-pandoc-resources/05-bundle-splitting.md) (stub;
  repo: quarto-pandoc-resources)
- [ ] [06 Pruning loop](2026-11-19-quarto-pandoc-resources/06-pruning-loop.md) (stub; repos: q2,
  quarto-pandoc-resources; throwaway branch)
- [ ] [07 Quarto 1 adoption](2026-11-19-quarto-pandoc-resources/07-q1-adoption.md) (stub; repo:
  quarto-dev/quarto-cli)
- [ ] [08 Patches to extension points](2026-11-19-quarto-pandoc-resources/08-patches-to-extension-points.md)
  (repos: quarto-pandoc-resources, q2; catalog of every q2 patch and the seam each needs)

Research stubs, each meant to be a session of its own:

- [Tier-2 front-end features](2026-11-19-quarto-pandoc-resources/research-tier2-front-end-features.md)
- [Subfloat numbering gap](2026-11-19-quarto-pandoc-resources/research-subfloat-numbering-gap.md)
- [pampa Lua runtime gap](2026-11-19-quarto-pandoc-resources/research-pampa-lua-runtime-gap.md)
- [Q1 parity testing](2026-11-19-quarto-pandoc-resources/research-q1-parity-testing.md)
- [q2 patch inventory](2026-11-19-quarto-pandoc-resources/research-q2-patch-inventory.md)
- [License and notices](2026-11-19-quarto-pandoc-resources/research-license-and-notices.md)
- [Initial static audit (2026-10-05)](2026-11-19-quarto-pandoc-resources/research-initial-audit.md)
- [Survey spot-check status](2026-11-19-quarto-pandoc-resources/research-survey-spot-check.md)

## Rules for the work

- **Tests first.** Each child plan opens with its test specification. For research and spike work,
  the first item is the oracle that will judge the result.
- **Trace additions in separate commits.** If the replay or pruning work needs more data in the
  trace, add it as its own foundational commit with tests, written to be cherry-picked, and say so
  in the commit message. Do not mix it with spike edits.
- **Spike branches are throwaway.** Anything durable is re-landed as clean commits.
- **q2 changes follow the usual gates:** `cargo clippy -p <crate> --all-targets -- -D warnings`
  and `cargo nextest run -p <crate>` per task; the workspace run is a recommendation at phase
  boundaries.
- **Notes render strictly.** Render every note you add with `q2 render --strict <file>` before
  pushing. Files that do not parse as qmd (raw agent output) are kept as `.txt`.
- **Q1 behavior must not change.** Any change to the shared tree has to leave Q1's own default
  assembly, its luaunit tests, and a representative smoke subset green (child plans 04 and 07).
- **No pushes without permission.** This includes the new repo.

## Verification status of this plan's facts

Checked against code in the 2026-11-19 session: the spike branch contents and commit placement,
the 92-entry list and its one duplicate name, the `error` override, the subfloat deferral at
`crossref_index.rs:461` (its consumers and strands are in the gap note), the never-set gate parameters (each is read once in Lua and not mentioned
in q2's `pandoc_filters/*.rs`), the q2-versus-Q1 drift counts, the Q1 packaging and cross-project
consumer docs, the license history, and PR #1271's gate (clippy clean; nextest 8626 passed, 9
Julia-engine tests failed inside the Julia runner, unrelated to the change).

**Checked in the 2026-11-20 review** (four read-only agents; each claim is marked in the child
notes): about 38 survey rows; the "`flags` gates 19 entries" figure (it is 18 in `main.lua`, 21
gate definitions in the tree); pampa\'s Lua runtime surface; the `share_tree_version` coverage; the
local-variable margin; `dofile` under packaging; the consumers of `float.parent_id`; the q2 patch
inventory; the license headers.

**Still not verified:** the remaining ~54 survey rows; the registry entry count after
`post-render-docx-fixups` (added after the survey); whether the spike\'s registry block changes Q1\'s
local count; the Q1 smoke-test recipe (ran once on 2026-10-05, against v1.11.3); output identity
for the spike (only list identity is verified); any WASM claim.
