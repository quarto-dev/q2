---
title: 'LaTeX fix plan: image options and SVG conversion messages'
date: 2026-12-05
description: 'Settle includegraphics option output and the level of the SVG-conversion messages; owns three expected-failure documents whose causes are not yet known to be product gaps.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plans [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md) (the tag on `images-latex-xfail` says so, wrongly: no fixup processor touches `includegraphics`) and [3.8](2026-11-18-tex-output-epic/03.8-typst-gated-seams.md) (the tag on the SVG documents names plan 3.8).

## Overview

This is the smallest plan, and it starts by finding out whether there is a defect. Three documents are tagged; two may be test issues.

1. **`new/images-latex-xfail.qmd`.** The document asserts one line: `\includegraphics[width=0.5\linewidth,height=\textheight,keepaspectratio,alt={Alt text}]{img/elephant.jpg}`. The q2 output has every option the tag names (the tag says "width, height, keepaspectratio and alt options"), but Pandoc wraps the line at the default 72 columns, so the text reads `alt={Alt` then a newline then `text}]{img/elephant.jpg}`, and the regex (a single-line pattern with a space) cannot match. The first image carries every option the document asks for. So either (a) q2 differs from Quarto 1 by wrapping (Quarto 1 sets `wrap: none` for HTML and Typst, `src/format/formats-shared.ts:122` and `src/format/typst/format-typst.ts:65`, and no wrap setting was found for LaTeX; q2 passes `--wrap none` only for the presentation and Typst targets: `pandoc_target/generic.rs:30`, `pandoc_target/typst.rs:24`), or (b) Quarto 1 wraps the same way and the regex held there for a reason that phase 0 finds (a different Pandoc version, 3.10 against 3.13, or a different line break). The audit confirmed the document on Quarto 1 v1.11.9, so something differs.
2. **`new/ported/svg-with-rsvg-with-pdf-xfail` and `svg-without-rsvg-no-pdf-xfail`.** Both assert a `printsMessage` at level INFO for Quarto 1's `pdf-images.lua` messages ("Skipping SVG conversion ... because output file already exists"; "...required PDF file does not exist"). In Quarto 1 v1.11.9 `quarto-post/pdf-images.lua:11` and `:39` call `warn(...)`. q2 runs the same vendored filter and prints the message at WARN. Quarto 1's `printsMessage` compares the level exactly (`tests/verify.ts`, `output.levelName === level`), so the INFO in the spec is either a Quarto 1 harness mapping that q2's harness lacks, or a level Quarto 1 really prints. The documents were ported from a TypeScript test (`tests/smoke/render/render-pdf-svg-conversion.test.ts`), and audit plan 3.5 does not list a Quarto 1 run for these two. Measure the level on Quarto 1 first.

## Quarto 1 reference

- `src/resources/filters/quarto-post/pdf-images.lua:4-47` (`call_rsvg_convert`, the skip messages).
- `src/format/formats-shared.ts:122`, `src/format/typst/format-typst.ts:65` (`wrap: none`).
- `tests/smoke/render/render-pdf-svg-conversion.test.ts` at `v1.11.9` (the original of the SVG documents).

## Failing documents (the first-phase tests)

Paths are relative to `crates/quarto/tests/smoke-all/tex/`.

- `new/images-latex-xfail.qmd` (`latex`).
- `new/ported/svg-with-rsvg-with-pdf-xfail/index.qmd` (`pdf`; needs `rsvg-convert`).
- `new/ported/svg-without-rsvg-no-pdf-xfail/index.qmd` (`latex`).

## Checklist

### Phase 0: diagnose (this decides whether any code changes)

- [ ] Run Quarto 1 v1.11.9 on `images-latex-xfail.qmd` (a scratch checkout, as in audit plan 3.5's procedure) and keep its `.tex`; diff the `includegraphics` line against q2's. Record whether Quarto 1 wraps it.
- [ ] If Quarto 1 does not wrap: find out why (Pandoc version, or a `--wrap` Quarto 1 passes) and decide whether q2 passes `--wrap none` for LaTeX. This changes every `.tex` q2 writes, so it needs Gordon's decision and a snapshot review.
- [ ] If Quarto 1 wraps: the document's regex is whitespace-sensitive and is a test bug; change `\s` in the pattern and retag nothing.
- [ ] Run Quarto 1 on the two SVG documents and record the level of the two messages and how its harness matches them.

### Phase 1: tests first

- [ ] Run the three documents on q2; confirm each fails for the reason above.
- [ ] If the `--wrap` change is chosen, write the golden-level test first (a line longer than 72 columns stays on one line).

### Phase 2: fix

- [ ] Apply the decision from phase 0: a `--wrap` change in the TeX target, a harness level rule, a corrected document, or a corrected tag, whichever phase 0 shows.
- [ ] Remove the tags of the documents that pass.

### Phase 3: gate

- [ ] If product code changed: `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, `cargo xtask verify --skip-hub-build`, `npm run build:wasm`. If only test files changed: the tex tier and `cargo nextest run -p quarto-test`.
- [ ] End to end: record the Quarto 1 and q2 lines side by side in the Result.

## Acceptance

The three documents pass without tags, or each remaining tag states the decision that keeps it.

## Notes

- Do not weaken `images-latex-xfail`'s assertion without Quarto 1's output in hand: its value is the combination of `width`, `height`, `keepaspectratio` and `alt` on one image.
