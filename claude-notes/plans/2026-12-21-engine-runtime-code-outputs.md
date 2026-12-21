---
title: "Hide engine output instead of dropping it for output: false / include: false"
date: 2026-12-21
status: done
---

## Overview

An OJS cell's output is its compiled definition, which the page runtime executes. The
presenter drops a cell's outputs for `output: false` and `include: false` for every
engine, so a hidden OJS cell never runs and every cell that depends on it fails in the
browser. Quarto 1 never dropped the code. It added a `hidden` class (`output: false`: on the
`.cell` div and the `cell-output` div; `include: false`: on `cell-output`; `echo: false`: on
the source block).

Gordon's decision: core hides the outputs, the engine does not. An engine declares an
optional `recordInfo` boolean, `hidesOutputInsteadOfDropping`. It is a presentation
preference, declared like `interleavesOutput`: when `output: false` or `include: false`
would drop this engine's outputs, core keeps them and wraps them in a hidden container
(an executable-output engine such as OJS needs this).

Strand: bd-kq6z70p2 (out-of-plan follow-up). The q2-ojs engine-side change (drop the
workaround, set the flag) is in another repository and is not part of this plan.

## Review findings (verified against 0ee7c79b8)

origin/main has no commits ahead of this tree, and none touch the presenter, record or
engine directories, so the strand's paths and symbols still hold. The review checked every
item the strand flagged as unverified.

- **Flow of `interleavesOutput`** (the model for the new flag): `RecordInfo` in
  `engine/ts_protocol.rs:596`, then `EngineEntryInput` in `record/builder.rs:75` and `:224`,
  `engine/ts_record.rs:597`, `EngineEntry` in `record/types.rs:135` (serialize-skip-when-false),
  the TS type `TsRecordInfo` in `ts-packages/quarto-engine-host-node/src/types.ts:263` with
  its key list in `wire-parity.test.ts:139`, and the fixture
  `crates/quarto-core/tests/fixtures/ts_wire_parity.json`. The presenter reads it in
  `presenter/cell_step.rs:109`.
- **Where visibility is resolved: three call sites, not one.** `CellVisibility::resolve` in
  `cell_step.rs:68`, `CellVisibility::resolve` in `expansion.rs:127` (expanded cells, fed
  by `render_expanded_unit`), and `CellVisibility::from_flags` in `knitr_inputs.rs:166`
  (cells with recorded options). The strand named only the first. All three need the flag.
- **`output == false` means drop** in `render_cell_whole` (`cell.rs:~192`:
  `if visibility.output { format_outputs_with(..) } else { String::new() }`), and
  `render_cell_interleaved` falls back to whole rendering unless `echo && output`.
- **Live `q2 preview` (open question a): no special handling.** The record splice
  (`stage/stages/record_splice.rs`) calls the same `present_cell_step` as render, then reparses
  the markdown and reconciles it into the AST. A markdown `::: {.hidden}` div arrives as an
  ordinary `Div`. The engine author's report that preview also breaks has the same cause (the
  outputs are dropped before the splice sees them). Not verified in a browser.
- **`.hidden` styling (open question b):** `resources/scss/bootstrap/_bootstrap-rules.scss:1561`
  defines `.hidden { display: none !important; }`, so the class works wherever the Bootstrap
  theme is loaded. With `theme: none` or `theme: pandoc` nothing defines it (settled in D3: class only; the user supplies the CSS).
- **Docs (open question c):** `recordInfo` is not documented under `docs/`.
  `docs/guides/extensions/ts-engines-node.qmd` does not mention it, and `interleavesOutput`
  is documented only in the TSDoc on `TsRecordInfo` and the Rust doc comments. The new flag
  gets the same treatment; a docs page is a separate decision (D4).
- **Pinned test:** `echo_output_and_include_stay_presenter_enforced_for_every_declaration`
  (`cell_step.rs:~647`) uses engines that do not set the flag, so it stays green as written.
- **Corrections to the strand:** the `cell_step.rs` line numbers (`~L68, L93, L109`) are
  right; the three call sites above are the missing part; `presentation_cell_options` and
  `presenter_enforces` stay untouched as the strand said.

## Design

- **Name.** `hidesOutputInsteadOfDropping` on the wire and `hides_output_instead_of_dropping`
  in Rust (chosen by Gordon over `outputIsRuntimeCode`). It declares how core presents the
  engine's output, in the manner of `interleavesOutput`; the doc comment says "hides output
  that `output: false` / `include: false` would otherwise drop".
- **`CellVisibility` gets a new field, not a new meaning for `output`.** Add
  `output_hidden: bool` (default `false` in `VISIBLE`, `false` in `HIDDEN`). Meaning: the
  outputs are emitted, inside a hidden container. `output: false` keeps meaning "drop".
  Most existing literals use `..CellVisibility::VISIBLE`, so they keep compiling; the
  `HIDDEN` const needs the field.
- **`from_flags` and `resolve` take a small rules struct** in place of the bare
  `presenter_enforces_warning: bool`, so the three call sites pass one value:
  `VisibilityRules { presenter_enforces_warning, hides_output_instead_of_dropping }`. With
  `hides_output_instead_of_dropping`: `include: false` gives `{echo: false, output: true, output_hidden: true, warning: false}`;
  `output: false` gives `{echo, output: true, output_hidden: true, warning: false}`.
  `echo: false` is unchanged.
- **Wrapper.** In `render_cell_whole`, when `output_hidden`, wrap the formatted outputs in
  `::: {.hidden}` before building the body. A cell that is otherwise empty (include false)
  still gets its `.cell` wrapper, now holding only the hidden div; that matches Quarto 1's
  `hidden` placement closely enough, and an empty-string result would drop the code.
  `render_cell_interleaved` falls back to whole rendering when `output_hidden`.
- **Flag source.** `EngineEntry::hides_output_instead_of_dropping` (absent on the wire means `false`,
  skipped when false, `quarto_record_version` stays 1). Read through
  `engine.is_some_and(|e| e.hides_output_instead_of_dropping)` next to `interleaves_output`; a record
  with no engine entry gets `false`.

## Decisions for you

- **D1.** Name: settled, `hidesOutputInsteadOfDropping`.
- **D2.** Settled: `CellVisibility::output_hidden` plus a `VisibilityRules` struct.
- **D3.** Settled (Gordon): the wrapper carries the class `hidden` only, as in Quarto 1, with no
  inline style. With `theme: none` the user writes the CSS for features that rely on Bootstrap
  conventions, which Quarto 1 documents (quarto-web).
- **D4.** Settled (Gordon: ok, TSDoc only). Docs: TSDoc and Rust doc comments only (matches `interleavesOutput`), or also a
  short section in `docs/guides/extensions/ts-engines-node.qmd`? (Recommended: TSDoc only; the
  page does not cover `recordInfo` today, and a section for one field would be lopsided.)
- **D5.** Settled (Gordon: ok, keep and hide only for HTML targets), verified in phase 2. Non-HTML targets (PDF, Typst, docx): the flag is per engine, not per target. If
  q2 ignores a `.hidden` div there, kept output would print. Options: keep and hide only for
  HTML targets and drop as today for the rest (recommended), or keep for every target. To be
  settled after testing a Typst or PDF render in phase 2 (checklist below).

## Checklist

Phase 1: review (this document)

- [x] Re-verify the strand's paths and symbols against this tree
- [x] Resolve the three open questions by reading code
- [x] Check newer commits on main
- [x] Gordon approves this plan (all of D1 to D5 settled)

Phase 2: tests first (each one is run and seen to fail before its implementation)

- [x] Wire: `RecordInfo.hidesOutputInsteadOfDropping` is optional, absent when false, round-trips
  (copy of `record_info_interleaves_output_is_optional_and_roundtrips`), in `ts_protocol.rs`
- [x] Wire: `EngineEntry` serializes the field only when true and defaults to false on read
  (sibling of `the_engine_declaration_round_trips_and_defaults_to_holding`)
- [x] Wire: the TS parity test and `ts_wire_parity.json` carry `hidesOutputInsteadOfDropping`
- [x] Visibility unit tests in `presenter/visibility.rs`: flag with `output: false` and with
  `include: false` give `output_hidden`; without the flag nothing changes; `echo: false` is
  unaffected; `warning` stays suppressed
- [x] Presenter tests in `cell_step.rs`: flag plus `output: false` keeps the output inside
  `::: {.hidden}` and the source still shows; flag plus `include: false` hides both; flag plus
  `echo: false` is unchanged; engines without the flag still drop outputs (the pinned test stays green)
- [x] Presenter tests for the other two call sites: an expanded cell (`expansion.rs`) and a
  cell with recorded options (`knitr_inputs.rs`) honor the flag
- [x] Check a non-HTML target (Typst) with the flag set, to settle D5 (result below)
- [x] End-to-end test (done in `tests/integration/echo_engine_e2e.rs`, on the echo engine
  fixture, which now honors `presentedBy: "core"` and declares the flag behind the front
  matter key `echo-hides-output`): an `output: false` cell's output is in a hidden div, the
  visible cell's is not; `include: false` also drops the source

Phase 3: implementation

- [x] `engine/ts_protocol.rs`: `RecordInfo` field and doc comment
- [x] `record/types.rs`, `record/builder.rs`, `engine/ts_record.rs`: carry it into `EngineEntry`
  (and the `EngineEntry` literals in tests)
- [x] `ts-packages/quarto-engine-host-node/src/types.ts`, `wire-parity.test.ts`,
  `tests/fixtures/ts_wire_parity.json`: TS type, key list, fixture
- [x] `presenter/visibility.rs`: `output_hidden`, `VisibilityRules`
- [x] `presenter/cell.rs`: hidden wrapper in `render_cell_whole`, interleaved fallback
- [x] `presenter/cell_step.rs`, `expansion.rs`, `knitr_inputs.rs`: pass the flag at all three sites
- [x] D5 outcome applied (HTML-only keep, or every target)

Phase 4: verification

- [x] `cargo clippy -p quarto-core --all-targets -- -D warnings`
- [x] `cargo nextest run -p quarto-core` (plus `quarto-preview` and the ts-package tests if touched)
- [x] `cargo fmt --all -- --check`
- [x] Manual end-to-end: `cargo run --bin q2 -- render <fixture>.qmd`; record the exact
  invocation and the HTML inspected in this plan
- [x] Pre-push summary (given to Gordon; the workspace run and `cargo xtask verify` were not run, and the PR says so): recommend `cargo nextest run --workspace` or `nextest -p` on the
  direct dependents of quarto-core, and `cargo xtask verify` (the WASM build uses quarto-core);
  Gordon decides. No push without approval.
- [x] Set `status: done` and reconcile this checklist in the closing commit

## Verification record

Gates, on the tip of this branch (all run after the last code change except where noted):

- `cargo fmt --all -- --check`: clean. `cargo clippy -p quarto-core --all-targets -- -D warnings`: clean.
- `cargo nextest run -p quarto-core`: 9805 passed, 36 skipped, 0 failed (run before the
  last two cell_step tests were added; those and the 402 presenter tests pass in a scoped run).
- `ts-packages/quarto-engine-host-node`: `npx vitest run`, 181 passed.
- Mutation checks: with the flag disabled at the knitr-options site, and at the expansion
  site, the test for that site fails (both restored).
- `quarto-preview` is untouched, so its tests were not run.

End-to-end through the `q2` binary (scratch project: the echo-engine fixture built with
`q2 call build-ts-extension`, document `hide.qmd` with `echo-hides-output: true`, a first
`{echo}` cell with `#| output: false` and a second plain cell):

```bash
q2 call build-ts-extension _extensions/echo-engine
q2 render hide.qmd
```

Inspected `hide.html`: the first cell's output is inside `<div class="hidden">` and the
second cell's is not:

```html
<div class="hidden">
<div class="cell-output cell-output-stdout">
<pre><code>ECHO_HIDDEN_OUT_0</code></pre>
```

`styles.css` in the page's support folder carries `.hidden{display:none !important}`. I read
the HTML and the CSS; I did not open the page in a browser.

D5 check: `q2 render hide.qmd --to typst -M keep-typ:true` leaves `ECHO_HIDDEN_OUT_1` (the
visible cell) in `hide.typ` and in the PDF text, and no `ECHO_HIDDEN_OUT_0`: for a non-HTML
target the hidden output is dropped as before.

Not verified: a browser run of an actual OJS document, and live `q2 preview` (it shares the
presenter step with render, but I did not run it).
