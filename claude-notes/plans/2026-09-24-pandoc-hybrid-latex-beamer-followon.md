# beamer — sibling follow-on to the latex/pdf epic (seed sketch, not yet a full plan)

> **Superseded (2026-11-20, plan 10.4).** The [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [73 plans](2026-11-18-tex-output-epic/index.md) replace this plan, and all of them have landed. The epic's "Accounting of the earlier plans" maps every item below to the plan that carried it. This file is kept so that existing links stay valid; do not work from it.

**Date:** 2026-09-24
**Status:** **Seed sketch only.** Extracted from the original single-doc
plan's "Phase 3" per epic Decision 4 (2026-09-24): beamer shares 100% of the
`tinytex-rs` compile-leg crate (the standalone `posit-dev/tinytex-rs` repository) and
~95% of the template-staging mechanism with
[the latex/pdf epic](2026-09-23-pandoc-hybrid-latex.md), differing only in resource
tree and three flipped defaults, so it rides on that epic's P1/P2/P3 rather than
duplicating them — but it has not been fleshed out into a reviewed plan (no checklist
detail beyond this sketch, no research-note cross-references written specifically for
it, no open-decisions pass). Flesh out into a real plan before starting work.
**Depends on:** [P1](2026-09-23-pandoc-hybrid-latex-P1-latex-writer.md) (template
vendoring + override-by-name staging mechanism),
[P2](2026-09-23-pandoc-hybrid-latex-P2-tinytex-rs-crate.md) (the compile crate), and
[P3](2026-09-23-pandoc-hybrid-latex-P3-compile-stage-wiring.md) (`LatexCompileStage` —
expected to need no beamer-specific changes at all) landed.

## Sketch

- `FormatIdentifier::Beamer`, `createPdfFormat`-equivalent with `koma: false`,
  `autoShiftHeadings: false`, `classoption: [notheorems]`, execute defaults
  (`fig-width: 10`, `fig-height: 7`, `echo: false`, `warning: false`).
- Vendor beamer's parallel resource tree (`src/resources/formats/beamer/pandoc/`
  — same 22-file shape minus `document-metadata`), reusing the override-by-name
  staging mechanism from P1.
- Confirm the compile leg (P2's crate + P3's `LatexCompileStage`) needs no
  beamer-specific changes — same `to ∈ {beamer, pdf}` recipe-selection axis as Q1. The
  crate takes a `.tex` file and an `Engine`, so nothing in its API is format-specific.
- End-to-end verification: render a fixture to `--to beamer`.
- `docs/` pages for beamer (usage-focused).
