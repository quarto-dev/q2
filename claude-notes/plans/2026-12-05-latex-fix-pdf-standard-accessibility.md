---
title: 'LaTeX fix plan: pdf-standard messages, image alt text and PDF/UA'
date: 2026-12-05
description: 'The unsupported-standard warning wording, alt text on includegraphics (caption-as-alt and fig-alt), the Typst equation alt, and the deferred veraPDF validation; owns six expected-failure documents.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plan [3.6](2026-11-18-tex-output-epic/03.6-pdf-standard-normalization.md) (pdf-standard normalization) and decision D2 of [`2026-09-23-pandoc-hybrid-latex.md`](2026-09-23-pandoc-hybrid-latex.md) (veraPDF validation deferred). Related strand: `bd-k78yb2wa` (figure caption leaks into `alt=`).

## Overview

Four unrelated gaps share the `pdf-standard` documents.

1. **The unsupported-standard warning is worded differently.** q2 (`crates/quarto-core/src/pandoc_target/tex_pdf_standard.rs:176`) writes `LaTeX does not support PDF standard(s) a-1a; they were ignored.` Quarto 1 (`src/format/pdf/format-pdf.ts:1382`) writes one warning per standard: `PDF standard 'a-1a' is not supported by LaTeX and will be ignored`. The level (warning) is right. The documents assert the Quarto 1 text. Decide whether q2 adopts Quarto 1's wording (the simple option, and the tests then pass as written) or keeps its own and the tests change; Gordon decides if q2 wants its own wording. Note that Typst has the same shape (`typst_compile.rs:202`, "typst does not support PDF standard(s) ...").
2. **A figure caption is written as `alt=`** (`caption-not-alt-ua-xfail`, strand `bd-k78yb2wa`): the strand says `image_alt_normalize.rs` leaves the caption as alt text, so `tagpdf` never warns about the missing alt text. Quarto 1 marks the image so the caption does not become alt for a float: `src/resources/filters/customnodes/floatreftarget.lua:1017-1026` sets `_quarto_no_caption_alt` and `layout/pandoc3_figure.lua:172` does the same (Typst's `typst.lua` reads the mark; read where LaTeX does).
3. **A figure with `fig-alt` and no id has no `alt=`** (`ua-image-alt-text-xfail`, `pdf` with `pdf-standard: ua-2`): the figure is written `\pandocbounded{\includegraphics[keepaspectratio]{...penrose.pdf}}` with no `alt`. A figure *with* an id and `fig-alt` does get `alt={...}` (`new/images-latex-xfail`), so the gap is the implicit figure. Quarto 1's `quarto-pre/figures.lua` copies `fig-alt` onto the images of a float (`FloatRefTarget`); an implicit figure takes another path. Cause not determined; phase 0 follows `image_alt_normalize.rs`.
4. **Two Typst-side items inside the same documents.** `ua-math-with-alt-xfail` is a **Typst** spec (`format: typst`): an equation with `alt=` is written without alt text, so Typst fails PDF/UA-1 with "missing alt text". It is a Typst gap in the LaTeX tier, because a ported document's Typst block runs in the tex tier (audit plan 3.3). **And `ua-missing-title-xfail` is decision D2**: Quarto 1 runs veraPDF after the compile when it is installed and prints the validation warning (`src/command/render/output-tex.ts:88`, `src/core/verapdf.ts`); q2 does not.

## Failing documents (the first-phase tests)

Under `crates/quarto/tests/smoke-all/tex/q1/pdf-standard/`. All pass on Quarto 1 v1.11.9 (audit plan 3.5; two of them depend on the file name, below).

- `latex-unsupported-warning-xfail.qmd` and `latex-ua1-filtered-xfail.qmd`: the warning text.
- `caption-not-alt-ua-xfail.qmd`: the caption must not be the `alt=`. **Quirk:** on Quarto 1 its message check passes only under a file name of 18 characters or fewer (`caption-not-alt-ua` passes; `caption-not-alt-ua-xfail` fails; a copy named `cna-s.qmd` passes). The cause is undetermined (a wrapped TeX log line is suspected, not checked). Recorded in `q1/manifest.toml`. Keep it in mind when the q2 test is judged.
- `ua-image-alt-text-xfail.qmd`: `includegraphics[...alt=...]` for a `fig-alt` figure.
- `ua-math-with-alt-xfail.qmd` (Typst): equation alt text.
- `ua-missing-title-xfail.qmd`: the veraPDF warning (needs `verapdf` on PATH; Quarto 1 prints the warning only then).

## Checklist

### Phase 0: diagnose

- [ ] Decide the warning wording (above). If q2 adopts Quarto 1's, one warning per standard.
- [ ] Follow `image_alt_normalize.rs` for the caption-as-alt case and the implicit-figure `fig-alt` case; name the transform and the line where the alt is chosen.
- [ ] Find how Quarto 1 writes alt text for an equation in Typst (`$...$` with `alt`) and what q2's Typst writer does with `alt` on a math node.
- [ ] veraPDF: read `src/core/verapdf.ts` and decide whether the validation belongs in the compile stage for both TeX and Typst, with the same opt-in as Quarto 1 (only when `verapdf` is found). This is D2; it needs Gordon's go-ahead because it adds a subprocess.

### Phase 1: tests first

- [ ] Run the six documents; confirm each fails for the reason above.
- [ ] Unit-test the message text (`tex_pdf_standard.rs`) for one and for several unsupported standards.
- [ ] Recommended new tests (the document-level reviewer's list): PDF/X, `lang=` and `tablesignature` have no test; negated `printsMessage` checks pass vacuously (`ua-compliant`-style documents assert only that a message is absent), so add a positive control for each; `pdf-version` is not a separate key in Quarto 1 v1.11.9 (the version is an entry of `pdf-standard`).

### Phase 2: fix

- [ ] Reword the warning (or retag the documents, per the decision).
- [ ] Stop the caption becoming `alt=` for a float; write `fig-alt` as `alt=` for an implicit figure.
- [ ] Write equation alt text in Typst.
- [ ] veraPDF validation, if approved.
- [ ] Remove the tags that pass.

### Phase 3: gate

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, the tex tier (TinyTeX on PATH; with `verapdf` on PATH for the last document), `cargo xtask verify --skip-hub-build`, `npm run build:wasm`.
- [ ] End to end: `q2 render q1/pdf-standard/ua-image-alt-text.qmd --to pdf`; read the `.tex` (`alt=`) and the log for tagpdf warnings; render `latex-unsupported-warning.qmd` and read the warning text. Record the commands and the lines found.

## Acceptance

The six documents pass without tags, or each remaining tag has a recorded decision (the wording and the veraPDF scope are Gordon's).

## Notes

- Quarto 1's `ua-math-test` and `latex-pdfa3b` fail on TeX Live 2026 with Quarto 1 v1.11.6 (KOMA-Script 3.49.3, quarto-cli issue 15143, fixed in v1.11.7); the audit's reference is v1.11.9, where they pass.
