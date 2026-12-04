---
title: 'LaTeX fix plan: cross-reference form (bd-7sv0izmz)'
date: 2026-12-05
description: 'Make q2 write a LaTeX cross-reference as a prefix plus a ref command, as Quarto 1 does, so numbers come from LaTeX counters; owns 24 expected-failure documents and closes bd-7sv0izmz.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plan [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md), whose `expect-fail` tags name this gap and whose "Smoke tags" note says no plan owned it.

## Overview

For a LaTeX-family output, q2 writes a cross-reference as `\hyperref[id]{Name~N}`, where `N` is a number q2 computed. Quarto 1 writes `Name~\ref{id}` and lets LaTeX print the number from its own counter. The two differ in more than spelling:

- **Section references print no number.** `\hyperref[sec-target]{Section~}` (`hyperlinks-latex-xfail`; the PDF reads "REFSEC Section ,"). q2's section path is empty for LaTeX, so `sec_ref_text` returns the prefix alone.
- **Theorem numbers disagree under `number-sections`.** The theorem heading is counted by LaTeX ("Theorem 1.1"), the reference is q2's "Theorem 1" (`pdf-theorem-ref-number-latex-xfail`).
- **Any number q2 computes can drift from LaTeX's** (floats in a callout, subfloats, appendices, `chapters`).

Cause, read from the generated `.tex` and the source: `render_resolved_ref` (`crates/quarto-core/src/transforms/crossref_render.rs`, about line 1326) always builds a Pandoc `Link` to `#id` with static text; Pandoc's LaTeX writer turns an internal link into `\hyperref[id]{text}`. Quarto 1's `refs.lua` instead emits the prefix plus `RawInline('latex', '\ref{id}')` when the output is LaTeX.

Two more causes sit among the owned documents and are not the prefix form: a target that q2 never indexes (below, "Targets q2 does not index"), and three smaller items (`lang-babel`, `issue-10894-3`, `383` HTML).

This plan closes `bd-7sv0izmz` when its tests pass. Closing the strand is a checklist item below; the audit epic opens and closes nothing.

## Quarto 1 reference

Read with `git -C /Users/gordon/src/q2/external-sources/quarto-cli show v1.11.9:<path>`.

- `src/resources/filters/crossref/refs.lua:51-53`: a category with `custom_ref_command` writes `\<command>{label}` and nothing else.
- `refs.lua:80-86`: otherwise `add_ref_prefix` first, then `RawInline('latex', '\ref{label}')`. No link and no number are built for LaTeX; the non-LaTeX branch (lines 87-117) builds the numbered `Link` q2 builds today.
- `refs.lua:54-57`: a cite prefix (`[Fig. @fig-a]`) replaces the label; `-@fig-a` (`SuppressAuthor`) drops it.

## Failing documents (the first-phase tests)

All 24 exist and are tagged. Paths are relative to `crates/quarto/tests/smoke-all/tex/`. Each already passes on Quarto 1 v1.11.9 (audit plan 3.5).

**The prefix form** (`Name~\ref{id}` expected, `\hyperref[id]{Name~N}` written):

- `new/callout-crossref-latex-xfail.qmd`, `new/math-latex-xfail.qmd`, `new/tables-latex-xfail.qmd`, `new/theorems-latex-xfail.qmd`, `new/subfigures-latex-xfail.qmd`, `new/ported/figure-div-xfail.qmd`
- `q1/crossrefs/float/latex/latex-float-1-xfail.qmd`, `-2-xfail`, `-3-xfail`
- `q1/2023/11/02/7262-xfail.qmd`, `q1/2026/02/04/issue-13992-figure-xfail.qmd`, `q1/2026/02/04/issue-13992-listing-xfail.qmd`
- `q1/2025/03/31/383-xfail.qmd` (the LaTeX spec: `Equation~\ref{eq-x}`)
- `new/toc-lists-latex-xfail.qmd` (Section, Figure and Table prefixes)

**Visible in the PDF:**

- `new/hyperlinks-latex-xfail.qmd` (`Section~` with no number)
- `new/pdf-crossref-section-latex-xfail.qmd` (the PDF text reads "Section ,")
- `new/pdf-theorem-ref-number-latex-xfail.qmd` (`Theorem 1` against `Theorem 1.1`)
- `new/pdf-text-latex-xfail.qmd` (`See Section , Figure 1`). Its tag also names `bd-xq04dzru` ("`\author{}` is empty"); that part is stale: the `.tex` has `\author{Ada Lovelace}` and the PDF text shows the author line (checked 2026-12-05). Only the section reference fails, so the document belongs here.

**Different cause, same bucket:**

- `new/lang-babel-latex-xfail.qmd`: the localized prefix (`Abbildung~\ref`) needs the prefix from the document language; `contentsname` is a separate assertion in the same document. Split the document first if the two do not land together.
- `q1/2024/09/26/issue-10894-3-xfail.qmd`: a custom `crossref-tip-prefix` and the language callout title are not applied; the reference is also `\hyperref`.
- `q1/2025/03/31/383-xfail.qmd` (the HTML spec): the Lua filter's equation edit and tag `x + z \tag{1}` is not in the HTML. This is an HTML gap, owned here because the document is one file.

**Targets q2 does not index** (the unresolved-crossref warning also fails the implicit no-warnings check, which masks the other assertions):

- `q1/crossrefs/float/latex/latex-float-4.qmd`: `[![caption](img){#fig-foo}](url)`, an image with an id inside a link. q2 warns "unresolved crossref `@fig-foo`", so the image is not a float target. Quarto 1 resolves it (`parsefiguredivs.lua`).
- `q1/crossrefs/float/latex/latex-raw-table-env-1.qmd` and `-2.qmd`: a raw `\begin{table}\caption{\label{tbl-mod}...}` is not registered as target `tbl-mod`; q2 warns on `@tbl-mod`.
- `q1/crossrefs/float/latex/latex-float-5.qmd`: `@fig-elephant1` is unresolved on purpose; its tag text does not fit its assertions (the reviewer's note). q2 warns, as Quarto 1 does. Before any fix, measure which check Quarto 1's harness applies to this document (the audit saw it pass on Quarto 1), and decide whether the q2 document needs `noErrors: default` or the harness default is too strict. Do not change q2's warning.

## Checklist

### Phase 0: diagnose (no code change)

- [ ] Render each owned document with `q2 render <f> --to latex` and write down, per document, which of the three buckets above it is in (copy it out of the tree first: the harness deletes `.tex` files).
- [ ] Decide where the `\ref` is produced: in `render_resolved_ref` (the Rust transform, with the format known from `FloatState` or the context), or by running Quarto 1's `refs.lua` for TeX-family outputs. Record the choice and why. The transform pipeline rule applies: format-specific presentation runs in `Finalization`, after `crossref-render` (`claude-notes/designs/transform-pipeline-phases.md`).
- [ ] Find out why `order.section` is empty for a LaTeX section target (the number-sections state is LaTeX's, not q2's). The `\ref` fix makes the number moot for `\ref`, but `Section~` must not survive for a target LaTeX cannot number (a section without `number-sections`): check what Quarto 1 writes there.

### Phase 1: tests first

- [ ] Run the 23 documents and confirm each fails for the reason in its tag (the tier run in plan 3.5 did; repeat on the branch).
- [ ] Add unit tests in `crossref_render.rs` for the LaTeX branch: figure, table, equation, theorem, callout, listing, section, a cite prefix (`[Fig. @fig-a]`), `-@fig-a`, an uppercase `@Fig-a`, a custom category with `custom_ref_command`, a multiple-citation reference `[@fig-a; @fig-b]`. Expected values come from `refs.lua:51-86`, not from q2's current output.
- [ ] Add a control for the formats that keep the `Link`: the HTML, Typst and EPUB references must not change (existing tests; name them in the commit).
- [ ] Recommended new tests (the audit reviewers' `new_test_spec`, not written by the audit): an unresolved reference (`@fig-nope`: Quarto 1 writes `?@fig-nope` in bold and warns; assert it and that no `\ref{fig-nope}` is written), a custom float type with `crossref: custom` and `latex-env`, a theorem with `number-sections` in a PDF text assertion.

### Phase 2: fix

- [ ] Emit `prefix~\ref{id}` (a raw LaTeX inline) for the LaTeX family, `beamer` included, per `refs.lua:80-86`. Keep the `Link` for every other format.
- [ ] Honor `custom_ref_command`, the cite prefix, `SuppressAuthor` and the capitalized `@Fig-a` form.
- [ ] Cross-chapter references in a book project: a book renders as one `.tex`, so `\ref` works across chapters; do not apply the per-chapter `target_href` patch to LaTeX. Re-check this when the [book plan](2026-12-05-latex-fix-book-projects.md) lands.
- [ ] Index the two missing targets: an image with an id inside a link (`latex-float-4`) and a raw `\begin{table}` whose caption holds `\label{tbl-...}` (`latex-raw-table-env-1` and `-2`). Quarto 1 also removes the raw `\begin{table}` wrapper because it adds its own float (the document's comment says so); check that.
- [ ] Localized prefixes (`lang-babel-latex-xfail`) and a custom `crossref-tip-prefix` (`issue-10894-3-xfail`): make the prefix come from the language terms and the crossref options on the LaTeX path. Split `contentsname` into its own document if it needs its own fix.
- [ ] The HTML equation tag (`383-xfail`, HTML spec): find why the Lua filter's edit is not in the HTML, or split the HTML spec into its own document and plan it separately.
- [ ] Update the six golden snapshots that pin the old form (`crates/quarto-core/tests/integration/snapshots/tex_callouts__callouts-figures.snap`, `tex_fixup-floats__bottom-caption.snap`, `tex_fixup-floats__callout-listing.snap`, `tex_fixup-floats__guid-table-citation.snap`, `tex_floats__floats-crossrefs.snap`, `tex_latex-slice__smoke.snap`) and the assertions in `tex_goldens/corpus.rs` and `tex_goldens/latex_slice.rs`. Report the snapshot changes by count, with a summary, as AGENTS.md requires.

### Phase 3: gate and close

- [ ] Remove each tag whose document now passes (`grep -rn 'expect-fail' crates/quarto/tests/smoke-all/tex/` against `data/fix-plan-ownership.json` in the audit research directory); a tag left on a passing document fails the run. Keep the manifest `expect-fail` equal to the document's own tag.
- [ ] Run `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, and the tex tier (`SMOKE_FILTER=tex/ cargo nextest run -p quarto -E 'binary(integration) & test(smoke_all::)' --no-capture`, TinyTeX on PATH).
- [ ] Run `cargo xtask verify --skip-hub-build` and, because `quarto-core` is in the WASM build, `npm run build:wasm` from `hub-client/`.
- [ ] End to end with the binary: `q2 render <doc> --to pdf` for a document with a figure, table, equation, theorem and section reference, open the PDF text (`pdftotext -layout`) and check the numbers. Record the invocation and the output in the Result.
- [ ] Close `bd-7sv0izmz` with `braid close bd-7sv0izmz --reason "..."` naming the commit, once the tests above pass. Correct the stale `expect-fail` reasons that say "plan 4.2".

## Acceptance

- Every owned document that is a q2 gap passes without its tag; `latex-float-5` is either passing or has a recorded harness decision.
- The cross-reference in an HTML, Typst and EPUB render is unchanged.
- `bd-7sv0izmz` is closed.

## Notes

- The reviewers found that Quarto 1's `Name~\ref{id}` form is pinned only by about fifteen near-identical `-xfail` twins. Once they pass, they are the regression tests; the unit tests in phase 1 keep the form pinned at the transform.
- `compute-table-margin.qmd` (owned by the [margin plan](2026-12-05-latex-fix-margin-citations.md)) and `code-listings-package-latex-xfail.qmd` (owned by the [code plan](2026-12-05-latex-fix-code-highlighting.md)) also assert a `\ref` form. They stay red until this plan lands too.
