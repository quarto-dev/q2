---
title: '06b - Leave-one-out loop and review queue (stub)'
date: 2026-12-01
description: 'Stub: an iterative, unattended spike that shrinks the list in q2''s host profile one entry or member at a time, recording each verdict and its evidence in a resumable ledger, and never accepting a behavior change on its own.'
status: draft
id: "6b"
depends-on: ["6a", "4b"]
files: ["crates/quarto-core/filter-host/ledger.jsonl", "config/nextest.toml", "crates/quarto-core/src/stage/stages/pandoc_write.rs", "crates/quarto-core/src/pandoc_filters/params.rs", "hub-client/src/pandoc/pandocHost.wasm.test.ts", "crates/quarto-core/src/pandoc_filters/image_alt_encode.rs"]
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 only for the verdicts (they edit q2\'s profile, not the shared repo); the shared
repo only if a removal needs a split that plan 05 did not provide. Throwaway branch; durable pieces
re-landed.
**Starts when done:** [06a census](06a-census.md), [04b corpus](04b-corpus.md)
**Blocks:** nothing
**Terms in this header.** *Stage 6* is the combined-removal run in "Stages sketched"; *Mechanics* is the section of that name below and *Tier 2* is defined under "Tiers"; the *interference screen* is plan 06a\'s; `excluded-pending` is the fourth ledger state under "Rules for unattended running".
**Done when:** see [Done when](#done-when).

## Depends on

- [6a](06a-census.md): the census counts and the flagged-entry list.
- [4b](04b-corpus.md): the corpus for the real leave-one-out runs.

## Future experiment

Decision 171: this plan is not part of the epic's completion. If it runs, it starts from `main` and lands in its own PR.

## Done when

every non-`required` registry name has a ledger row from a real corpus (the bootstrap rows are superseded; the `required` names keep theirs, because leave-one-out skips them), the
combined-removal run (stage 6) passes the full gate set under "Mechanics", the review queue\'s diffs are in
`06-pruning/review/`, and the keep-reasons write-up exists. Evidence to record: the q2 commit SHA, the repo tip
SHA, the final `corpus_id` and `baseline_share_tree_id` (plan 00\'s BASELINE-RECORDING-ID), and the path of the generated `ledger.md`.

Dependents rely on: nothing, since no plan depends on this one.

## Decisions implemented

The numbers refer to the epic's decision log. This plan states each rule once.

- 29: The profile\'s `excluded` table is generated one way from plan 06\'s ledger.
- 37: Row 9 mechanism: split `resourceRefs()` into two members.
- 42: The ledger bootstrap is written in plan 03.
- 53: The pruning ledger lives at `crates/quarto-core/filter-host/ledger.jsonl`.
- 74: The ledger derives the `excluded` status; "latest corpus" is file order.
- 75: A whole-bundle removal is one parent row with `members_removed`.
- 76: `removed` needs a run on a reachable fixture.
- 126: The census writes `census.jsonl`; the loop driver writes `reach`.
- 135: Plan 04b\'s cached smoke set is a breadth check only.
- 165: The TeX family (latex and beamer) joins the oracle: the replay corpus, the census, this loop\'s corpus and the Q1 differentials.

## Overview

The goal and the census that precede this loop are in [plan 06a](06a-census.md); the ledger schema, the profile\'s
`excluded` table and its generator are in [plan 03b](03b-seam-q2-side.md). Because the list lives in q2\'s profile,
pruning changes no shared file: the shared repo is not edited for q2\'s sake, and Q1 is untouched by construction.
This plan specifies the loop and its evidence format only; the per-filter Tier 2 decisions are the user\'s, made in
separate sessions.

## Rules for unattended running

- Never edit Rust or Q1\'s default list; never push. Commit per accepted batch on the spike branch.
- The default verdict for an entry or member is **keep**. A removal needs a recorded identical-output
  verdict.
- Each stage has a budget and a stop rule (for example, a full pass finds no new removals). Long
  runs write to a log.
- Tell any forked agent not to spawn sub-agents.
- If more trace data is needed, stop and land it as a separate foundational commit (epic rule).
- Every removal gets one of three verdicts: **removed** (output identical across the corpus and q2
  tests pass, and the evidence rule under "Evidence rules" holds), **kept** (the removal breaks something), or **review queue** (tests pass but output
  differs; the filter stays and the diff goes to a file for a human). The loop never decides alone
  to accept a behavior change. A fourth state, `excluded-pending`, holds Tier 2 entries that wait for a human ruling.

## Stages sketched

1. Corpus and identity oracle (plans [04a](04a-replay-mode.md) and [04b](04b-corpus.md)).
2. Census over the corpus ([plan 06a](06a-census.md)).
3. Registry granularity (plan 05).
4. Oracle calibration by mutation check (plan 04b).
5. Leave-one-out with a ledger, starting with census no-ops, then the audit\'s inert list, then the rest. Ledger fields: `entry`,
   `tier`, `reason`, `evidence`, `needs_rust`, `run_id`, `verdict`, plus `when` (decision 29: an omission under a truthy
   parameter, such as row 9\'s `single-file-book`), `formats` (the formats a removal is limited to; the entry stays for every
   other format; valid per format only if the trace shows the entry self-gated, since about 16 `post-render-*` constructors return
   `{}` on a mismatch) and `side` (`rust`, `lua`, `undecided`, plus `rust-relies-on-lua` for the reverse direction:
   `finalize-bookCleanup` strips an empty `Para` that Rust emits, and dropping it changes `shortcodes-pptx`; from plan 06a\'s
   interference screen; the user decides it). Every row also carries `corpus_id` (a hash of the recording-set manifest) and
   `baseline_share_tree_id`, because a verdict is only as good as the corpus it was computed on: removing the 62 entries that were
   inert on the first 36 fixtures broke exactly the two fixtures added afterwards (verified). Re-run `removed` verdicts when the
   corpus changes. The driver skips a row already present for the same (entry, corpus id, baseline id), which is the resume rule.
   The resolved list is per format (the crossref group is appended only when `assign_crossref_numbers()` guard in `main.lua`), so
   the loop, the profile\'s assembly and the `formats` column all resolve per format; "one union list" means the same names
   through the same per-format conditional. Plural `filters=` entries cannot be dropped by their parent name from the trace (their
   sub-passes appear as `name-j`); the granularity is the parent entry (plan 05). Bundle members are named `<bundle>/<member>`.
   The columns `gate`, `owner` and `revisit` (plan 03b, which owns the full schema table) feed the profile\'s `excluded` table.
   The ledger\'s key is `entry`; the dump\'s key is `name`; `origin` is a field of the dump, not a ledger column.
6. Combine all removals together (interactions are possible); bisect with delta debugging if the
   combination fails; then the full gate (per-crate clippy and nextest, then the workspace run).
7. One union list first; per-format lists only if they pay (the profile\'s assembly already branches
   on format, so this is largely settled).
8. Q1 parity and write-up: show Q1\'s tests or differential results unchanged and write the
   keep-reasons from the ledger.

## The loop driver

The loop is driven by a script, with these commands and inputs; the open items are in the checklist.

- **One entry omitted:** plan 03a\'s mechanism is a profile `assembly`. The loop generates a throwaway profile (or edits
  a copy of `filter-host/`) per entry and passes it to plan 04a\'s replay with
  `replay --share-dir DIR --template-dir NAME=DIR --stderr-out FILE`, adding `--param NAME=VALUE` for `quarto-cli-path`
  (plan 04a). **These options do not exist in this tree yet**; they land with plan 04a, which is why this plan starts
  after it.
- **Corpus:** the committed recordings (24 sets plus `share/`, under
  `crates/quarto-core/tests/fixtures/pandoc-recordings/recordings`) plus the fixtures plan 04b adds, which include latex and beamer fixtures (decision 165). Main re-recorded them, so all 24 now reference one share tree; take the ids from the current set. The 36-44, 68 and 98
  recording counts elsewhere in this plan are scratch-run history, not the corpus of record. The corpus hash is
  plan 04b\'s `corpus_id` (the hash of `recordings/corpus-manifest.json`). The cached engine-free Q1 smoke set of plan 04b is outside it and is not evidence (decision 135).
- **Cost:** the ledger has 133 names (134 after decision 37\'s split of `resourceRefs()`), 75 entries and 58 members, so a full
  loop is about 133 rows at about 5 s, roughly 11 minutes of replay (and `--no-fail-fast` gate runs on top). Plan 03b\'s bootstrap
  ledger counts the same names.
- **Per-entry gate:** the identity oracle (replay, outputs plus stderr) only; the cargo gate runs on combined batches,
  not per entry ("Mechanics").

## What a removal is

(Plans 03a, 03b and 05 facts.)

- Dropping a name from the list is not dropping the filter: construction side effects (the
  load-time `filter = x()` calls), marker entries that carry behavior (`post-quarto` is a marker
  and `file_metadata()`), and the unguarded `param("quarto-filters").entryPoints` loop all survive a
  list edit. Decide whether a removal is from the list, from the registry, or both; with the
  profile it is the list.
- State-only entries (`flags`, the init entries) change nothing by themselves. Dropping `flags` silently disables the 18 gate
  definitions in `main.lua` (verified count), so such a removal is explicit and tested in combination.
- **Ten** true gate parameters are never set by Rust (absent means off). The re-check (grep of the `insert` and `json!` sites in
  `pandoc_filters/`, `pandoc_target/` and `pandoc_write.rs`, zero hits each) found none emitted for `keep-hidden`,
  `remove-hidden`, `clear-hidden-classes`, `is-shiny-python`, `llms-txt`, `manuscript-url`, `notebook-links`,
  `clear-cell-options`, `custom-writer` and `has-bootstrap`, and each is confirmed as a true gate. **`drafts` and
  `html-table-processing` are not gates:** `normalize/draft.lua:8` reads `param('drafts') or {}` (only the project-level list; the
  draft filter itself is live, and epub runs it), and `astpipeline.lua:221` processes HTML tables unless the parameter is
  `"none"`, so an unset parameter means on. `html-table-processing: none` is a user option that q2 never forwards. A parse of
  every `param(...)` read in the carried filters (75 keys at the time of writing; re-run it against the current blob, which `insert_language_filter_params` grew), against the decoded params of the 24 recordings and the Rust string
  literals, also found these never-set gates: `shiny-python-exec`, `unroll-markdown-cells`, `cites-index-file`,
  `refs-target-identifier`, `ojs`, `fig-responsive`, `produce-source-notebook`, `ipynb-title-block`, `dashboard`,
  `use-asciidoc-native-cites` and `output-location` (the whole filter sits behind `isRevealJsOutput()`), and two hidden "must stay
  unset" cases: `crossref-input-type` (Q1\'s TypeScript sets `"qmd"` for `.qmd` files; `crossref/qmd.lua` would index `#| label:`
  blocks that Rust\'s `crossref_index` already indexed) and `execution-engine` (the gate is the value `knitr`; q2 sends
  `markdown`). Document-level options Q1 forwards as params and q2 never does (`tbl-colwidths`, `code-fold`,
  `html-table-processing`, `fig-pos`, `fig-env`, `fig-align`, and others) are gaps, not inert entries; whether to forward them is
  a scope question for the Tier 2 sessions. A literal-key grep also finds keys the filters read but Rust does not emit:
  `adaptive-text-highlighting`, `cites-index-file`, `refs-target-identifier`, `code-fold`, `crossref-input-type`,
  `crossref-resolve-refs`, `draft-mode`, `fig-responsive`, `has-resource-path`, `html-math-method`, `ipynb-title-block`,
  `lua-profiler-output`, `notebook-context`, `ojs`, `output-location`, `produce-source-notebook`, `shiny-python-exec`
  and `shortcodes` (`toc-title-document` and `code-summary` are no longer in this list: `insert_language_filter_params` in `params.rs` now emits them, with every `callout-*`, `crossref-*` and `environment-*` language term, at the top level of the blob, mirroring Q1\'s `languageFilterParams`; the TeX family reads those terms) (`listings` reaches pandoc as `--listings` through `format_defaults.rs:418`, not as a
  filter parameter; a grep for literal keys does not cover `param(kFoo)` constant reads; `normalize/draft.lua` reads `meta.draft`
  and `meta["draft-mode"]` from the document, and the `drafts` parameter is only the project-level list). These entries are inert
  by design today. A front-end change that starts setting a parameter silently activates them, so the ledger records the parameter
  beside the entry, and each `inert` entry carries a q2 test that the gate key is absent (plan 03b, "Excluded entries").

## Evidence rules (decision 76)

Per verdict kind, what the loop must record, and what makes the evidence non-vacuous. Each of these would otherwise be satisfiable
by an entry that never ran.

- **`kept`.** Needs a q2-reachable fixture where removal changes output (plan 04b). `reach` (a ledger column, defined in plan 06a)
  is `q2`, `synthetic` or `none`. An entry that only a synthetic fixture exercises is q2-dead: it is removable and listed as
  excluded with the reason "Rust pre-empts". The pre-empted list (plan 04b) is: `post-render-docx-fixups` is q2-reachable through
  `fig-alt` and is `kept`; `pre-shortcodes-filter` has `reach: none` (its gate flag is never set) and
  `crossref-preprocessTheorems` has no fixture yet, so neither can be called q2-dead from a fixture result alone.
- **`removed`.** The old rule was "output identical across the corpus and q2 tests pass", which is vacuous whenever the
  entry never runs on any fixture of a format: removing the 62 entries that were inert on the first 36 fixtures broke
  exactly the two fixtures added afterwards, and the leave-one-out corpus covers eight formats, docx, epub, pptx, typst, gfm, odt, latex and beamer (plan 04b; the TeX family joins the corpus, decision 165), so
  a LaTeX-only entry (`post-render-latex-fixups`, `layout-meta-inject-latex-packages`) shows
  identical output by construction at the per-entry stage and is covered by the TeX tier below. **Decision 76:** `removed` needs census `ran = true` (for a member, the per-member `ran` of decision 126) and the
  gate true on at least one q2-reachable fixture of every format the profile still serves, or the gate key proved absent
  by the `inert` test; TeX-family names run the TeX tier in the per-entry run or are pinned by the pin class below.
- **`inert`.** Plan 03b\'s test builds the blob for each corpus format and asserts the gate key is absent. That is vacuous for
  formats outside the corpus and for fixtures that do not use the feature, so the blob is built from a fixture that does
  use the feature (a document with code-fold, a notebook link, and so on), and the test fails if q2 emits the key. For flag gates, the
  test that the flag stays false runs on a fixture that contains the trigger node.
- **`excluded-pending`.** The entry stays in the list and runs; it has no table row (decision 74). Its ledger row names a fixture that makes it run (the census "ran" column), so the Tier 2 ruling can read the evidence.
- **`dropped`.** Rust has a twin. Record a named Rust test or transform path, plus a fixture showing the Lua output equals
  Rust\'s, in `evidence`.
- **Review queue.** A diff file under `06-pruning/review/<entry>.diff`.
- **`formats`.** Valid per format only if the trace shows the entry self-gated; see plan 06a\'s open question about
  which census column that check reads.

## Whole-bundle removal (decision 75)

Plan 05 forbids naming a bundle by its parent in an assembly (name its members), so dropping a whole bundle means
excluding every member. Leave-one-out proves single-member removal only: a removal of all members of, for example,
`pre-combined-figures-theorems-etc` together is a joint removal with no per-name evidence. A whole-bundle removal is
therefore **one ledger row on the parent with `members_removed: [...]`**, verified by the combined run (stage 6, above);
plan 03b\'s `gen-excluded` expands it to member rows for the `excluded` table. Members of an excluded parent are
classified by the parent row; no member row is written for them by hand.

## Ledger pin classes

A "keep, needed by X" class, because inertness on the corpus is not the same as safe to remove:

- **Subfloat compatibility.** `crossref-preprocess-floats` is the only writer of `parent_id` and
  `has_subfloats` (`bd-plcqhfcn`); the group does not run for external-numbering formats, so a
  corpus without a subfloat fixture ranks it inert ([note](research-subfloat-numbering-gap.md)).
- **TeX marker pairs.** The entries that emit the `tex_fixup` markers (six pairs in plan 03b\'s table;
  20 Rust slots in all), plus the crossref group, `post-render-latex-fixups`,
  `layout-meta-inject-latex-packages` and `post-render_extended_nodes`. This class reads from plan
  03b\'s q2-owned slot-to-entry mapping file, so the link is machine-checkable.
- **Parameters the TeX family reads** (`pdf-engine`, `reference-location`, `citation-location`,
  `text-highlighting`, `cite-method`, `number-sections`, `number-depth`).

## Oracles

The gate set includes the replay identity mode and recordings (plan 04a), with latex and beamer in the replay corpus, the census and this loop (decision 165), and the TeX oracle:
`tex_goldens/*` (15 modules plus `mod.rs`; it lives in `crates/quarto-core/tests/integration/tex_goldens/`, so the quarto-core nextest command runs it, not the `-p quarto` one) and the 98-document Q1 LaTeX smoke tier, run by
the `crates/quarto/tests/integration/tex_*` tests, both refreshed at Q1\'s head by plan 00. Any Lua byte
change, pruning or list change shows up there. `tex_goldens::corpus` is network-gated: with the gate closed (`QUARTO_NO_NETWORK=1`, or an unreachable mirror) it skips and the run still passes, so the gate runs set `QUARTO_REQUIRE_NETWORK=1` (a closed gate then fails), or inspect the skip ledger; otherwise a green TeX oracle can be vacuous.

## Tiers (concept, not decisions)

The user asked for two tiers: filters that should obviously be excluded, and filters that should
arguably be excluded.

- **Tier 1, obviously excluded:** machine-checkable. Entries that never change the document on any
  corpus fixture and are provably gated off by parameters q2 does not set; entries whose work Rust
  verifiably already does (removing them leaves output identical, or fixes a double-wrap); the
  shortcode, include, conditional-content, and profile filters, which have Rust equivalents.
- **Tier 2, arguably excluded:** needs a human decision. Front-end features q2 has not built yet
  (excluding them deliberately regresses q2 output until Rust catches up, a roadmap decision, not a
  pruning one); filters where Q1 and Q2 interfere (the golden is itself wrong); bundled entries
  where excluding the front-end half needs the bundle split.

The user\'s stated principle: format-agnostic, front-end features that exist in Q1 but not in q2 are **missing q2 features**, and
should leave q2\'s list *because* q2 needs to implement them. Until Rust has them, option 1 (keep the Q1 Lua running in pandoc)
carries them; the destinations are option 2 (a Rust transform) or option 4 (drop deliberately). A pampa-hosted Lua stage (option
3) is out of scope. Filters that are writer-side (raw HTML table conversion, `code_filename`, the late `fig-alt` consumers, the
non-HTML layout panels) stay in pandoc until a writer replaces them. The user chose to leave all per-filter decisions to separate
sessions. So this plan specifies the loop and its evidence format only. Tier-2 entries start in an `excluded-pending` ledger state
and stay in q2\'s list until a human rules on them ([Tier-2 note](research-tier2-front-end-features.md)).

## Mechanics (measured costs are from scratch runs)

- **The gate set for a combined run.**
  1. The identity oracle (plan 04a: replay, outputs plus stderr): seconds.
  2. Rust tests against a **recorded baseline failure set**. Run once on the unpruned tree
     `cargo nextest run -p quarto-core --no-fail-fast -E 'binary(integration) & !(test(/^julia_engine_e2e::/) | test(engine_output_parity::parity_julia_cell_and_inline_span))'`
     (the exclusion is what the `julia-shared-transport` override in `.config/nextest.toml` already isolates), plus
     `-p quarto -E 'binary(integration) & test(tex_)'`; save the failing test names to `target/pruning/<run_id>/baseline-failures.txt` (that command creates it; the loop reads it); the gate is "no failure outside the baseline set". The claim that the Julia tests fail on the reference machine is
     not verified.
  3. `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo fmt --all -- --check`, `cargo nextest run -p xtask` for `gen-excluded`, and the Windows cross-check `cargo clippy -p quarto-core -p xtask --all-targets --target x86_64-pc-windows-msvc -- -D warnings` (the drift test compares generated Lua text, so build paths with `Path::join` and normalize line endings in `--check`; `.claude/rules/cross-platform.md`). New Rust tests go in `crates/quarto-core/tests/integration/<name>.rs`, registered alphabetized in `main.rs`, and run as `-E 'binary(integration) & test(<name>::)'`.
  4. The hub-client WASM gate, as in plan 03b (`cd hub-client && npm run build:wasm && npm run test:wasm`, the `pandocHost.wasm.test.ts` 59 tests, about 12 s; `filter-host` is embedded in the WASM leg, so any profile edit needs it), and `cargo xtask verify` with the WASM leg recommended. If any hub-client TypeScript changes, run `npm run build:all` and add the two-commit changelog entry. Render every edited note with `q2 render --strict` (one call); the `06-pruning/review/<entry>.diff` files are not qmd and live under `target/` or as copied resources.
  5. The workspace `nextest --workspace` stays a recommendation in the pre-push summary; the loop does
     not run it unprompted.
- **Where things live.** The ledger is `crates/quarto-core/filter-host/ledger.jsonl` (decision 53), next to the profile whose `excluded`
  table it generates and outside the embedded `filter-host/filters/` directory, so it is never in the share tree
  or its hash (append-only, one row per entry, corpus and run). It is a build input: the `gen-excluded` xtask
  reads it and a `quarto-core` drift test checks the generated table against it, so it does not live under
  `claude-notes/`. Beside this plan stay the documents: a generated `ledger.md` summary that must pass `q2 render --strict`, and one
  `06-pruning/review/<entry>.diff` per review-queue entry. Run logs and caches live in the spike
  worktree under `target/pruning/<run_id>/` (gitignored) and regenerate from the recorded corpus and
  baseline ids.
- **Cost.** One replay is 0.2 to 0.4 s; one leave-one-out entry over 24 recordings is a median 4.8 s
  (6.9 s over 36 to 44); a full leave-one-out over all 93 entries and 68 recordings took about 15
  minutes (restated for 133 names above); one combined-removal evaluation is about 14 s, so a delta-debugging bisect is minutes. The
  expensive step is the cargo gate, not the replay. Budgets: census 1 minute and no agent; mutation
  calibration 2 minutes of script plus about 2 hours of fixture authoring in one agent session;
  leave-one-out 15 to 30 minutes, a script, no agent; combined run and bisect under 10 minutes of
  replay plus one gate run, plus one agent for the review-queue diffs; the keep-reasons write-up one
  agent. Agents are for fixtures and the review queue, not for running replays.

## Test specification (first)

Derived from the rules above; this plan has no tests of its own beyond the driver\'s.

- [ ] **`reach` derivation (decision 126).** With a hand-written `census.jsonl` and `recordings/corpus-manifest.json`, the driver writes `reach = q2` for an entry whose `ran` is true on a fixture of class `q2-reachable`, `synthetic` for one that ran only on `synthetic` fixtures, and `none` for one that never ran; a member uses its per-member `ran`. The join key is `(fixture, format)`. The driver refuses to append a `kept` verdict whose `reach` is not `q2` (the evidence rule above).

- [ ] **Resume rule.** A row already present for the same (entry, `corpus_id`, `baseline_share_tree_id`) is skipped by
  the driver.
- [ ] **Non-vacuous removal.** A `removed` verdict for an entry that never ran (census `ran = false` on every fixture of
  a format the profile still serves) is rejected by the driver unless the `inert` test passes.
- [ ] **Whole-bundle row.** A parent row with `members_removed` expands to member rows through `gen-excluded` (the
  generator test lives in plan 03b); the combined run is the only evidence accepted for it.
- [ ] **Baseline failure set.** The gate fails on a test outside `baseline-failures.txt` and passes on one inside it.

## Checklist

- [ ] **Loop driver.** Write the driver that, per ledger row to judge, generates the throwaway profile variant, runs plan
  04a\'s `replay` with `--share-dir`, `--template-dir` and `--stderr-out`, compares outputs and stderr to the baseline,
  and appends the ledger row (with `corpus_id`, `baseline_share_tree_id`, `reach` and `evidence`). It is a script, no agent. Before it judges any row it reads plan 06a's `census.jsonl` and plan 04b's `recordings/corpus-manifest.json`, joins them on `(fixture, format)`, and derives `reach` per entry (members by their per-member `ran`) for each row it appends. Where it lives (script or xtask), and its resume and ledger-append code, are decided when this item starts and recorded here; no other plan names it.
- [ ] **Generators.** `ledger.md` (the summary that must pass `q2 render --strict`) and `06-pruning/review/<entry>.diff` per
  review-queue entry.
- [ ] **Throwaway-branch layout** for the combined run and the bisect.
- [ ] Run stage 5 (leave-one-out) over the corpus of record, starting with census no-ops, then the audit\'s inert list,
  then the rest; Required entries (plan 03a) are skipped.
- [ ] Run stage 6 (combine, bisect with delta debugging, the full gate set) and record whole-bundle rows.
- [ ] Run stage 8: show Q1\'s tests or differential results unchanged and write the keep-reasons from the ledger.
- [ ] Tier 2 entries stay `excluded-pending` until the user rules; do not decide them here.

## What this stub is missing before it is a real plan

- A corpus broad enough that "inert" means something. Plan 04b now lists the gap fixtures and the engine-free Q1 set; only
  q2-reachable fixtures count as evidence for `kept` (the evidence rules, below).
- Throwaway-branch layout for the combined run and the bisect.
- Granularity over bundle members needs plan 05 (leave-one-out over the default list\'s entries needs nothing
  new; the entry counts at v1.11.6 and at Q1\'s head are in plan 03a, in the paragraph that says Q1\'s own `main.lua` builds 94 top-level entries at the base against 90 at v1.11.6, and are not restated here).
- The driver, its home and its resume code (see the checklist).

## Ledger rules

- **The ledger generates the profile\'s `excluded` table**, one way, through a small xtask (plan 03b). Mapping (decision 74):
  `removed` becomes `dropped` if `side == rust` (Rust has a twin) and `inert` otherwise (the gate is absent); `excluded-pending`,
  `kept` and review-queue entries stay in the list and never reach the table; `formats` becomes the optional `formats` list;
  `evidence` and `run_id` stay in the ledger. Required entries (plan 03a) are skipped by leave-one-out. "Latest corpus" is the
  `corpus_id` of the last real row in file order (plan 03b).
- **Side values** are `rust`, `lua`, `undecided` and `rust-relies-on-lua`. Recorded sides:
  - `engine_escape` (member of `pre-combined-figures-theorems-etc`): `rust`; q2\'s profile drops the member.
    Cost: doubled braces show in typst and docx text, with a warning; Q1 is unaffected.
  - Para image handler (`normalize-combine-2/parse_floatreftargets`): `lua`, kept, with the Rust workaround
    `image_alt_encode.rs`; revisit when plan 05 makes the member droppable and the TeX tier shows what else
    needs it.
  - `finalize-bookCleanup`: `rust-relies-on-lua`, kept (Rust emits an empty `Para` that the Lua strips;
    observed on `shortcodes-pptx` only; the entry is also a `SPLIT` row).
  - Authors normalized twice (`normalize`): `undecided`. The `normalize` split (plan 05) allows dropping the
    citation and license steps while authors stay.
  - The `.hidden` footnote: parked with the ruling on `strip-notes-from-hidden`.
- The four-signal screen\'s ruling and its by-hand results are in [plan 06a](06a-census.md).

## Open design questions

None open in this plan beyond the remaining Tier 2 and interference rulings, which are the user\'s. The ledger bootstrap (epic
decision 42): plan 03b writes a bootstrap ledger with one `kept` row per registry name and extends the schema with `gate`,
`owner`, `revisit` and `formats`, so this plan, which does not gate the push, only appends rows. The ledger lives at
`crates/quarto-core/filter-host/ledger.jsonl`, next to the profile (decision 53). The driver\'s home is open (checklist).
