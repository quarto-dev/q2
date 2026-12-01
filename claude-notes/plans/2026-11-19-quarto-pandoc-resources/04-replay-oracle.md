---
title: '04 - Replay oracle: recordings, trace, corpus'
date: 2026-11-19
date-modified: 2026-11-24
description: 'Builds the identity proof the epic needs: replaying recorded native pandoc runs against the live share tree and staged templates, a fixture corpus (with gfm and odt), and a mutation check that shows the oracle is not blind.'
status: in-progress  # The trace foundation (PR 1271) merged to main 2026-11-19 but is not in this branch's tree; the replay mode and corpus are not started; the census and the interference screen moved to plan 06 on 2026-11-30. Mechanics and corpus scope settled 2026-11-20.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 (replay mode, corpus, tests)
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
3. A mutation check that removes filters known to matter and confirms the oracle fails.

The per-entry census (which registry entries ever change a document) and the interference screen (filters where the
Lua and the Rust redo or undo each other\'s work) are specified below but built in plan 06 (ruled 2026-11-30,
decision 43), because the census needs plan 03\'s registry and signal 4 needs plan 05\'s member names, and neither
gates the push.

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
`crates`), and gets it with the one rebase onto `main` before plan 00 (epic, "Branch and worktree state"); the
checklist confirms the ancestry before the request-manifest commit.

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
"replayed output differs from the reference" as the README says. `quarto-output-extract compare`
(not built by the xtask or the docs; `cargo build -p quarto-output-extract` takes about 12 s) exits 0
for all six epub replays against the committed references, and exits 1 when pointed at a different
document\'s output, so epub identity holds and the comparator is not vacuous (verified 2026-11-24).
The recorded filters equal
the live filters at that baseline (`diff -rq` of the stored share tree against
`resources/pandoc-filters/filters` is empty), so the identity oracle starts trivially green.
`pandoc-recording replay recordings <name>` materializes a recording at
`/tmp/q2-pandoc-replay/<name>` and checks the output against `reference/`. Capture is
`cargo xtask capture-pandoc-recordings` (Unix only, native pandoc 3.13 on `PATH`, never run by CI or
`xtask verify`). The replay tests use the recorded share tree, so the current filters do not affect
them.

**The harness.** `crates/quarto-core/src/pandoc_filters/harness.rs` (`run_main_lua` at line 39, `run_probe_filter` at 137) already encodes
the environment contract and invocation shape with `run_main_lua` and `run_probe_filter`; it builds
its own argv rather than consuming a recorded one.

**An existing Lua tracer.** `filters/ast/traceexecution.lua:12` records the AST after every entry
that ran when `QUARTO_TRACE_FILTERS=<file>` is set (entries skipped by their flags return early in
`ast/runemulation.lua:56-68`). **It runs today** (verified 2026-11-20): `pandoc-recording replay ...
--env QUARTO_TRACE_FILTERS=<abs file>` records the AST after every entry that ran, with no harness
change. Over the 24 recordings, 75 names ran (docx 67, pptx 67, epub 71, typst 75), but only 18 of
them changed the document (`pre-ast` is a vault artifact); the 2026-11-24 review reproduced these
counts exactly. The earlier "22 entries never ran" is 20 live entries once plural names (`flags-1`,
`post-render-typst-1`) and the three commented-out entries are discounted: `pre-code-annotations`,
`pre-table-captions`, `pre-combined-hidden`, `pre-contents-shortcode-filter`,
`pre-shortcodes-filter`, `pre-font-fallback`, `pre-llms-*`, `pre-unroll-cell-outputs`,
`strip-notes-from-hidden`, `crossref-preprocessTheorems`, `layout-lightbox`, `post-cell-cleanup`,
`post-choose-cell_renderings`, `post-landscape-div`, `post-ipynb`, `post-render-dashboard`,
`-email`, `-latex-fixups`, `-pandoc3-figure`, `-typst`. `post-render-docx-fixups` ran but changed
nothing on these 24 recordings, whose images carry only `width`, **but q2 does reach it** (corrected in the
round-2 review, verified): q2 respells a standalone image\'s `alt` as `fig-alt` at the pandoc cut
(`pandoc_filters::image_alt_encode`, called at `pandoc_write.rs:894`) and relies on this fixup to fold it
back into the docx `descr` (`quarto-post/docx.lua:203-226`; the patch comment says so, and
`tests/integration/fig_alt.rs` already covers docx `descr` end to end). Rendering
`![](a.png){alt="Alt A"}` through q2 and removing the entry changes `descr` from "Alt A" to an empty string.
So the entry needs a **q2-reachable** fixture, not a synthetic one, and is not q2-dead. Three entries are
pre-empted: `pre-contents-shortcode-filter`, `pre-combined-hidden` and `crossref-preprocessTheorems`.
`pre-shortcodes-filter` cannot run at all at the carried baseline: its gate flag `q2_lua_shortcodes_disabled`
is never set by anything (`main.lua:327`, `crossref/crossref.lua:173`; verified by grep), so no input,
synthetic or not, reaches it. The mutation checks for `tbl-cap` and code annotations also **fail today** (see
the corrected fixture shapes below), and a full leave-one-out over the 24 recordings finds only 12 of
the 93 resolved entries that change any output (verified 2026-11-24; the count is dated and is recomputed
after plan 00, so do not gate on 93). The mutation check treats the pre-empted entries through a synthetic
fixture class (ruled 2026-11-24, amended by the round-2 review; see "Rulings" below).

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
test or an xtask. That keeps the recording crate free of `quarto-core`. A thin version took about 30 lines in
`replay.rs` and `main.rs` (round 4: `replay --share-dir DIR --template-dir NAME=DIR --stderr-out FILE`, where
`--template-dir` replaces `__q2_tmp__/NAME`): identity over the 24 recordings passed 24 of 24 in about 8 s, an
edit to a Typst partial failed the 6 Typst replays, and deleting `docx.lua` failed all 24 (a blunt mutation; use
a content mutation to calibrate).

**A recorded parameter carries a developer\'s absolute path** (verified): `quarto-cli-path` is
`/Users/cscheid/rooms/room-1/q2/.worktrees/issue-1102/target/debug/q2`. Plan 08 row 7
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
  successful render (argv build at about `pandoc_write.rs:1391-1450`). The recordings solve this by
  rewriting real roots to `/__q2_tmp__`, `/__q2_share__`, `/__q2_doc__`; the trace does not.
- **Environment is partly recorded.** The request env has at most four keys; the trace keeps decoded
  params and argv only, and `compute_job_id` excludes `SOURCE_DATE_EPOCH`. No `env_clear` appears on
  this path, so LANG, TZ and HOME reach pandoc and the filters. Writer requests set no working
  directory (`cwd` is `None`); `pandoc_write.rs:1455` calls `cmd.current_dir` only on the host-input
  execute path. `QUARTO_PROJECT_DIR`, which `pandoc/datadir/init.lua:608` reads (`projectDirectory()`,
  consumed by `layout/manuscript.lua:80`, `quarto-post/cites.lua:27,37` and `quarto-post/email.lua`),
  is set by q2 only for render scripts (`project/render_scripts.rs:308`), never for pandoc (verified
  2026-11-24).
- **Pandoc version and share tree** are not in the trace payload (`job_id` folds them in and so can
  detect, not reconstruct). The recordings do store the share tree.
- **Staged files** (typst templates, `--reference-doc` files, images, extension filters) travel in
  the request `files` or `resource_refs`; the trace omits them, and the recordings store them.
- **Files the filters read at run time** (`floatreftarget.lua`, `modules/mediabag.lua`,
  `quarto-post/pdf-images.lua`, `quarto-post/email.lua`, `quarto-init/includes.lua`) are not
  captured.
- **Nondeterminism:** docx and pptx embed times unless `SOURCE_DATE_EPOCH` is set (verified
  2026-11-24: two replays of `callouts-docx` and `callouts-pptx` without it differ both times; typst is
  stable). Output bytes also depend on the replay directory name, because docx image descriptions embed
  the path, so a baseline and a variant must be replayed under the same name (a `--share-dir` run under a
  prefixed name also fails the byte compare against `reference/` while its content is identical, and native and
  wasm docx differ for the same reason, so the wasm parity compares extracted text; verified 2026-11-30). The
  replay runs pandoc with its working directory at `/tmp/q2-pandoc-replay/<name>`, so a test that needs a stray
  working-directory file puts it in the recording\'s `fs/` directory (plan 03, shadowing test). The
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
entry) but not for leave-one-out, which needs a self-contained replay. (Leave-one-out over 93 entries
and 68 recordings took about 15 minutes in the 2026-11-24 review, using the spike branch\'s assembly
seam; a replay costs 0.2 to 0.4 s.)

**Decided:** leave-one-out and identity use recordings extended with corpus fixtures
(`scripts/pandoc-capture.sh` and `capture-pandoc-recordings` already capture argv, env, input JSON, the
share tree and every staged file for any fixture, Unix only, not in CI). One foundational trace commit
adds a **request manifest** to the payload: the path and SHA-256 of every `request.files` entry, the env
map, `share_tree_version`, `doc_dir`, `project_root`, the pandoc version, and the identity of the host side (the repo commit, the profile\'s `api_version` and its modes; optional fields that
plan 03 fills, since no profile exists before it); bytes are optional.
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
remember that skipped entries leave no trace.

**Compare stderr as well as bytes.** The recordings store no stderr, so a pruned filter that stops (or
starts) emitting a warning is invisible to a bytes-only oracle, and `pandoc_write.rs` turns pandoc
stderr into q2 diagnostics unconditionally. Plan 00\'s recapture adds the raw capture\'s `stderr.txt` to the
recording, and identity mode compares it. Normalize both sides: the one baseline stderr seen so far
(`tables-pptx`, 185 bytes) carries the replay directory and ANSI color codes (verified in round 4).

**Traces are regenerated, never stored.** The per-entry Lua trace is 1.8 MB per recording (23 MB for
24; 1.2 MB gzipped) and regenerates in about 0.4 s; the Rust trace is 330 KB (60 KB gzipped) for the
callouts fixture. The ledger keeps verdicts and the recording-set id, not traces.

## Finding interference points (method; partly run)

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

Calibrate on `engine_escape`, authors-twice and the Para image handler. **Signals 1 and 2 flag only
`engine_escape`** (verified 2026-11-24 by running them by hand on the 24 recordings plus seven new
ones; signal 2 finds it at bundle level, through `pre-combined-figures-theorems-etc`, until plan 05
names members). Duplicating `normalize` changes nothing on its second run, so authors-twice is not
caught by signal 1; the Para image handler wraps nodes instead of rewriting a leaf, so it is not caught
by signal 2. Signal 3 (a shared `Meta` key or node type) would catch both by reading, and a
**member-level leave-one-out output diff** catches both without the Rust trace; the screen gains it as
**signal 4** (ruled 2026-11-24). Signal 1 also has Lua-internal false
positives (`crossref-combineFilters` counters, `finalize-dependencies`, `post-render-html-fixups`,
`post-render-typst-fixups`, `pre-bibliography-formats`) and cannot test `normalize-capture-reader-state`
(a duplicate makes pandoc fail). The Para image handler is the `Para` handler in
`quarto-pre/parsefiguredivs.lua:617` (via `discoverFigure` and `discoverLinkedFigure`, a member of
`normalize-combine-2`); it treats a paragraph holding only an image with alt text as an implicit
figure captioned by the alt, and it is dormant on normal q2 input because `image_alt_encode.rs`
respells the alt as `fig-alt` first, so a calibration fixture must bypass that respelling (edit the
recorded input, as the review\'s `imx` fixture did). Anything extra the screen flags is a new review
candidate. For each flagged entry produce two goldens, "with"
and "without", and give plan 06\'s ledger a `side` column (`rust`, `lua`, `undecided`); for
`side = rust` the expected output is the "without" golden. **Which side is right is the user\'s decision
per flagged entry**, in the separate sessions; the screen only produces the list.

## Test specification (first)

- [ ] **Identity mode works.** Replaying each recording against the unchanged live share tree and staged
  templates (the `q2-carry` tree after plan 02) reproduces the baseline `reference/` bytes for docx, pptx, typst, gfm and odt and the normalized epub, and the
  normalized `stderr.txt`. This is the harness\'s own correctness test. Once plan 08 row 14 guards the
  `editorial-marks.typ` include, the recorded inputs lack the variable q2 now sets, so the driver passes
  `--metadata editorial-marks=true` for Typst recordings through `Overrides.args`.
- [ ] **Corpus determinism.** Rendering each corpus document twice yields identical Lua-stage output
  under the same list.
- [ ] **Oracle calibration (mutation check).** For each filter known to matter (`tbl-cap`, `fig-alt`,
  the docx callout and table spacing fixup, code annotations, `post-render-docx-fixups`), removing it makes the oracle fail. Plan 04 runs before the registry exists, so "removing" means a scratch
  `--share-dir` copy with the entry deleted from `main.lua`\'s list, or, for a member, a content mutation inside
  the filter (deleting `docx.lua` is too blunt to calibrate anything); record the edit per filter in a table here. Where it does not, the corpus is blind there and needs a fixture before any
  pruning or identity claim is trusted. Fixture shapes that work (verified 2026-11-24): `tbl-cap` on an
  **unlabeled** `::: {.cell tbl-cap="..."}` wrapping a table (docx, epub and pptx change on removal;
  the labeled shape `#tbl-x .cell tbl-cap=` never reaches the Lua, because Rust turns the Div into a
  float first, so a check written with it passes vacuously); code annotations as a plain `python` fence
  with `# <1>` markers plus a two-item ordered list (all four formats change); `fig-alt` as a
  standalone image with `alt=`, judged through the late consumers in `post-render-typst-fixups` and
  `post-render-docx-fixups` (removing the `quarto_pre_figures` member changes nothing). The
  `post-render-docx-fixups` check needs a q2-rendered docx fixture whose image carries `alt=` (see "What
  already exists"); the existing 24 recordings miss it because their images carry only `width`.

## Checklist

- [x] PR #1271 merged (CI green, including the WASM leg). Merged as `0ac753bd8` on 2026-11-19.
- [ ] Confirm that PR #1271 (`0ac753bd8`) is an ancestor of the branch (`git merge-base --is-ancestor`); it arrives
  with the rebase before plan 00.
- [ ] Add the share-tree and template-directory swap options, `--param` and `--stderr-out` to the recording
  replay, with the path rewriting the recordings already use.
- [ ] Build the identity driver: a `quarto-core` integration-test module, `pandoc_replay_identity`, Unix-only and
  skipped without pandoc at `PANDOC_PIN` on `PATH`, gated like `recordings.rs`. It stages the live share tree with
  `extract_share_tree` and the live templates through the same stagers a request uses (the Typst template,
  `pandoc_target/tex.rs:340-345` for TeX and Beamer, and epub\'s `pandoc-formats/`), calls `replay_with` per
  recording and compares per format (below), stderr included.
- [ ] Add `gfm` and `odt` through the per-fixture `formats` field and the `--only <fixture>` option plan 00 adds to
  the capture xtask (`FORMATS` at `capture_pandoc_recordings.rs:28` stays the default; adding gfm and odt to the
  global list would give 36 recordings and re-capture the baseline; the external-numbering branch beyond docx and
  pptx; no HTML slide format, and TeX stays covered by its goldens), and update the hard-coded 6-by-4 count in
  `crates/quarto-pandoc-recording/tests/integration/recordings.rs:24`. Write the fixture-by-format table in this plan
  before capturing (which fixtures run in which of docx, pptx, epub, typst, gfm and odt; about 40 recordings in all).
  Done-condition for every capture in this plan: `git status --porcelain
  crates/quarto-core/tests/fixtures/pandoc-recordings/recordings` shows only added directories, and each new
  recording\'s `meta.json` carries the share-tree id of plan 00\'s baseline.
- [ ] **Linux recapture (decision 68).** After plan 00, run `cargo xtask capture-pandoc-recordings --out-dir <dir>` on a
  Linux runner (a `workflow_dispatch` job or a Linux machine, with pandoc 3.13) and require zero diff against the
  committed recordings for the 18 strict docx, pptx and typst files and `quarto-output-extract compare` equality for
  the six epubs. Record the result in this plan, before Gate 2.
- [ ] Add the **fixtures** the oracle needs, captured against the tree whose share-tree id equals the baseline\'s (the carry-identical tree): a docx table
  plus callout and an image with `fig-alt`; a subfloat figure and table; a single-file book with a part
  and an appendix (typst and epub); a typst margin citation with `citeproc: true`; a typst raw-HTML-table
  cell (override `quarto-cli-path`); a doubled-brace document; an epub `draft: true` document; code
  annotations in typst; and `tbl-cap` on an executed cell (the unlabeled shape, see the mutation check).
  The 2026-11-24 review also found live fixtures for eleven more entries, each a few lines of qmd, kept
  in its scratchpad: a `::: {.hidden}` Div holding a footnote (`strip-notes-from-hidden`); `::: {.landscape}`
  (`post-landscape-div`); an empty `::: {.cell}` (`post-cell-cleanup`); a `.cell` with
  `renderings='["light","dark"]'` and two `cell-output-display` children
  (`post-choose-cell_renderings`); `layout-ncol=2` with two images (`layout-panels`); a raw
  ```` ```{=html} <table>```` block (`astpipeline-process-tables`); a captioned image or `.lightbox`
  image (`post-render-pandoc3-figure`); a `#fig-both` holding `#fig-l` and `#fig-r`
  (`crossref-preprocess-floats`); a `{.definition-list}` Div (plan 00); a standalone image with its alt
  un-respelled (the Para image handler); and one fixture that sets a flag-gated feature (a code
  annotation, lightbox or hidden content), because dropping the `flags` entry changes no output on the
  existing corpus.
- [ ] Build the corpus from the recordings (callouts, citations, crossrefs, images, shortcodes,
  tables) plus the gaps below, and from Q1\'s non-HTML smoke-all `.qmd` files that need no R or Python
  engine. Add the TeX oracle (below).
- [ ] Define the comparison per format: docx, pptx, typst, gfm and odt byte-equal under
  `SOURCE_DATE_EPOCH`; epub by `quarto-output-extract compare`; TeX by the `tex_goldens` snapshots and
  the Q1 smoke tier; the normalized `stderr.txt` for every format (replay directory and ANSI codes stripped); and the normalization
  for any remaining nondeterminism.
- [ ] The foundational trace commit with the request manifest (above), separate from everything else.
- [ ] **Reachability twins (decision 45).** For every cell-attribute fixture add a **labeled twin** (the same
  content with an id such as `#tbl-x`, which makes Rust build a float before the Lua runs), and for every
  document-level option the Lua reads as a parameter add a **document-level-option twin** (the option in YAML,
  compared with the option removed). A fixture whose twin shows no Lua effect goes on the gap list in
  [research-reachability-gaps.md](research-reachability-gaps.md); those gaps are q2\'s to fix and do not block
  this plan. The first runs (typst, q2 0.47.0) found `tbl-cap` and `forward_cell_subcaps` unreachable on labeled
  cells and a document-level `tbl-colwidths` starved; round 4 repeated them on `main` (0.48.0, typst and docx) with
  the same result and measured the document-level options (the table is in the reachability note). Twins run
  through the q2 CLI cannot show TeX-only options: `q2 render --to latex` or `pdf` is not supported on `main`, so
  `fig-pos` and `fig-env` are judged by the `tex_goldens` route only.
- [ ] **Measure the gaps in Quarto 1.** For each twin that shows a gap, render the same fixture with Quarto 1 (the
  environment recipe in plan 08; Q1 dev build, same format) and record in the gap list whether Q1\'s output differs
  and how. This turns the rows that are gaps "by the plan\'s description" (the starved-input rows: a document-level
  `tbl-colwidths`, `fig-pos`, `fig-env`, `fig-align`, `html-table-processing`) into measured differences, and shows
  which of them matter on non-HTML formats. Nothing was run for this yet.
- [ ] Run the mutation check and add fixtures until every must-keep filter fails when removed. Add a
  q2-reachable docx fixture with `![](x.png){alt="..."}` for `post-render-docx-fixups`. Add a single-file-book
  fixture (epub, and typst if useful; the marker, one image, a raw `<img>` block and a raw inline `<img>`, params
  `single-file-book: true`) for the row 9 split (decision 37): it must show the double anchoring when both
  members run, so it can fail. Docx is not possible: q2 rejects a docx book with Q-5-33 ("Book projects render
  only to html, typst, and epub"; verified on `main`). Round 4 captured an epub book recording with
  `QUARTO_PANDOC=scripts/pandoc-capture.sh` and `pandoc-recording rewrite`; its share tree id equaled the baseline\'s at v1.11.6 (`3d7e7579d6444f8b`; plan 00\'s refresh gives a new id, which every capture here must match), and with the `single-file-book` guard in `quarto-init/resourcerefs.lua`
  removed the markdown image became `../sub/sub/a.png`, the chapter directory prepended twice. Build synthetic fixtures (a recording with a hand-edited `pandoc-input.json`, captured at the baseline; write the roughly ten-line script as an item of this plan, because no tool does it today) for
  `pre-contents-shortcode-filter` (a `quarto-internal` `contents-shortcode` raw inline plus a target span)
  and `pre-combined-hidden` (a `content-hidden` span with `when-format`), which the round-2 build showed
  satisfy their checks. Record `reach: none` for `pre-shortcodes-filter` (its check is a luaunit test that
  nothing assigns the flag and that the profile omits the entry), and record that a synthetic fixture for
  `crossref-preprocessTheorems` was not found in five attempts (its flag `has_theorem_refs` is computed
  after `normalize` has already turned the `Div` into a `Theorem` node; inferred), so it stays unproved.
- [ ] **Rust tests that the pre-empted shapes stay pre-empted** (about 15 lines each, in the existing
  `integration` binary, on the AST handed to `PandocWriteStage` before `pandoc_write.rs:894`): no
  `quarto-internal` `RawInline` and a `contents` shortcode (written with doubled braces and `<`) yields the Q-16-3 warning; no `Span`,
  `CodeBlock` or `Div` with class `content-hidden` or `content-visible` reaches pandoc (a `.hidden` Div
  does, which is why `strip-notes-from-hidden` matters, so assert only the first two classes); no `Div`
  whose id prefix is in the theorem table survives; no `Span.quarto-shortcode__` and no `{{<` text outside
  code reaches pandoc. They close the risk the 2026-11-24 ruling accepted.
- [ ] Emit a recording-set manifest and its hash, the `corpus_id` that plan 06\'s ledger rows carry, and tag each
  fixture with its class and `reach` (`q2`, `synthetic`, `none`), which plan 06 reads.
- [ ] Record the corpus, comparison rules and mutation-check results here.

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

## Settled in the 2026-11-24 review

- **Corpus breadth versus cost.** Commit the hand-authored set (about 40 recordings at roughly 0.1 MB
  each; the shared tree is stored once). For plan 06 only, build a second set from Q1\'s engine-free
  non-HTML smoke documents (451 of 555 non-HTML documents in the local checkout contain no engine block)
  and cache it outside git, keyed by the baseline share-tree id; its references regenerate from the
  stored share tree and the recorded input. Do not commit that set. Engine-dependent fixtures are
  unnecessary so far, since a hand-written `.cell` Div reproduces the presenter\'s output closely
  enough for every live entry found; q2\'s `--replay <TRACE>` is the fallback if one is needed. The
  claim that the Julia-engine tests fail on the reference machine is **not verified** (they write the
  shared Julia transport file in the user cache, so the review did not run them).
- **Trace size.** Regenerate, never store (see the trace additions).

## Rulings of 2026-11-24

- **Two fixture classes.** *q2-reachable* fixtures are rendered through q2 from a `.qmd`. *Synthetic*
  fixtures are recordings whose `pandoc-input.json` is hand-edited (about ten lines of script; native pandoc
  produces the reference at the baseline, so the freeze rule holds). The review showed it works: adding
  `fig-alt` to two `Image` nodes in `images-docx` made `descr="SYNTHETIC ALT"` appear in the docx only when
  `post-render-docx-fixups` ran. A synthetic fixture proves that the oracle can see an entry; it does not
  prove that q2 needs it. The mutation check names the class that satisfies each entry. The round-2 review
  corrected the ruling\'s list of five: `post-render-docx-fixups` is q2-reachable (above) and takes a
  q2-reachable fixture; `pre-contents-shortcode-filter` and `pre-combined-hidden` are satisfied by a
  synthetic fixture; `pre-shortcodes-filter` has `reach: none` (its gate is never set); and
  `crossref-preprocessTheorems` has no fixture yet. Plan 06 counts only q2-reachable fixtures as evidence for `kept`, so an entry that only
  a synthetic fixture exercises is q2-dead: removable, and listed as excluded with the reason "Rust
  pre-empts". The risk accepted: if Rust stops pre-empting a shape, a removed entry could regress
  silently; the checklist above adds a Rust test per pre-empted shape to close it. Plan 07a proves the
  Q1-neutrality of the four unreachable entries with Q1\'s own pipeline, where Rust does not pre-empt them.
- **Signal 4.** The interference screen gains a fourth signal: drop each bundle member in turn, replay the
  corpus and diff the output. It needs no Rust trace and catches the two calibration targets that signals 1
  and 2 miss. It ranks candidates; it does not decide interference, because any entry that does needed work
  also changes output when removed. Its limits: the Para image handler shows only on an un-respelled input,
  and at Q1\'s head the typst output is identical with and without `normalize`, so for authors it shows only
  a docx `custom.xml` difference.

## Open design questions

- **Where the census and signal 4 run: ruled 2026-11-30 (decision 43).** Both move to plan 06. The census wraps
  every registry entry (plan 03\'s registry) to hash the document before and after it runs, optionally on top of
  `QUARTO_TRACE_FILTERS`, and records entries that never change it; state-only entries (the init group) are not
  no-ops by this measure, and leave-one-out in plan 06 catches them. Signal 4 needs plan 05\'s member names. The
  sections above that describe them stay here as the specification; plan 06 carries the checklist items.

(Corpus breadth and trace size are settled above.)
