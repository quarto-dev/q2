---
title: '06 - Evidence-gated pruning loop (stub)'
date: 2026-11-19
date-modified: 2026-11-24
description: 'Stub: an iterative, unattended spike that shrinks the list in q2''s host profile one entry or member at a time, recording each verdict and its evidence in a resumable ledger, and never accepting a behavior change on its own.'
status: draft  # Stub from the 2026-10-05 and 2026-11-19 discussions; depends on plans 04, 05 and 03 and on the user's Tier 2 and interference rulings; does not gate the repo's first push.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Repos changed:** q2 only for the verdicts (they edit q2\'s profile, not the shared repo); the shared
repo only if a removal needs a split that plan 05 did not provide. Throwaway branch; durable pieces
re-landed.
**Depends on:** plans [04](04-replay-oracle.md), [05](05-bundle-splitting.md),
[03](03-registry-and-assembly.md)
**Runs:** after plan 03; it edits only q2\'s profile, so it can run before or after the repo\'s first push

## Goal

Find a near-minimum list of Q1\'s Lua filters for q2\'s profile such that q2\'s tests still run for
all non-HTML formats (pandoc HTML output is excluded: q2 generates HTML itself and the
compatibility mode is not exposed), and Q1\'s own tests still run on Q1\'s default list. It does not
need to be a clean job; it is a spike. Its output is the outline of what q2 needs.

Because the list lives in q2\'s profile, pruning changes no shared file. That is one of the design\'s
benefits: the shared repo is not edited for q2\'s sake, and Q1 is untouched by construction.

## Rules for unattended running (from the 2026-10-05 discussion)

- Never edit Rust or Q1\'s default list; never push. Commit per accepted batch on the spike branch.
- The default verdict for an entry or member is **keep**. A removal needs a recorded identical-output
  verdict.
- Each stage has a budget and a stop rule (for example, a full pass finds no new removals). Long
  runs write to a log.
- Tell any forked agent not to spawn sub-agents.
- If more trace data is needed, stop and land it as a separate foundational commit (epic rule).
- Every removal gets one of three verdicts: **removed** (output identical across the corpus and q2
  tests pass), **kept** (the removal breaks something), or **review queue** (tests pass but output
  differs; the filter stays and the diff goes to a file for a human). The loop never decides alone
  to accept a behavior change.

## Stages sketched in the 2026-10-05 session

1. Corpus and identity oracle (plan 04).
2. Census over the corpus (plan 04).
3. Registry granularity (plan 05).
4. Oracle calibration by mutation check (plan 04).
5. Leave-one-out with a ledger, starting with census no-ops, then the audit\'s inert list, then the
   rest. Ledger fields: `entry`, `tier`, `reason`, `evidence`, `needs_rust`, `run_id`, `verdict`,
   plus `when` (decision 65: an omission under a truthy parameter, such as row 9\'s `single-file-book`), `formats` (a removal is "keep for typst, epub and tex", valid per format only if the trace
   shows the entry self-gated, since about 16 `post-render-*` constructors return `{}` on a mismatch)
   and `side` (`rust`, `lua`, `undecided`, plus `rust-relies-on-lua` for the reverse direction:
   `finalize-bookCleanup` strips an empty `Para` that Rust emits, and dropping it changes
   `shortcodes-pptx`; from plan 04\'s interference screen; the user decides it). Every row also carries
   `corpus_id` (a hash of the recording-set manifest) and `baseline_share_tree_id`, because a verdict
   is only as good as the corpus it was computed on: removing the 62 entries that were inert on the
   first 36 fixtures broke exactly the two fixtures added afterwards (verified 2026-11-24). Re-run
   `removed` verdicts when the corpus changes. The driver skips a row already present for the same
   (entry, corpus id, baseline id), which is the resume rule. The resolved list is per format (the
   crossref group is appended only when `assign_crossref_numbers()` guard in `main.lua`), so the
   loop, the profile\'s assembly and the `formats` column all resolve per format; "one union list"
   means the same names through the same per-format conditional. Plural `filters=` entries cannot be
   dropped by their parent name from the trace (their sub-passes appear as `name-j`); plan 05 ruled the
   granularity on 2026-11-24: the parent entry. Bundle members are named `<bundle>/<member>`.
6. Combine all removals together (interactions are possible); bisect with delta debugging if the
   combination fails; then the full gate (per-crate clippy and nextest, then the workspace run).
7. One union list first; per-format lists only if they pay (the profile\'s assembly already branches
   on format, so this is largely settled).
8. Q1 parity and write-up: show Q1\'s tests or differential results unchanged and write the
   keep-reasons from the ledger.

## What a removal is

(Plan 03 and 05 facts.)

- Dropping a name from the list is not dropping the filter: construction side effects (the
  load-time `filter = x()` calls), marker entries that carry behavior (`post-quarto` is a marker
  and `file_metadata()`), and the unguarded `param("quarto-filters").entryPoints` loop all survive a
  list edit. Decide whether a removal is from the list, from the registry, or both; with the
  profile it is the list.
- State-only entries (`flags`, the init entries) change nothing by themselves. Dropping `flags`
  silently disables the 18 gate definitions in `main.lua` (verified count; the earlier figure of 19
  was wrong), so such a removal is explicit and tested in combination.
- **Ten** true gate parameters are never set by Rust (absent means off). The 2026-11-20 re-check (grep
  of the `insert` and `json!` sites in `pandoc_filters/`, `pandoc_target/` and `pandoc_write.rs`, zero
  hits each) found none emitted for `keep-hidden`, `remove-hidden`, `clear-hidden-classes`,
  `is-shiny-python`, `llms-txt`, `manuscript-url`, `notebook-links`, `clear-cell-options`,
  `custom-writer` and `has-bootstrap`, and the 2026-11-24 review confirmed each as a true gate.
  **`drafts` and `html-table-processing` are not gates:** `normalize/draft.lua:8` reads
  `param('drafts') or {}` (only the project-level list; the draft filter itself is live, and epub runs
  it), and `astpipeline.lua:221` processes HTML tables unless the parameter is `"none"`, so an unset
  parameter means on. `html-table-processing: none` is a user option that q2 never forwards. The review
  (a parse of every `param(...)` read in the carried filters, 75 keys, against the decoded params of the
  24 recordings and the Rust string literals) also found these never-set gates: `shiny-python-exec`,
  `unroll-markdown-cells`, `cites-index-file`, `refs-target-identifier`, `ojs`, `fig-responsive`,
  `produce-source-notebook`, `ipynb-title-block`, `dashboard`, `use-asciidoc-native-cites` and
  `output-location` (the whole filter sits behind `isRevealJsOutput()`), and two hidden "must stay
  unset" cases: `crossref-input-type` (Q1\'s TypeScript sets `"qmd"` for `.qmd` files; `crossref/qmd.lua`
  would index `#| label:` blocks that Rust\'s `crossref_index` already indexed) and
  `execution-engine` (the gate is the value `knitr`; q2 sends `markdown`). Document-level options Q1
  forwards as params and q2 never does (`tbl-colwidths`, `code-fold`, `code-summary`,
  `html-table-processing`, `fig-pos`, `fig-env`, `fig-align`, and others) are gaps, not inert entries;
  whether to forward them is a scope question for the Tier 2 sessions.
  A literal-key grep also finds keys the filters read but Rust does not emit: `adaptive-text-highlighting`,
  `cites-index-file`, `refs-target-identifier`, `code-fold`, `code-summary`, `crossref-input-type`,
  `crossref-resolve-refs`, `draft-mode`, `fig-responsive`, `has-resource-path`, `html-math-method`,
  `ipynb-title-block`, `lua-profiler-output`, `notebook-context`, `ojs`, `output-location`,
  `produce-source-notebook`, `shiny-python-exec`, `shortcodes` and `toc-title-document` (`listings`
  reaches pandoc as `--listings` through `format_defaults.rs:418`, not as a filter parameter; a grep
  for literal keys does not cover `param(kFoo)` constant reads; `normalize/draft.lua` reads
  `meta.draft` and `meta["draft-mode"]` from the document, and the `drafts` parameter is only the
  project-level list). These entries are inert by design today. A front-end change that starts
  setting a parameter silently activates them, so the ledger records the parameter beside the entry,
  and each `inert` entry carries a q2 test that the gate key is absent (plan 03, "Excluded entries").

## Ledger pin classes

A "keep, needed by X" class, because inertness on the corpus is not the same as safe to remove:

- **Subfloat compatibility.** `crossref-preprocess-floats` is the only writer of `parent_id` and
  `has_subfloats` (`bd-plcqhfcn`); the group does not run for external-numbering formats, so a
  corpus without a subfloat fixture ranks it inert ([note](research-subfloat-numbering-gap.md)).
- **TeX marker pairs.** The entries that emit the `tex_fixup` markers (six pairs in plan 03\'s table;
  20 Rust slots in all), plus the crossref group, `post-render-latex-fixups`,
  `layout-meta-inject-latex-packages` and `post-render_extended_nodes`. This class reads from plan
  03\'s q2-owned slot-to-entry mapping file, so the link is machine-checkable.
- **Parameters the TeX family reads** (`pdf-engine`, `reference-location`, `citation-location`,
  `text-highlighting`, `cite-method`, `number-sections`, `number-depth`).

## Oracles

The gate set includes the replay identity mode and recordings (plan 04) and the TeX oracle:
`tex_goldens/*` (15 modules plus `mod.rs`, 53 snapshots) and the 51-document Q1 LaTeX smoke tier, run by
the `crates/quarto/tests/integration/tex_*` tests, both refreshed at Q1\'s head by plan 00. Any Lua byte
change, pruning or list change shows up there.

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

The user\'s stated principle (2026-10-05), confirmed 2026-11-20: format-agnostic, front-end features that
exist in Q1 but not in q2 are **missing q2 features**, and should leave q2\'s list *because* q2 needs to
implement them. Until Rust has them, option 1 (keep the Q1 Lua running in pandoc) carries them; the
destinations are option 2 (a Rust transform) or option 4 (drop deliberately). A pampa-hosted Lua stage
(option 3) is out of scope. Filters that are writer-side (raw HTML table conversion, `code_filename`,
the late `fig-alt` consumers, the non-HTML layout panels) stay in pandoc until a writer replaces them.
On 2026-11-19 the user chose to leave all per-filter decisions to separate sessions. So this plan
specifies the loop and its evidence format only. Tier-2 entries start in an `excluded-pending` ledger
state and stay in q2\'s list until a human rules on them
([Tier-2 note](research-tier2-front-end-features.md)).

## Mechanics (settled in the 2026-11-24 review; measured costs are from scratch runs)

- **The gate set for a combined run.**
  1. The identity oracle (plan 04: replay, outputs plus stderr): seconds.
  2. Rust tests against a **recorded baseline failure set**. Run once on the unpruned tree
     `cargo nextest run -p quarto-core --no-fail-fast -E 'binary(integration) & !(test(/^julia_engine_e2e::/) | test(engine_output_parity::parity_julia_cell_and_inline_span))'`
     (the exclusion is what `.config/nextest.toml:79` already isolates), plus
     `-p quarto -E 'binary(integration) & test(tex_)'`; save the failing test names to `target/pruning/<run_id>/baseline-failures.txt` (that command creates it; the loop reads it); the gate is "no failure outside the baseline set". The claim that the Julia tests fail on the reference machine is
     not verified.
  3. `cargo clippy -p quarto-core -p xtask --all-targets -- -D warnings`, `cargo nextest run -p xtask` for `gen-excluded`, and the Windows cross-check `cargo clippy -p quarto-core -p xtask --all-targets --target x86_64-pc-windows-msvc -- -D warnings` (the drift test compares generated Lua text, so build paths with `Path::join` and normalize line endings in `--check`; `.claude/rules/cross-platform.md`). New Rust tests go in `crates/quarto-core/tests/integration/<name>.rs`, registered alphabetized in `main.rs`, and run as `-E 'binary(integration) & test(<name>::)'`.
  4. The hub-client WASM gate, as in plan 03 (`cd hub-client && npm run build:wasm && npm run test:wasm`, the `pandocHost.wasm.test.ts` 59 tests, about 12 s; `filter-host` is embedded in the WASM leg, so any profile edit needs it), and `cargo xtask verify` with the WASM leg recommended. If any hub-client TypeScript changes, run `npm run build:all` and add the two-commit changelog entry. Render every edited note with `q2 render --strict` (one call); the `06-pruning/review/<entry>.diff` files are not qmd and live under `target/` or as copied resources.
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
  minutes; one combined-removal evaluation is about 14 s, so a delta-debugging bisect is minutes. The
  expensive step is the cargo gate, not the replay. Budgets: census 1 minute and no agent; mutation
  calibration 2 minutes of script plus about 2 hours of fixture authoring in one agent session;
  leave-one-out 15 to 30 minutes, a script, no agent; combined run and bisect under 10 minutes of
  replay plus one gate run, plus one agent for the review-queue diffs; the keep-reasons write-up one
  agent. Agents are for fixtures and the review queue, not for running replays.

## Census and interference screen (moved here from plan 04, ruled 2026-11-30)

Plan 04 holds the specification (its "interference screen" and trace sections); this plan builds and runs both,
after plans 05 and 03 and before the leave-one-out loop. Neither gates the push.

- [ ] **Census.** Wrap every registry entry (plan 03\'s registry) to hash the document before and after it runs,
  optionally on top of `QUARTO_TRACE_FILTERS`; record entries that never change it, with "ran", "changed AST"
  and "changed output" as separate columns. State-only entries (the init group) are not no-ops by this measure;
  leave-one-out catches them. Test: a synthetic entry that provably changes nothing is flagged a no-op; one that
  changes a node is not. The trace names are runtime display names, not registry names, so the wrapper maps them with three rules: match `display_name` exactly first, and only then `display_name .. "-" .. j` for entries with `plural = true` (a suffix-strip regexp mis-attributes the real names `normalize-combine-2`, `normalize-combined-1` and `finalize-combined-1`; test: `normalize-combine-2` maps to itself); the duplicate "manuscript filtering" (`main.lua:654` and `658`) shares one display name, so key on list position (the nth occurrence is the nth list element); and a bundle is one traced element, so its members get no "ran" or "changed" value (only leave-one-out evidences them). The census needs plan 04\'s trace commit (the Rust payload of PR 1271 is not in this branch\'s tree), so this census depends on that commit; `pre-ast` (the vault artifact) and
  `quarto2-wire-shim` appear in the trace but are not ledger names (the shim entries are registry names with `origin = "profile"` in the dump, plan 05 "Schemas", and classification skips them). A thin `QUARTO_TRACE_FILTERS` census over the
  24 recordings reproduced plan 04\'s counts in round 4: 75 names ran and 18 changed the AST (18 s for 24 traced
  replays).
- [ ] **Interference screen**, four signals; signal 4 (member-level leave-one-out output diff) needs plan 05\'s
  member names. Calibrate on `engine_escape`, authors-twice and the Para image handler: it flags `engine_escape`
  by signal 2 (bundle level), and authors-twice and the Para handler by signal 4 (the Para handler needs the
  un-respelled `imx`-style fixture). Record the calibration results here.

## What this stub is missing before it is a real plan

- A corpus broad enough that "inert" means something. Plan 04 now lists the gap fixtures and the
  engine-free Q1 set; only q2-reachable fixtures count as evidence for `kept` (ruling 27, below).
- Throwaway-branch layout for the combined run and the bisect.
- Granularity over bundle members needs plan 05 (leave-one-out over the default list\'s entries needs nothing
  new; 93 at v1.11.6, 94 at Q1\'s head).

## Rulings of 2026-11-24

- **Evidence rule.** A `kept` verdict needs a q2-reachable fixture (plan 04). The ledger gains a `reach`
  column (`q2`, `synthetic`, `none`). An entry that only a synthetic fixture exercises is q2-dead: it is
  removable and listed as excluded with the reason "Rust pre-empts". The round-2 review corrected the
  pre-empted list (plan 04): `post-render-docx-fixups` is q2-reachable through `fig-alt` and is `kept`;
  `pre-shortcodes-filter` has `reach: none` (its gate flag is never set) and `crossref-preprocessTheorems`
  has no fixture yet, so neither can be called q2-dead from a fixture result alone.
- **The ledger generates the profile\'s `excluded` table**, one way, through a small xtask (plan 03).
  Mapping: `removed` becomes `inert` (the gate is absent) or `dropped` (Rust has a twin);
  `excluded-pending` becomes `pending`; `kept` and review-queue entries stay in the list and never reach the
  table; `formats` becomes the optional `formats` list; `evidence` and `run_id` stay in the ledger. Required
  entries (plan 03) are skipped by leave-one-out.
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
- **The screen has four signals** (plan 04), so the interference list that fills `side` includes the
  member-level leave-one-out diff. Run by hand in round 2 (35 members, on a 98-recording scratch corpus, not the 24
  committed recordings; round 3\'s registry has 58 members, so rerun it when plan 05 lands), signal 4 flags three
  candidates beyond the calibration targets, for the user\'s Tier 2 sessions: `docx_callout_and_table_fixup`
  (7 outputs: callouts, subfloat, cw, lp and synthetic docx), `table_classes` (4: executed-cell `tbl-cap`
  fixtures and one `tbl-colwidths` fixture) and `line_numbers` (1: `t2-ln-typst`, the same fixture
  `engine_escape` flags). It also shows that the author step\'s visible contribution is `biblio-config` (50
  docx and pptx `custom.xml` differences), while `labels` changes nothing because Rust supplies it, and that
  with Q1\'s head `authors.lua` the author-normalization sub-step changes no output on that corpus. Many
  members show zero because the corpus has no book fixture, which is a corpus gap, not inertness. The row 9 split
  (decision 37) adds the members `init-metadata-resource-refs/resource_refs_image` (q2 drops it) and
  `init-metadata-resource-refs/resource_refs_raw` (q2 keeps it); the ledger uses those names, and the book
  fixture of plan 04 is what makes them testable.

## Open design questions

None open in this plan beyond the remaining Tier 2 and interference rulings, which are the user\'s. The ledger
bootstrap was ruled on 2026-11-30 (epic decision 42): plan 03 writes a bootstrap ledger with one `kept` row per
registry name and extends the schema with `gate`, `owner`, `revisit` and `formats`, so this plan, which does not
gate the push, only appends rows. The ledger lives at `crates/quarto-core/filter-host/ledger.jsonl`, next to the profile (ruled
2026-12-01, decision 53).
