---
title: 'LaTeX fix plan: syntax highlighting and code listings'
date: 2026-12-05
description: 'Resolve syntax-highlighting and highlight-style for the TeX family the way Quarto 1 does (none, idiomatic, named and adaptive styles), and the listing float; owns seven expected-failure documents.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plans [4.5](2026-11-18-tex-output-epic/04.5-fixup-code-annotations.md) (code annotations), [3.3](2026-11-18-tex-output-epic/03.3-tex-format-defaults-and-params.md) (format defaults) and [4.2](2026-11-18-tex-output-epic/04.2-fixup-floats-crossrefs.md) (the codelisting float).

## Overview

Quarto 1 resolves one setting, `syntax-highlighting:` (with `highlight-style:` as its deprecated alias), into a Pandoc `--syntax-highlighting` value (`src/command/render/pandoc.ts:1810-1870`, `resolveTextHighlightStyle`):

- `none` passes `none`.
- `idiomatic` passes `idiomatic` (Pandoc then uses the `listings` package for LaTeX).
- A name such as `github` resolves to a theme file for the light or dark mode.
- Unset: the default style (`arrow`).

q2's TeX path does less. `build_forwarded_args` (`crates/quarto-core/src/pandoc_filters/format_defaults.rs:293-298`) forwards only `highlight-style` as `--highlight-style`, the deprecated Pandoc option. Consequences, each read from a render:

- `highlight-style: github` makes Pandoc exit: "Unknown highlight-style github" (`Q-20-3`). Quarto 1 resolves the adaptive name to a theme.
- `highlight-style: none` works but Pandoc warns `Q-11-1` (deprecated `--highlight-style`), which fails the no-warnings check.
- `syntax-highlighting: none` and `syntax-highlighting: idiomatic` are never read: the block is still a `Shaded` environment with `KeywordTok` colors.
- `TexFilterParamsContributor` sets `text-highlighting` from `highlight-style` only (`tex_params.rs:44`); with `syntax-highlighting: none` the Lua filters think highlighting is on, which is why a code annotation is written as a highlighted block with no `(1)` marker (`syntax-highlighting-none-code-annotations-xfail`).
- The `vimdark` style needs a `shadecolor` definition; Quarto 1 defines it in `layout/meta.lua:45-64` from the style's background.

Typst already has the whole selection logic in Rust (`crates/quarto-core/src/pandoc_filters/typst_highlight.rs`, which says it mirrors Quarto 1 and emits `--syntax-highlighting=`). The fix is likely to share that selection for the TeX family.

One stale reason: `new/code-blocks-latex.qmd` says "the codelisting caption float is missing". The reviewer found `code-filename-latex` passing the same `\begin{codelisting}\caption{...}` assertion, so the float works and the document fails only because Pandoc exits on `github`. Confirm in phase 0, and fix the reason.

## Quarto 1 reference

- `src/command/render/pandoc.ts:1810-1870` (selection; the `idiomatic` branch is at `:1832`).
- `src/resources/filters/layout/meta.lua:45-64` (`shadecolor` from the style) and `:93` (`code-block-border-left` uses it).
- Tests: `tests/docs/smoke-all/latex/syntax-highlighting/idiomatic.qmd`, `2026/02/03/syntax-highlighting-none-code-annotations.qmd`, and the audit's own new documents.

## Failing documents (the first-phase tests)

Paths are relative to `crates/quarto/tests/smoke-all/tex/`. All pass on Quarto 1 v1.11.9 (audit plan 3.5, including `syntax-highlighting: none`, which Quarto 1 honors: plain `verbatim`, no `Shaded`, no warning).

- `new/code-blocks-latex.qmd`: `highlight-style: github`; the whole document is tagged and no assertion runs. Needs a split (audit plan 3.2's convention): the live twin keeps the assertions that pass without the key, the `-xfail` twin keeps `github`.
- `new/code-listings-package-latex-xfail.qmd`: `syntax-highlighting: idiomatic` must write `\usepackage{listings}`, `lstlisting[language=Python]`, a codelisting float and `Listing~\ref`. The `Listing~\ref` assertion needs the [cross-reference plan](2026-12-05-latex-fix-crossref-form.md); split it out if the two do not land together.
- `q1/latex/syntax-highlighting/idiomatic.qmd`: the Quarto 1 original (`pdf`).
- `new/syntax-highlighting-none-key-latex-xfail.qmd`: `syntax-highlighting: none` gives a plain `verbatim` block.
- `new/syntax-highlighting-none-latex-xfail.qmd`: `highlight-style: none` must not warn `Q-11-1`.
- `q1/2026/02/03/syntax-highlighting-none-code-annotations-xfail.qmd`: code annotations with highlighting off.
- `new/ported/highlight-vimdark-pdf.qmd`: the `shadecolor` definition for `vimdark`.

## Checklist

### Phase 0: diagnose

- [ ] Read `typst_highlight.rs` and decide whether the selection (`syntax-highlighting` over `highlight-style`, `none`, `idiomatic`, light and dark theme files) moves to a shared module or is called from the TeX path. Pandoc 3.13's accepted values for `--syntax-highlighting` are the constraint; check them with `pandoc --help`.
- [ ] Find how Quarto 1 maps `github` to a theme file for LaTeX (`textHighlightThemePath` in `pandoc.ts`) and whether q2's vendored themes (`quarto_sass::highlight_theme`) cover the names the documents use.
- [ ] Re-render `new/code-blocks-latex.qmd` without the `highlight-style` line and confirm the codelisting assertion passes.

### Phase 1: tests first

- [ ] Run the seven documents; confirm each fails for the reason above.
- [ ] Add unit tests for the selection function: every value in the table above, with `syntax-highlighting` winning over `highlight-style`.
- [ ] Add a unit test in `tex_params.rs`: `syntax-highlighting: none` sets `text-highlighting: false`.
- [ ] Recommended new tests (the code reviewer's list): `code-annotation-false` and `code-annotations-none` (Quarto 1 documents asserting no `\circled`, not yet ported), `code-block-bg` with a color value, more than one ANSI input, cell stderr, warning and message options, `results: asis`, and strengthening `latex-listings-1`, whose only assertion is the character class `[Shaded]` and which can pass with the feature broken.

### Phase 2: fix

- [ ] Resolve `syntax-highlighting` and `highlight-style` into `--syntax-highlighting=<value>` for the TeX family; stop forwarding `--highlight-style`.
- [ ] Make `text-highlighting` follow the resolved value.
- [ ] Define `shadecolor` for styles that need it.
- [ ] Split `code-blocks-latex.qmd`, retag the twins, and remove the tags of documents that pass.

### Phase 3: gate

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, the tex tier, `cargo xtask verify --skip-hub-build`, `npm run build:wasm`. Typst's own highlighting tests must not change.
- [ ] End to end: `q2 render --to latex` and `--to pdf` for a document per mode (`none`, `idiomatic`, `github`); read the `.tex` (`verbatim`, `lstlisting`, `Shaded`) and compile the PDF. Record the commands and what was found.

## Acceptance

The seven documents pass without their tags (or have narrower tags with owners in the [overview](2026-12-05-latex-fix-plans-overview.md)); no render of a document with `highlight-style` warns `Q-11-1`.

## Notes

- A deprecated `highlight-style` warning is Pandoc's; once q2 passes `--syntax-highlighting` the warning disappears without any change to the diagnostics.
