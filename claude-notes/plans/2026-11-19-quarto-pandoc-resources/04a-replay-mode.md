---
title: '04a - Replay mode, trace payload and first captures'
date: 2026-12-01
description: 'Builds the identity proof the epic needs: replaying recorded native pandoc runs against the live share tree and staged templates (the share-tree and template swap, parameter override and stderr comparison), the request-manifest trace commit, and the Linux recapture of the baseline recordings.'
status: done
id: "4a"
depends-on: ["0"]
files:
  # in q2
  - crates/quarto-pandoc-recording/src/replay.rs
  - crates/quarto-pandoc-recording/src/main.rs
  - crates/quarto-core/tests/integration/main.rs
  - crates/quarto-core/tests/integration/pandoc_replay_identity.rs
  - crates/quarto-core/src/stage/stages/pandoc_write.rs
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (the recording crate\'s replay options, the identity driver, the trace commit, the Linux recapture)
**Starts when done:** [00](00-absorb-q1-head.md)
**Blocks:** [02a](02a-q2-consumes-repo.md), [04b](04b-corpus.md), [05](05-bundle-splitting.md), [06a](06a-census.md), [08a](08a-upstream-fixes.md), [09](09-gates-and-first-push.md)
**Done when:** see [Done when](#done-when).

## Depends on

- [0](00-absorb-q1-head.md): the baseline recordings and the baseline share-tree id.

## Done when

PR #1271 is an ancestor of the branch; the recording crate\'s replay takes `--share-dir`, `--template-dir`,
`--param` and `--stderr-out`; the identity driver (`pandoc_replay_identity`) passes over the plan 00 baseline recordings (24 of
24 docx, pptx, epub and typst recordings, plus the latex and beamer recordings this plan adds, byte-equal or normalized-equal, stderr included); the request-manifest trace commit is in; and the Linux recapture shows zero
diff against the committed recordings (decision 68). Record `git rev-parse HEAD` (q2) and the baseline share-tree id in this plan
(decision 61).

Dependents rely on: plan [4b](04b-corpus.md), the replay options and the identity driver `pandoc_replay_identity`; plan [5](05-bundle-splitting.md), replay mode and the identity driver for the replay oracle; plan [6a](06a-census.md), replay mode to run the census over the recordings; plan [8a](08a-upstream-fixes.md), replay mode for the identity oracle; plan [9](09-gates-and-first-push.md), replay mode and its recorded Linux recapture.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 43: The census and signal 4 move from plan 04 to plan 06.
- 61: Gate evidence is bound to commits.
- 68: Windows and second-machine checks.
- 165: The TeX family (latex and beamer; pdf shares latex\'s pandoc leg) joins the oracle, the census, the leave-one-out corpus and the Q1 differentials, beside `tex_goldens` and the Q1 smoke tier.
- 101: Identity mode compares stderr on every recording and fails on unrecorded output.
- 131: A nonzero Linux recapture diff makes the Linux capture the baseline.
- 142: A red differential has a fixed triage.

## Overview

Two jobs. First, **identity proof**: plans 02a, 05, 03a, 03b and 08a to 08c rearrange the filters and must change
no output, and the proof has to exist before they start. Second, **pruning evidence**: plans 06a and 06b
remove filters, and "the tests still pass" is too weak an oracle (a loop that deletes whatever the
tests do not exercise would remove real front-end work). Both need the same machinery:

1. Replay a recorded run against the live share tree and staged templates, so the Lua stage can be
   re-run without rebuilding or re-running Rust. (This plan.)
2. A corpus of documents covering the formats and features that matter. (Plan [04b](04b-corpus.md).)
3. A mutation check that removes filters known to matter and confirms the oracle fails. (Plan 04b.)

The per-entry census (which registry entries ever change a document) and the interference screen (filters where the Lua and the
Rust redo or undo each other\'s work) are specified in plan [06a](06a-census.md) (decision 43), because the census needs plan
03a\'s registry and signal 4 needs plan 05\'s member names, and neither gates the push.

Any trace data the loop needs is permanent infrastructure, landed as separate foundational commits.

**Baseline freeze.** Every reference artifact is captured at plan 00\'s baseline, before any refactor.
Plan 00 recaptures the existing 24 recordings at Q1\'s head. The fixtures plan 04b adds are captured
against the carry-identical tree (plan 02a\'s switch changes no byte). A fixture captured after a refactor
would record the refactored behavior and prove nothing.

**What "live" means in this plan.** This plan starts after plan 00, before plan 02a. The live share tree and the
staged templates it replays against are the vendored tree after plan 00; plan 02a\'s switch to the subtree changes
no byte, so the same replay holds after it, and plan 04b re-runs the identity driver there.

## What already exists

**The trace (done, merged to `main`, in this branch).** PR #1271 (`0ac753bd8`) makes `PandocWriteStage` emit a `PandocInvocation`
aux entry when the observer opts in (`wants_pandoc_invocation`, default false; the JSON trace observer returns true). Payload
(`pandoc_write.rs`, `pandoc_invocation_payload`): `{ast, params, to_format, argv, job_id}`. The trace writer dedups `ast` through
a `$ref` against the identical AST of the last traced stage, so a replayer must resolve the reference. A trace is written only for
renders with `trace: true`. `0ac753bd8` is an ancestor of this branch (verified, `git merge-base --is-ancestor`); the checklist
re-confirms the ancestry before the request-manifest commit.

**The recordings (a ready-made corpus).** `crates/quarto-core/tests/fixtures/pandoc-recordings/`
holds frozen records of real native pandoc runs: for each fixture and format, `argv.json`,
`env.json` (`QUARTO_SHARE_PATH`, `QUARTO_FILTER_PARAMS`, `QUARTO_FILTER_DEPENDENCY_FILE`,
`SOURCE_DATE_EPOCH`, locale), the input JSON and staged files under `fs/`, a `meta.json` naming a
content-addressed share tree under `recordings/share/<tree-id>/` (1.9 MB, stored once), and a
`reference/` output that docx, pptx and typst replays match byte for byte under
`SOURCE_DATE_EPOCH`. Epub needs `quarto-output-extract compare` (random `urn:uuid:` and attribute
order). Fixtures: callouts, citations, crossrefs, images, shortcodes **and tables** (six), each as
docx, pptx, epub and typst: 24 recordings, and `recordings.rs` asserts "6 fixtures x 4 formats"
(`FORMATS` in `xtask/src/capture_pandoc_recordings.rs` lists the formats). There are no TeX, gfm, odt or slide
recordings today; decision 165 adds latex and beamer (see the checklist), and plan 04b adds gfm and odt. Verified on this machine (pandoc 3.13, a prebuilt `pandoc-recording`, the
recorded `SOURCE_DATE_EPOCH=1700000000`) at the v1.11.6 baseline: `pandoc-recording replay <set> <name>`
printed `byte-equal` for all 18 docx, pptx and typst replays; the six epub replays exit with
"replayed output differs from the reference" as the README says. `quarto-output-extract compare`
(not built by the xtask or the docs; `cargo build -p quarto-output-extract` takes about 12 s) exits 0
for all six epub replays against the committed references, and exits 1 when pointed at a different
document\'s output, so epub identity holds and the comparator is not vacuous (verified).
Since plan 00 the recordings and the live tree come from the same baseline: all 36 `meta.json` files name share tree `266a70096c3b7ca1`
(the old tree `2f11371fcfcee1b0` and the orphan `04e1c0b43592e76d` are deleted), and `diff -rq` of that stored tree against
`resources/pandoc-filters/filters` is empty, so the identity oracle starts green.
`pandoc-recording replay recordings <name>` materializes a recording at
`/tmp/q2-pandoc-replay/<name>` and checks the output against `reference/`. Capture is
`cargo xtask capture-pandoc-recordings` (Unix only, native pandoc 3.13 on `PATH`, never run by CI or
`xtask verify`). The replay tests use the recorded share tree, so the current filters do not affect
them.

**The harness.** `crates/quarto-core/src/pandoc_filters/harness.rs` (`run_main_lua` at line 39, `run_probe_filter` at 137) already encodes
the environment contract and invocation shape with `run_main_lua` and `run_probe_filter`; it builds
its own argv rather than consuming a recorded one.

**An existing Lua tracer.** `filters/ast/traceexecution.lua:12` records the AST after every entry that ran when
`QUARTO_TRACE_FILTERS=<file>` is set (entries skipped by their flags return early in `ast/runemulation.lua:56-68`). **It runs
today** (verified): `pandoc-recording replay ... --env QUARTO_TRACE_FILTERS=<abs file>` records the AST after every entry that
ran, with no harness change. Over the 24 recordings, 75 names ran (docx 67, pptx 67, epub 71, typst 75), but only 18 of them
changed the document (`pre-ast` is a vault artifact). 20 live entries never ran, once plural names (`flags-1`,
`post-render-typst-1`) and the three commented-out entries are discounted (a count of 22 includes them): `pre-code-annotations`,
`pre-table-captions`, `pre-combined-hidden`, `pre-contents-shortcode-filter`, `pre-shortcodes-filter`, `pre-font-fallback`,
`pre-llms-*`, `pre-unroll-cell-outputs`, `strip-notes-from-hidden`, `crossref-preprocessTheorems`, `layout-lightbox`,
`post-cell-cleanup`, `post-choose-cell_renderings`, `post-landscape-div`, `post-ipynb`, `post-render-dashboard`, `-email`,
`-latex-fixups`, `-pandoc3-figure`, `-typst`. `post-render-docx-fixups` ran but changed nothing on these 24 recordings, whose
images carry only `width`, **but q2 does reach it** (verified): q2 respells a standalone image\'s `alt` as `fig-alt` at the pandoc
cut (`pandoc_filters::image_alt_encode`, called at `stage/stages/pandoc_write.rs`, `encode_standalone_image_alt`) and relies on this fixup to fold it back
into the docx `descr` (`quarto-post/docx.lua:203-226`; the patch comment says so, and `tests/integration/fig_alt.rs` already
covers docx `descr` end to end). Rendering `![](a.png){alt="Alt A"}` through q2 and removing the entry changes `descr` from "Alt
A" to an empty string. So the entry needs a **q2-reachable** fixture, not a synthetic one, and is not q2-dead. Three entries are
pre-empted: `pre-contents-shortcode-filter`, `pre-combined-hidden` and `crossref-preprocessTheorems`. `pre-shortcodes-filter`
cannot run at all at the carried baseline: its gate flag `q2_lua_shortcodes_disabled` is never set by anything (`main.lua:327`,
`crossref/crossref.lua:173`; verified by grep), so no input, synthetic or not, reaches it. The mutation checks for `tbl-cap` and
code annotations also **fail today** (see the corrected fixture shapes in plan 04b), and a full leave-one-out over the 24
recordings finds only 12 of the 93 resolved entries that change any output (verified; the count is recomputed after plan 00, so do
not gate on 93). The mutation check treats the pre-empted entries through a synthetic fixture class (see "Fixture classes" in plan
04b).

## The identity mode (the new piece)

**Replay the baseline recordings against the live share tree.** Add options to the recording crate\'s
replay to swap in the share tree extracted from the current embedded trees (and `filter-host`) and the
staged template directories for the recorded ones, run native pandoc on the recorded input with the
recorded argv (paths rewritten), and compare the output with the baseline `reference/` bytes. This is
the strongest check available: the inputs and references are real native runs from before the change,
and the filters are the ones under test. It works at every step of the reordered plan, not only at the
end. A profile discovered by presence needs no environment change in the replay beyond the share tree
itself.

**Feasibility, verified from `replay.rs` and the recordings.** The swap is one new option:
`replay_with` already does `copy_mapped(set_root/share/<tree>, work/__q2_share__, map)`, so a
directory argument replaces the stored tree. The live tree is already available as data through
`quarto_core::pandoc_request::share_tree_entries()` (`share.rs:32`), which will include `filter-host` once plan 02a lands, by
construction. `xtask` already depends on the recording crate, and a `quarto-core` integration test
could take a dev-dependency (no cycle). Argv rewriting is already solved: the recordings store
`/__q2_tmp__`, `/__q2_share__`, `/__q2_doc__` and `/__q2_out__`, and replay maps them to
`/tmp/q2-pandoc-replay/<name>`; live share files contain no `/__q2` text, so nothing needs
rewriting there. `SOURCE_DATE_EPOCH` is in the recorded `env.json`.

**A share-tree swap alone is not enough.** The Typst template partials are not in the share tree: they are recorded per request
under `<recording>/fs/__q2_tmp__/pandoc-typst-template/`, and epub\'s `pandoc-formats/` likewise. Plan 02a renames the template
directories, so identity replay must also swap those staged template directories; otherwise a `definitions.typ` regression is
invisible. **Decided (option A):** add `--share-dir` and `--template-dir` options to `replay_with`, driven by a test or an xtask.
That keeps the recording crate free of `quarto-core`. A thin version took about 30 lines in `replay.rs` and `main.rs` (`replay
--share-dir DIR --template-dir NAME=DIR --stderr-out FILE`, where `--template-dir` replaces `__q2_tmp__/NAME`): identity over the
24 recordings passed 24 of 24 in about 8 s, an edit to a Typst partial failed the 6 Typst replays, and deleting `docx.lua` failed
all 24 (a blunt mutation; use a content mutation to calibrate).

**A recorded parameter carries a developer\'s absolute path** (verified): `quarto-cli-path` is
`/Users/cscheid/rooms/room-1/q2/.worktrees/issue-1102/target/debug/q2`. Plan 08b row 7
(`pandoc.pipe(cli_path, {'call','inline-css'})`, `astpipeline.lua:53-58`) therefore cannot be
reproduced from a recording: the `pcall` fails and the HTML table passes through unprocessed. The replay overrides `quarto-cli-path` (to a live q2 or a stub) for any fixture that exercises raw HTML
tables, through a new `--param NAME=VALUE` replay option that decodes the recorded `QUARTO_FILTER_PARAMS` in
`env.json`, sets the key and re-encodes it (`Overrides` today carries only `env` and `args`, `replay.rs:15-20`). Plan 00\'s recapture scrubs this and five other machine-specific values from the committed
fixtures (`TinyTexBinDir`, `typst-available-fonts`, the ambient `QUARTO_PYTHON` in `env.json`, the
staged fixture\'s mtime in `meta.listing-item.date-modified`, and the extensions-cache path in
`lua_path`), and a test asserts that no committed recording holds an absolute path outside the
placeholders (verified source of drift: a recapture in a scratch copy changed 85 files).

## What a faithful replay does not capture

(Verified in the merged code unless marked inferred.)

- **Argv paths dangle.** `--data-dir`, `-L`, `-o`, the input JSON, `--resource-path` and
  `--template` are absolute temp paths from the original run, and the temp JSON is deleted after a
  successful render (the argv build, `--data-dir`, `-L` and `--resource-path`, is in `pandoc_write.rs`). The recordings solve this by
  rewriting real roots to `/__q2_tmp__`, `/__q2_share__`, `/__q2_doc__`; the trace does not.
- **Environment is partly recorded.** The request env has at most four keys; the trace keeps decoded
  params and argv only, and `compute_job_id` excludes `SOURCE_DATE_EPOCH`. No `env_clear` appears on
  this path, so LANG, TZ and HOME reach pandoc and the filters. Writer requests set no working
  directory (`cwd` is `None`); `pandoc_write.rs` calls `cmd.current_dir` only on the host-input
  execute path. `QUARTO_PROJECT_DIR`, which `pandoc/datadir/init.lua:608` reads (`projectDirectory()`,
  consumed by `layout/manuscript.lua:80`, `quarto-post/cites.lua:27,37` and `quarto-post/email.lua`),
  is set by q2 only for render scripts (`project/render_scripts.rs:308`), never for pandoc (verified).
- **Pandoc version and share tree** are not in the trace payload (`job_id` folds them in and so can
  detect, not reconstruct). The recordings do store the share tree.
- **Staged files** (typst templates, `--reference-doc` files, images, extension filters) travel in
  the request `files` or `resource_refs`; the trace omits them, and the recordings store them.
- **Files the filters read at run time** (`floatreftarget.lua`, `modules/mediabag.lua`,
  `quarto-post/pdf-images.lua`, `quarto-post/email.lua`, `quarto-init/includes.lua`) are not
  captured.
- **Nondeterminism:** docx and pptx embed times unless `SOURCE_DATE_EPOCH` is set (verified: two replays of `callouts-docx` and `callouts-pptx` without it differ both times; typst is
  stable). Output bytes also depend on the replay directory name, because docx image descriptions embed
  the path, so a baseline and a variant must be replayed under the same name (a `--share-dir` run under a
  prefixed name also fails the byte compare against `reference/` while its content is identical, and native and
  wasm docx differ for the same reason, so the wasm parity compares extracted text; verified). The
  replay runs pandoc with its working directory at `/tmp/q2-pandoc-replay/<name>`, so a test that needs a stray
  working-directory file puts it in the recording\'s `fs/` directory (plan 03b, shadowing test). The
  filters have no random ids (the uuid strings at `crossref/refs.lua:151` and
  `floatreftarget.lua:409` are constants).
- **The full `PandocRequest` is a better record than the payload** (`pandoc_request/types.rs:65-125`:
  `env`, `files`, `resource_refs`, `share_tree_version`, `expected_pandoc_wasm_sha256`, `doc_dir`,
  `project_root`, `output_path`, `host_inputs`); see the trace additions below.

## Trace additions (foundational commits)

PR #1271\'s payload is `{ast, params, to_format, argv, job_id}` (read with `git show 0ac753bd8`). A self-contained replay also
needs the request files other than the AST (Typst partials, reference docs, epub `pandoc-formats/`, extension filters),
`resource_refs`, the env beyond decoded params (`SOURCE_DATE_EPOCH`, locale), `doc_dir` and `project_root` (to rewrite argv
paths), `share_tree_version` and the pandoc version. `QUARTO_TRACE_FILTERS` suffices for the census (the AST after every
non-skipped entry) but not for leave-one-out, which needs a self-contained replay. (A spike run of leave-one-out over 93 entries
and 68 recordings took about 15 minutes, using the spike branch\'s assembly seam; a replay costs 0.2 to 0.4 s.)

**Decided:** leave-one-out and identity use recordings extended with corpus fixtures
(`scripts/pandoc-capture.sh` and `capture-pandoc-recordings` already capture argv, env, input JSON, the
share tree and every staged file for any fixture, Unix only, not in CI). One foundational trace commit
adds a **request manifest** to the payload: the path and SHA-256 of every `request.files` entry, the env
map, `share_tree_version`, `doc_dir`, `project_root`, the pandoc version, and the identity of the host side (the repo commit, the profile\'s `api_version` and its modes; optional fields that
plan 03b fills, since no profile exists before it); bytes are optional.
Concretely, as a separate `request_manifest` sub-object so the existing payload keys do not move:
`files` and `resource_refs` as `{path, sha256, size}` (the request holds only `{path, bytes}`, and
`compute_job_id` already hashes the same bytes), `env` (at most four keys), `share_tree_version`,
`doc_dir`, `project_root`, `output_path`, `expected_pandoc_wasm_sha256` and the pandoc version string. It
serves diagnosis and the screen\'s alignment of Lua and Rust states; the recordings, not the manifest,
are the replay source. Passing
`QUARTO_TRACE_FILTERS` through `harness.rs` is a harness feature, not a new Rust trace. Census method:
diff consecutive entries in the Lua trace, keep "ran", "changed AST" and "changed output" as three
separate columns (the AST census over-reports: `post-render-pptx-fixups` changes the AST in one
recording and no output; state-only entries never show), discount the `pre-ast` vault artifact, and
remember that skipped entries leave no trace. (Plan 06a carries this method as its specification.)

**Compare stderr as well as bytes.** The recordings store no stderr, so a pruned filter that stops (or
starts) emitting a warning is invisible to a bytes-only oracle, and `pandoc_write.rs` turns pandoc
stderr into q2 diagnostics unconditionally. Plan 00\'s recapture adds the raw capture\'s `stderr.txt` to the
recording, and identity mode compares it on every recording: after normalization the driver fails when the replay
wrote stderr and the recording has no `stderr.txt`, or when the two differ (decision 101). A test that adds `io.stderr:write("WARN extra\n")` to a scratch `main.lua` must fail all 24 recordings. Normalize both sides: the one baseline stderr seen so far
(`tables-pptx`, 185 bytes) carries the replay directory and ANSI color codes (verified).

**Traces are regenerated, never stored.** The per-entry Lua trace is 1.8 MB per recording (23 MB for 24; 1.2 MB gzipped) and
regenerates in about 0.4 s; the Rust trace is 330 KB (60 KB gzipped) for the callouts fixture. The ledger keeps verdicts and the
recording-set id, not traces.

## Test specification (first)

- [ ] **Identity mode works.** Replaying each recording against the unchanged live share tree and staged
  templates (at this plan, the vendored tree after plan 00; after plan 02a, the `q2-carry` tree, byte-identical) reproduces the baseline `reference/` bytes for docx, pptx, typst and the normalized epub (gfm and odt once plan 04b adds their recordings), and the
  normalized `stderr.txt`. This is the harness\'s own correctness test. The stderr mutation above is part of it: today a stderr-only change passes all 18 strict replays. Once plan 08c row 14 guards the
  `editorial-marks.typ` include, the recorded inputs lack the variable q2 now sets. This plan\'s driver therefore offers the
  `Overrides.args` hook, and plan 08c adds the `--metadata editorial-marks=true` argument for Typst recordings through it.

## Checklist

- [x] PR #1271 merged (CI green, including the WASM leg). Merged as `0ac753bd8`.
- [x] Confirm that PR #1271 (`0ac753bd8`) is an ancestor of the branch (`git merge-base --is-ancestor`); verified after the one-time rebase onto `main` (`git rebase --onto main 1369cebe7`).
- [x] Add the share-tree and template-directory swap options, `--param` and `--stderr-out` to the recording
  replay, with the path rewriting the recordings already use.
- [x] **TeX family in the oracle (decision 165).** Add `latex` and `beamer` to `FORMATS` in `capture_pandoc_recordings.rs` (and update the "6 fixtures x 4 formats" count `recordings.rs` asserts), capture them at the plan 00 baseline before any refactor (this is the baseline-freeze rule; plan 00 owns the baseline capture, so agree with it which plan runs the capture), and make the identity driver handle them: the staged `pandoc-tex-template` and `pandoc-beamer-template` directories are swapped through `--template-dir`, and the TeX request\'s own files and params replay like the others. The census (plan 06a), the leave-one-out corpus and plan 04b\'s Q1 differentials include these formats.
- [x] **Docx single-file-book fixture: deferred (ruled 2026-12-22).** Not in the recording set. q2's docx single-file book does not render the chapter title block yet, so a recording now would freeze the gap. The fixture is added when bd-ock6cyiy builds the block (the strand carries the note).
- [x] Build the identity driver: a `quarto-core` integration-test module, `pandoc_replay_identity`, Unix-only and
  skipped without pandoc at `PANDOC_PIN` on `PATH`, gated like `recordings.rs`. It stages the live share tree with
  `extract_share_tree` and the live templates through the same stagers a request uses (the Typst template,
  `pandoc_target/tex.rs` for TeX and Beamer, and epub\'s `pandoc-formats/`), calls `replay_with` per
  recording and compares per format (below), stderr included.
- [x] Define the comparison per format: docx, pptx, typst, gfm and odt byte-equal under
  `SOURCE_DATE_EPOCH`; epub by `quarto-output-extract compare`; latex and beamer (the pandoc leg; pdf shares latex\'s) byte-equal on the `.tex` the pandoc run writes, in addition to the `tex_goldens` snapshots and
  the Q1 smoke tier (check on the first replay that the `.tex` bytes are deterministic across two replays under the same name, and add the normalization if not); the normalized `stderr.txt` for every format (replay directory and ANSI codes stripped); and the normalization
  for any remaining nondeterminism.
- [x] **The expected-diff list (decision 142).** A fix-class commit (the epub fix once it lands; row 11 is already in the carry tree the recordings were captured on, so it has no entry) legitimately changes bytes against the frozen baseline. The identity driver reads `expected-diffs.toml` beside the recordings (an absent file is an empty list, and the file is created by the first commit that adds an entry): one entry per `{recording, format, commit, reason}`, naming the commit that changes it. A recording named there must differ from its recorded bytes (an entry whose recording no longer differs fails the test as stale), and any difference not named there fails. The commit that adds an entry carries the test that flips when it lands; the entry is deleted in the commit that re-records the baseline. Plans 08a and 08c write their entries here.
- [x] The oracle reports how many recordings it replayed, and every plan that cites an oracle result records that count (24 of 24, or more once plan 04b's set is in), not "green": `pandoc_replay_identity` skips without pandoc 3.13 on `PATH`, so a skipped run would look green (decision 101).
- [x] The foundational trace commit with the request manifest (above), separate from everything else.
- [ ] **Linux recapture (decision 68; deferred to the owner, see "Deferred to the owner").** After plan 00, run `cargo xtask capture-pandoc-recordings --out-dir <dir>` (the option is plan 00\'s checklist item; the command takes no arguments today) on a
  Linux runner (a `workflow_dispatch` job or a Linux machine, with pandoc 3.13) and require zero diff against the
  committed recordings for the strict files (18 docx, pptx and typst files today, plus the latex and beamer ones) and `quarto-output-extract compare` equality for
  the six epubs. Record the result in this plan, before Gate 2 (plan 09 lists this result among the Gate 2 evidence). A nonzero diff means the Linux capture becomes the baseline and plan 00 is reopened; the user decides (decision 131). The job is a Linux machine or a `workflow_dispatch` workflow on a q2 branch, and a worker cannot run either, so the user runs it or approves the workflow push.

## Details (recorded by the worker)

- **Replay options.** `Overrides` gained `share_dir`, `template_dirs` and `params`; the CLI gained `--share-dir`, `--template-dir NAME=DIR`, `--param NAME=VALUE` (JSON or a bare string) and `--stderr-out`. `--param` re-encodes the decoded `QUARTO_FILTER_PARAMS` (`apply_param_overrides`, unit-tested).
- **TeX family.** Plan 00 had already captured latex and beamer, so the 36 recordings (6 fixtures x 6 formats) are the baseline. The driver stages `pandoc-typst-template`, `pandoc-tex-template`, `pandoc-beamer-template` and `pandoc-formats` (epub's two `formats/` files) from the embedded dirs and passes each through `--template-dir` only when the recording holds that directory. Latex and beamer `.tex` bytes are deterministic across replays (byte-equal 12 of 12).
- **Driver.** `crates/quarto-core/tests/integration/pandoc_replay_identity.rs` (Unix only; skips with a printed "replayed 0" line without pandoc 3.13). docx, pptx, typst, latex, beamer: byte-equal; epub: `quarto-output-extract` equality; every recording: normalized stderr (replay roots mapped back to placeholders, ANSI stripped) equals `stderr.txt`. `Overrides.args` is exposed through `run_identity(.., args_for)` for plan 08c's `--metadata editorial-marks=true`. Each run prints `replayed N of N recordings`; the test asserts N = 36.
- **Mutation checks** (all in the driver module): a `io.stderr:write` prepended to `main.lua` fails 36 of 36 on stderr and none on bytes; a comment-and-define edit to `definitions.typ` fails only `*-typst` recordings; a docx callout color edit in `modules/callouts.lua` fails `callouts-docx`.
- **Expected diffs.** `recordings/expected-diffs.toml` (absent = empty) holds `[[diff]]` entries `{recording, format, commit, reason}`; a listed recording must differ, any other difference fails. No file exists yet; plans 08a and 08c create it.
- **Serialization.** Replays use one fixed directory per recording, so a nextest group `pandoc-replay-canonical-dir` (max-threads 1) in `.config/nextest.toml` covers the identity tests and the recording crate's integration tests.
- **Trace commit** `f765c4a0b`: `request_manifest` sub-object (`files` and `resource_refs` as `{path, sha256, size}`, `env`, `share_tree_version`, `doc_dir`, `project_root`, `output_path`, `expected_pandoc_wasm_sha256`, `pandoc_version`, `host: null` for plan 3b). Existing payload keys did not move.
- **Baseline share-tree id:** `266a70096c3b7ca1` (all 36 recordings). Replay commit: `git log` entry "QPR 4a: replay options" on the plan branch (hash not recorded here; `land` amends).
- **Oracle count:** 36 of 36 replayed (24 strict docx/pptx/typst plus 12 latex/beamer byte-equal; 6 epub normalized; stderr compared on all 36).
- **End to end.** `./target/debug/pandoc-recording replay <set> callouts-docx --share-dir <share tree> --param quarto-cli-path=/x --stderr-out f` printed `byte-equal` with an empty `f`; `tables-pptx` printed `byte-equal` and wrote the 185-byte `floatreftarget` warning. Output inspected.

## Deferred to the owner

- **Linux recapture (decision 68).** Run `cargo xtask capture-pandoc-recordings --out-dir <dir>` on a Linux machine with pandoc 3.13 (or approve a `workflow_dispatch` on a q2 branch) and require zero diff against the committed recordings for the strict files, `quarto-output-extract compare` equality for the six epubs. A nonzero diff makes the Linux capture the baseline and reopens plan 00 (decision 131). A worker cannot run this; record the result here before Gate 2.
