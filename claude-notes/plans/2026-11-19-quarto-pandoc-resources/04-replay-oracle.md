---
title: '04 - Replay oracle: recordings, trace, corpus, census'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Builds the identity proof the epic needs: replaying recorded native pandoc runs against the live share tree and staged templates, a fixture corpus (with gfm and odt), a per-entry census, an interference screen, and a mutation check that shows the oracle is not blind.'
status: in-progress  # The trace foundation (PR 1271) merged to main 2026-11-19 but is not in this branch's tree; the replay mode, corpus and census are not started. Mechanics and corpus scope settled 2026-11-20.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (replay mode, corpus, tests); possibly `quarto-pandoc-resources` (census wrapper)
**Runs:** after plan 02, before plans 05, 03 and 08, because it is the proof that they changed no
output. The baseline it compares against is plan 00\'s.

## Overview

Two jobs. First, **identity proof**: plans 02, 05, 03 and 08 rearrange the filters and must change
no output, and the proof has to exist before they start. Second, **pruning evidence**: plan 06
removes filters, and "the tests still pass" is too weak an oracle (a loop that deletes whatever the
tests do not exercise would remove real front-end work). Both need the same machinery:

1. Replay a recorded run against the live share tree and staged templates, so the Lua stage can be
   re-run without rebuilding or re-running Rust.
2. A corpus of documents covering the formats and features that matter.
3. A census of which registry entries ever change a document (pruning only).
4. A mutation check that removes filters known to matter and confirms the oracle fails.
5. An interference screen that finds filters where the Lua and the Rust redo or undo each other\'s work.

Any trace data the loop needs is permanent infrastructure, landed as separate foundational commits.

**Baseline freeze.** Every reference artifact is captured at plan 00\'s baseline, before any refactor.
Plan 00 recaptures the existing 24 recordings at Q1\'s head. The fixtures this plan adds are captured
against the carry-identical tree (plan 02\'s switch changes no byte). A fixture captured after a refactor
would record the refactored behavior and prove nothing.

## What already exists

**The trace (done, merged to `main`, not in this branch).** PR #1271 (`0ac753bd8`) makes
`PandocWriteStage` emit a `PandocInvocation` aux entry when the observer opts in
(`wants_pandoc_invocation`, default false; the JSON trace observer returns true). Payload
(`pandoc_write.rs`, `pandoc_invocation_payload`): `{ast, params, to_format, argv, job_id}`. The trace
writer dedups `ast` through a `$ref` against the identical AST of the last traced stage, so a replayer
must resolve the reference. A trace is written only for renders with `trace: true`. This branch has
neither it nor its ancestor (verified: no `PandocInvocation` or `wants_pandoc_invocation` under
`crates`), and gets it with the rebase onto `main`.

**The recordings (a ready-made corpus).** `crates/quarto-core/tests/fixtures/pandoc-recordings/`
holds frozen records of real native pandoc runs: for each fixture and format, `argv.json`,
`env.json` (`QUARTO_SHARE_PATH`, `QUARTO_FILTER_PARAMS`, `QUARTO_FILTER_DEPENDENCY_FILE`,
`SOURCE_DATE_EPOCH`, locale), the input JSON and staged files under `fs/`, a `meta.json` naming a
content-addressed share tree under `recordings/share/<tree-id>/` (1.9 MB, stored once), and a
`reference/` output that docx, pptx and typst replays match byte for byte under
`SOURCE_DATE_EPOCH`. Epub needs `quarto-output-extract compare` (random `urn:uuid:` and attribute
order). Fixtures: callouts, citations, crossrefs, images, shortcodes **and tables** (six), each as
docx, pptx, epub and typst: 24 recordings, and `recordings.rs` asserts "6 fixtures x 4 formats"
(`xtask/src/capture_pandoc_recordings.rs:28` lists the formats). There are no TeX, gfm, odt or slide
recordings. Verified 2026-11-20 on this machine (pandoc 3.13, a prebuilt `pandoc-recording`, the
recorded `SOURCE_DATE_EPOCH=1700000000`) at the v1.11.6 baseline: `pandoc-recording replay <set> <name>`
printed `byte-equal` for all 18 docx, pptx and typst replays; the six epub replays exit with
"replayed output differs from the reference" as the README says. `quarto-output-extract compare` was
**not** run (no built binary), so epub normalization is unverified here. The recorded filters equal
the live filters at that baseline (`diff -rq` of the stored share tree against
`resources/pandoc-filters/filters` is empty), so the identity oracle starts trivially green.
`pandoc-recording replay recordings <name>` materializes a recording at
`/tmp/q2-pandoc-replay/<name>` and checks the output against `reference/`. Capture is
`cargo xtask capture-pandoc-recordings` (Unix only, native pandoc 3.13 on `PATH`, never run by CI or
`xtask verify`). The replay tests use the recorded share tree, so the current filters do not affect
them.

**The harness.** `crates/quarto-core/src/pandoc_filters/harness.rs` (lines 73-110) already encodes
the environment contract and invocation shape with `run_main_lua` and `run_probe_filter`; it builds
its own argv rather than consuming a recorded one.

**An existing Lua tracer.** `filters/ast/traceexecution.lua:12` records the AST after every entry
that ran when `QUARTO_TRACE_FILTERS=<file>` is set (entries skipped by their flags return early in
`ast/runemulation.lua:56-68`). **It runs today** (verified 2026-11-20): `pandoc-recording replay ...
--env QUARTO_TRACE_FILTERS=<abs file>` records the AST after every entry that ran, with no harness
change. Over the 24 recordings, 75 names ran (docx 67, pptx 67, epub 71, typst 75), but only 18 of
them changed the document (`pre-ast` is a vault artifact). 22 real entries never ran:
`pre-code-annotations`, `pre-table-captions`, `pre-combined-hidden`, `pre-contents-shortcode-filter`,
`pre-shortcodes-filter`, `pre-font-fallback`, `pre-llms-*`, `pre-unroll-cell-outputs`,
`strip-notes-from-hidden`, `crossref-preprocessTheorems`, `layout-lightbox`, `post-cell-cleanup`,
`post-choose-cell_renderings`, `post-landscape-div`, `post-ipynb`, `post-render-dashboard`,
`-email`, `-latex-fixups`, `-pandoc3-figure`, `-typst`, and `flags`. `post-render-docx-fixups` ran
but changed nothing. The mutation checks the plan names for it, for `tbl-cap` and for code
annotations therefore **fail today**: the corpus is blind there.

## The identity mode (the new piece)

**Replay the baseline recordings against the live share tree.** Add options to the recording crate\'s
replay to swap in the share tree extracted from the current embedded trees (and `filter-host`) and the
staged template directories for the recorded ones, run native pandoc on the recorded input with the
recorded argv (paths rewritten), and compare the output with the baseline `reference/` bytes. This is
the strongest check available: the inputs and references are real native runs from before the change,
and the filters are the ones under test. It works at every step of the reordered plan, not only at the
end. A profile discovered by presence needs no environment change in the replay beyond the share tree
itself.

**Feasibility, verified 2026-11-20 from `replay.rs` and the recordings.** The swap is one new option:
`replay_with` already does `copy_mapped(set_root/share/<tree>, work/__q2_share__, map)`, so a
directory argument replaces the stored tree. The live tree is already available as data through
`quarto_core::pandoc_request::share_tree_entries()` (`share.rs:32`), which includes `filter-host` by
construction. `xtask` already depends on the recording crate, and a `quarto-core` integration test
could take a dev-dependency (no cycle). Argv rewriting is already solved: the recordings store
`/__q2_tmp__`, `/__q2_share__`, `/__q2_doc__` and `/__q2_out__`, and replay maps them to
`/tmp/q2-pandoc-replay/<name>`; live share files contain no `/__q2` text, so nothing needs
rewriting there. `SOURCE_DATE_EPOCH` is in the recorded `env.json`.

**A share-tree swap alone is not enough.** The Typst template partials are not in the share tree:
they are recorded per request under `<recording>/fs/__q2_tmp__/pandoc-typst-template/`, and epub\'s
`pandoc-formats/` likewise. Plan 02 renames the template directories, so identity replay must also
swap those staged template directories; otherwise a `definitions.typ` regression is invisible.
**Decided (option A):** add `--share-dir` and `--template-dir` options to `replay_with`, driven by a
test or an xtask. That keeps the recording crate free of `quarto-core`.

**A recorded parameter carries a developer\'s absolute path** (verified): `quarto-cli-path` is
`/Users/cscheid/rooms/room-1/q2/.worktrees/issue-1102/target/debug/q2`. Plan 08 row 7
(`pandoc.pipe(cli_path, {'call','inline-css'})`, `astpipeline.lua:53-58`) therefore cannot be
reproduced from a recording: the `pcall` fails and the HTML table passes through unprocessed. The
replay overrides `quarto-cli-path` (to a live q2 or a stub) for any fixture that exercises raw HTML
tables, and plan 00\'s recapture rewrites the committed fixtures to drop the personal path.

## What a faithful replay does not capture

(Verified in the merged code unless marked inferred.)

- **Argv paths dangle.** `--data-dir`, `-L`, `-o`, the input JSON, `--resource-path` and
  `--template` are absolute temp paths from the original run, and the temp JSON is deleted after a
  successful render (argv build at about `pandoc_write.rs:1391-1450`). The recordings solve this by
  rewriting real roots to `/__q2_tmp__`, `/__q2_share__`, `/__q2_doc__`; the trace does not.
- **Environment is partly recorded.** The request env has at most four keys; the trace keeps decoded
  params and argv only, and `compute_job_id` excludes `SOURCE_DATE_EPOCH`. No `env_clear` or
  `current_dir` appears in `pandoc_write.rs` or `child_runner.rs`, so LANG, TZ and HOME reach pandoc
  and the filters. `QUARTO_PROJECT_DIR`, which `init.lua` reads, is not in the allowlist (inferred:
  project-relative behavior depends on ambient state).
- **Pandoc version and share tree** are not in the trace payload (`job_id` folds them in and so can
  detect, not reconstruct). The recordings do store the share tree.
- **Staged files** (typst templates, `--reference-doc` files, images, extension filters) travel in
  the request `files` or `resource_refs`; the trace omits them, and the recordings store them.
- **Files the filters read at run time** (`floatreftarget.lua`, `modules/mediabag.lua`,
  `quarto-post/pdf-images.lua`, `quarto-post/email.lua`, `quarto-init/includes.lua`) are not
  captured.
- **Nondeterminism:** docx and pptx embed times unless `SOURCE_DATE_EPOCH` is set (inferred); the
  filters have no random ids (the uuid strings at `crossref/refs.lua:151` and
  `floatreftarget.lua:409` are constants).
- **The full `PandocRequest` is a better record than the payload** (`pandoc_request/types.rs:65-125`:
  `env`, `files`, `resource_refs`, `share_tree_version`, `expected_pandoc_wasm_sha256`, `doc_dir`,
  `project_root`, `output_path`, `host_inputs`); see the trace additions below.

## Trace additions (foundational commits)

PR #1271\'s payload is `{ast, params, to_format, argv, job_id}` (read with `git show 0ac753bd8`). A
self-contained replay also needs the request files other than the AST (Typst partials, reference docs,
epub `pandoc-formats/`, extension filters), `resource_refs`, the env beyond decoded params
(`SOURCE_DATE_EPOCH`, locale), `doc_dir` and `project_root` (to rewrite argv paths), `share_tree_version`
and the pandoc version. `QUARTO_TRACE_FILTERS` suffices for the census (the AST after every non-skipped
entry) but not for leave-one-out, which needs a self-contained replay.

**Decided:** leave-one-out and identity use recordings extended with corpus fixtures
(`scripts/pandoc-capture.sh` and `capture-pandoc-recordings` already capture argv, env, input JSON, the
share tree and every staged file for any fixture, Unix only, not in CI). One foundational trace commit
adds a **request manifest** to the payload: the path and SHA-256 of every `request.files` entry, the env
map, `share_tree_version`, `doc_dir`, `project_root`, the pandoc version, and the identity of the host
side (the repo commit, the profile\'s `api_version` and its modes, plan 03); bytes are optional. Passing
`QUARTO_TRACE_FILTERS` through `harness.rs` is a harness feature, not a new Rust trace. Census method:
diff consecutive entries in the Lua trace, keep "ran" and "changed" as separate columns, discount the
`pre-ast` vault artifact, and remember that skipped entries leave no trace.

## Finding interference points (method; not run)

A golden produced by the full Q1 list is wrong wherever a Lua filter interferes with Rust\'s earlier work
(double-wrapping, renumbering; the `engine_escape` and authors-twice cases are examples). A three-signal
screen per entry per corpus document needs no prior answer, using per-entry ASTs from the Lua trace and
per-stage Rust ASTs from the #1271 trace:

1. **Non-idempotence:** duplicate the entry in the replay list; a second-run change means it redoes work
   (the signature of "authors normalized twice").
2. **Leaf-content rewrite:** flag entries whose diff modifies the text of a leaf present verbatim in the
   AST Rust handed over (`Str`, `Code`, `CodeBlock`, `RawBlock`, `Meta` scalars) instead of wrapping or
   adding nodes, which catches `engine_escape` (pampa leaves doubled-brace text literal per Q-2-50 and
   the Lua rewrites it).
3. **Rust twin:** diff each Rust stage to get the node types and `Meta` keys it changes, and list Lua
   entries whose diffs touch the same ones.

Calibrate on `engine_escape`, authors-twice and the Para image handler: the screen should flag all
three, and anything extra is a new review candidate. For each flagged entry produce two goldens, "with"
and "without", and give plan 06\'s ledger a `side` column (`rust`, `lua`, `undecided`); for
`side = rust` the expected output is the "without" golden. **Which side is right is the user\'s decision
per flagged entry**, in the separate sessions; the screen only produces the list.

## Test specification (first)

- [ ] **Identity mode works.** Replaying each recording against the unchanged live share tree and staged
  templates (the `q2-carry` tree after plan 02) reproduces the baseline `reference/` bytes for docx,
  pptx, typst, gfm and odt and the normalized epub. This is the harness\'s own correctness test.
- [ ] **Corpus determinism.** Rendering each corpus document twice yields identical Lua-stage output
  under the same list.
- [ ] **Census sanity.** A synthetic entry that provably changes nothing is flagged a no-op; one that
  changes a node is not.
- [ ] **Oracle calibration (mutation check).** For each filter known to matter (`tbl-cap`, `fig-alt`,
  the docx callout and table spacing fixup, code annotations, `post-render-docx-fixups`), removing it
  makes the oracle fail. Where it does not, the corpus is blind there and needs a fixture before any
  pruning or identity claim is trusted.
- [ ] **Interference screen.** It flags `engine_escape`, authors-twice and the Para image handler.

## Checklist

- [x] PR #1271 merged (CI green, including the WASM leg). Merged as `0ac753bd8` on 2026-11-19.
- [ ] Add the share-tree and template-directory swap options to the recording replay, with the path
  rewriting the recordings already use.
- [ ] Add `gfm` and `odt` to `FORMATS` (the external-numbering branch beyond docx and pptx; no HTML slide
  format, and TeX stays covered by its goldens).
- [ ] Add the **fixtures** the oracle needs, captured against the carry-identical tree: a docx table
  plus callout and an image with `fig-alt`; a subfloat figure and table; a single-file book with a part
  and an appendix (typst and epub); a typst margin citation with `citeproc: true`; a typst raw-HTML-table
  cell (override `quarto-cli-path`); a doubled-brace document; an epub `draft: true` document; code
  annotations in typst; and `tbl-cap` on an executed cell.
- [ ] Build the corpus from the recordings (callouts, citations, crossrefs, images, shortcodes,
  tables) plus the gaps below, and from Q1\'s non-HTML smoke-all `.qmd` files that need no R or Python
  engine. Add the TeX oracle (below).
- [ ] Define the comparison per format: docx, pptx, typst, gfm and odt byte-equal under
  `SOURCE_DATE_EPOCH`; epub by `quarto-output-extract compare`; TeX by the `tex_goldens` snapshots and
  the Q1 smoke tier; and the normalization for any remaining nondeterminism.
- [ ] The foundational trace commit with the request manifest (above), separate from everything else.
- [ ] Census: wrap every registry entry (needs plan 03\'s registry) to hash the document before and
  after it runs, optionally on top of `QUARTO_TRACE_FILTERS`; record entries that never change it.
  State-only entries (the init group) are not no-ops by this measure; leave-one-out in plan 06
  catches them.
- [ ] Run the mutation check and add fixtures until every must-keep filter fails when removed.
- [ ] Build the interference screen and calibrate it.
- [ ] Record the corpus, comparison rules and calibration results here.

## The corpus: known gaps and the TeX oracle

- **Subfloats:** a figure containing two subfigures and a table equivalent. Without one,
  leave-one-out ranks `crossref-preprocess-floats` inert for q2, because for external-numbering
  formats the crossref group does not run at all
  ([subfloat note](research-subfloat-numbering-gap.md)).
- **Raw HTML tables** from an engine (`astpipeline-process-tables` is live Lua-only work),
  **doubled-brace engine text** (`engine_escape` undoes pampa\'s decision, [Tier 2 note](research-tier2-front-end-features.md)),
  an **epub draft** document (`normalize-draft` is live for epub), and **docx** for
  `post-render-docx-fixups`.
- **TeX.** The tex branch already has an oracle for TeX output: `tex_goldens/*` (15 modules plus
  `mod.rs`; 53 snapshots under `crates/quarto-core/tests/integration/snapshots/tex_*`), which render
  real `.tex` through the full Q1 chain, and the 51-document Q1 LaTeX smoke tier at
  `crates/quarto/tests/smoke-all/tex/q1/` (a `manifest.toml` with 51 fixtures; a copy under
  `claude-notes/research/2026-11-22-q1-latex-smoke-corpus/corpus/`), run by
  `crates/quarto/tests/integration/{tex_q1_ported,tex_smoke_layout,tex_engines,tex_failures,
  tex_output_opt_ins,tex_pdf_render,tex_success_warnings}.rs`. Reuse these fixtures for the TeX
  family instead of building a second corpus ([parity note](research-q1-parity-testing.md)). Plan 00
  refreshes both at Q1\'s head.

## Open design questions

- **Corpus breadth versus cost.** Julia-engine tests fail on the reference machine for an unrelated
  reason (an error inside the Julia runner), so engine-dependent fixtures are excluded or recorded.
- **Trace size.** Dedup keeps repeated ASTs cheap; a large corpus of traces may still be heavy.
  Store them or regenerate.

## Scope notes

- **WASM path.** The oracle replays natively. The hub-client\'s pandoc.wasm route builds the same request
  and is covered by the probe gate in plan 03, not by replay.
- **Q1 differential oracle.** Running Q1\'s own pipeline over the same `.qmd` files with the default list
  is the proof of Q1-neutrality and belongs to plan 07a (the local quarto-cli branch); the recipe that
  works in a real Q1 dev build is in plan 08, "Evidence"
  ([parity note](research-q1-parity-testing.md)).
