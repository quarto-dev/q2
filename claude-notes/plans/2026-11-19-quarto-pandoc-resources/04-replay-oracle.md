---
title: '04 - Replay oracle: trace, corpus, census'
date: 2026-11-19
description: 'Builds the evidence machinery for pruning: the pandoc-invocation trace (PR 1271), a Lua-only replay harness, a fixture corpus, a per-entry census, and a mutation check that proves the oracle is not blind.'
status: in-progress  # The trace foundation (PR 1271) merged 2026-11-19; the harness and corpus are not started.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (trace, harness, corpus); possibly `quarto-pandoc-resources` (census wrapper)

## Overview

The pruning loop (plan 06) removes filters from q2's assembly. "The tests still pass" is too weak
an oracle: a loop that deletes whatever the tests do not exercise would remove real front-end work.
This plan builds the machinery that makes pruning evidence-based and cheap to iterate:

1. Capture the exact input of the pandoc run, so the Lua stage can be replayed without rebuilding
   or re-running Rust.
2. A corpus of documents covering the formats and features that matter.
3. A census that records which registry entries ever change the document.
4. A mutation check that removes filters known to matter and confirms the oracle fails.

The user's requirement: any trace data the loop needs is permanent infrastructure, planned up
front and landed as separate foundational commits, not spike edits.

## Done: the trace foundation

PR [#1271](https://github.com/quarto-dev/q2/pull/1271) (branch `feature/pandoc-invocation-trace`,
commit `4e89ffc70`) makes `PandocWriteStage` emit a `PandocInvocation` aux entry when the observer
opts in (`PipelineObserver::wants_pandoc_invocation`, default `false`; the JSON trace observer
returns `true`). The payload is built from the `PandocRequest` before pandoc runs:

- `ast`: the Pandoc JSON pandoc reads (the request file at `json_path`), deduped by the trace
  writer against the identical AST of the last traced stage.
- `params`: the decoded `QUARTO_FILTER_PARAMS` (raw string if it does not decode, `null` if
  absent).
- `to_format`, `argv`, `job_id`.

A trace is only written for renders with `trace: true`, so corpus runs must set it. The AST is
taken from the same bytes the request carries, so it matches what pandoc reads by construction;
that was a worry in the 2026-10-05 session (that the last traced stage's AST might differ from the
temp JSON) and is resolved by building from the request rather than from a stage's output.

What a replay still needs and the trace does not record (verify before relying on it):

- the share tree (rebuilt from the embedded trees, so it matches the code version under test, not
  the version that made the trace);
- `SOURCE_DATE_EPOCH` and other environment (the request carries an allowlisted `env`, but the
  payload records only the decoded params and argv);
- engine and resource files named by the AST (images, include files).

If more data is needed, add it as its own commit with tests (epic rule).

## Test specification (first)

- [ ] **Replay equals live.** For a few fixtures, replaying the recorded invocation through the
  harness produces output identical to the live render's pandoc output (after normalizing known
  nondeterminism). This is the harness's own correctness test.
- [ ] **Corpus determinism.** Rendering each corpus document twice yields identical Lua-stage
  output under the same assembly.
- [ ] **Census sanity.** A synthetic registry entry that provably changes nothing is flagged
  as a no-op; one that changes a node is not.
- [ ] **Oracle calibration (mutation check).** For each filter known to matter (the audit's list:
  `tbl-cap`, `fig-alt`, the docx callout and table spacing fixup, code annotations), removing it
  makes the oracle fail. Where it does not, the corpus is blind there and needs a fixture before any
  pruning is trusted.

## Checklist

- [x] PR #1271 merged (CI green, including the WASM leg). Verified 2026-11-20: merged as `0ac753bd8` on 2026-11-19.
- [ ] Decide where the replay harness lives (open question) and write it: materialize the share
  tree, set the recorded env, run `pandoc` with the recorded argv on the recorded AST, return the
  output. `crates/quarto-core/src/pandoc_filters/harness.rs` already encodes the environment
  contract and invocation shape.
- [ ] Build the corpus: existing q2 fixtures (smoke-all, `pandoc_shim`, book, crossref,
  orange-book) plus Q1's non-HTML smoke-all `.qmd` files that need no R or Python engine. Render
  each with `trace: true`; store traces as fixtures or regenerate on demand.
- [ ] Define the comparison: what "identical output" means per format (docx zip contents, typst
  text, pptx, markdown family), and the nondeterminism to normalize (dates, ids).
- [ ] Census: wrap every registry entry (requires plan 03) to hash the document before and after
  it runs; record entries that never change it on any corpus document. Optionally add LuaCov
  (already in the data directory) as a second view of which handlers fire. Entries that only set
  state (the init group) are not no-ops by this measure; leave-one-out in plan 06 catches them.
- [ ] Run the mutation check and add fixtures until every must-keep filter fails when removed.
- [ ] Record corpus, comparison rules, and calibration results in this plan.

## Open design questions

- **Where does the harness live?** An xtask in q2, a test helper in `quarto-core`, or a script in
  the shared repo (so Q1 contributors could use it)? It needs a built `q2` only to produce traces;
  the replay itself needs pandoc and the share tree.
- **Golden semantics.** The 2026-10-05 discussion noted that a golden produced by the full Q1 list
  is wrong wherever a Lua filter interferes with Rust's earlier work (double-wrapping, renumbering).
  The proposal there: for known interference points, generate the golden by pruning that filter
  first and comparing. How are interference points identified without already knowing the answer?
- **Corpus breadth versus cost.** How many documents, and which engines? Julia-engine tests fail
  on this machine for unrelated reasons (an error inside the Julia runner), so engine-dependent
  fixtures should be excluded or recorded.
- **Trace size.** The AST dedup keeps repeated ASTs cheap, but a large corpus of traces may still
  be heavy; decide whether to store traces or regenerate.
- **WASM path.** The hub-client's pandoc.wasm route builds the same request. Whether replay should
  cover it is not decided.
- **Q1 differential oracle.** Running Q1's own pipeline over the same `.qmd` files with default
  and registry-order lists is the fallback if Q1's smoke tests cannot be the oracle (see the
  [Q1 parity testing stub](research-q1-parity-testing.md)).

## Review findings (2026-11-20)

Evidence is marked: verified means a reviewer read or ran it; inferred means deduced.

**Status.** "In progress" is right: the trace foundation is done and merged, and the harness,
corpus, census and mutation check are all unchecked. The "decide where the harness lives" item is
partly answered: `crates/quarto-core/src/pandoc_filters/harness.rs` already exists, with
`run_main_lua` and `run_probe_filter` (`harness.rs:73-110`), and builds its own argv rather than
consuming a recorded one.

**What the payload holds** (verified in the merged code, `pandoc_write.rs`,
`pandoc_invocation_payload`): `{ast, params, to_format, argv, job_id}`, emitted when the observer
opts in. The trace writer dedups `ast` through a `$ref` (quarto-trace `write.rs`), so a replayer must
resolve the reference.

**The full `PandocRequest` is a much better replay record than the payload**
(`pandoc_request/types.rs:65-125`): it has `env`, `files` (input JSON, staged templates,
extension-filter files), `resource_refs`, `share_tree_version`, `expected_pandoc_wasm_sha256`,
`doc_dir`, `project_root`, `output_path` and `host_inputs`. The trace drops all of that. Option for
the open question: record more of the request in a separate foundational commit (epic rule), rather
than reconstruct it.

**Can it replay deterministically?** For a Lua-stage-only replay of a plain document on the default
share tree: probably (inferred). For a faithful pandoc-leg replay: no, for these reasons:

- **Argv paths dangle** (verified, argv build at about `pandoc_write.rs:1391-1450`). `--data-dir`,
  `-L`, `-o`, the input JSON, `--resource-path` and `--template` are absolute temp paths from the
  original run, and the temp JSON is deleted after a successful render. "Run pandoc with the
  recorded argv" needs path rewriting.
- **Environment is partly recorded.** The request env has at most four keys:
  `QUARTO_SHARE_PATH`, `QUARTO_FILTER_PARAMS`, `QUARTO_FILTER_DEPENDENCY_FILE` and
  `SOURCE_DATE_EPOCH` (only if set). The payload keeps decoded params and argv only, and
  `compute_job_id` deliberately excludes `SOURCE_DATE_EPOCH`. No `env_clear` or `current_dir`
  appears in `pandoc_write.rs` or `child_runner.rs`, so LANG, TZ and HOME reach pandoc and the
  filters. `QUARTO_PROJECT_DIR`, which `init.lua` reads in `projectDirectory()`, is not in the
  allowlist (inferred: project-relative behavior depends on ambient state).
- **Pandoc version** is not recorded (native uses the pinned 3.13; the request carries
  `expected_pandoc_wasm_sha256`, the payload omits it).
- **Share tree** is not recorded. `job_id` folds in `share_tree_version`, env, files and
  `resource_refs`, so it detects a mismatch but cannot reconstruct. The plan is right that replay
  rebuilds the tree from the embedded copies (`extract_share_tree`, `harness.rs:77`). That is the
  code version under test, not the version that made the trace.
- **Staged files and resources** (typst templates, `--reference-doc` files, images, extension
  filters) travel in `files` or `resource_refs` and are not in the trace. Docx and typst legs that
  depend on them cannot be replayed from the trace alone.
- **Files the filters read at run time** (`floatreftarget.lua`, `modules/mediabag.lua`,
  `quarto-post/pdf-images.lua`, `quarto-post/email.lua`, `quarto-init/includes.lua`) are not
  captured.
- **Timestamps:** docx and pptx writers embed times unless `SOURCE_DATE_EPOCH` is set (inferred
  from pandoc behavior; not run). The plan\'s "normalize known nondeterminism" item lists no
  specifics.
- **Random ids:** none found in the filters (the uuid strings at `crossref/refs.lua:151` and
  `floatreftarget.lua:409` are constants; no `os.time` or `random`).

**An existing tracer overlaps the census.** `filters/ast/traceexecution.lua:12` records the AST
after every entry that ran when `QUARTO_TRACE_FILTERS=<file>` is set (entries skipped by their
`flags` return early in `ast/runemulation.lua:56-68`). The census item ("wrap every registry entry
to hash the document") could build on it. The env var would need passing through the harness. Not
run.

**Corpus gaps found by other reviews.**

- Add a subfloat fixture (a figure containing two subfigures, and a table equivalent), or
  leave-one-out will show `crossref-preprocess-floats` as inert for q2. See the
  [subfloat note](research-subfloat-numbering-gap.md).
- Add a fixture with raw HTML tables from an engine (`astpipeline-process-tables` is live Lua-only
  work), a `{{python}}` doubled-brace case (see the Tier 2 note), and an epub draft document.
- `post-render-docx-fixups` entered after the survey; make sure the corpus exercises docx.

**Unknowns the harness could answer** (inferred) and could not: see the table in
[research-initial-audit.md](research-initial-audit.md).
