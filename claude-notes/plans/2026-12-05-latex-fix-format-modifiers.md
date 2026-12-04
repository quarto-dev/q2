---
title: 'LaTeX fix plan: format strings with variants and extension modifiers'
date: 2026-12-05
description: 'Parse format names such as latex-smart, beamer+without and a format-map variant: key as Quarto 1 does; owns the two 13775 documents.'
status: open  # a fix plan written by plan 3.6 of the LaTeX test audit; nothing is fixed yet
---

Written by plan [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) of the [LaTeX test audit epic](2026-12-04-latex-test-audit-epic.md). All fix plans: [overview](2026-12-05-latex-fix-plans-overview.md). **Reopens** TeX epic plan [2.2](2026-11-18-tex-output-epic/02.2-engine-dispatch-and-identifiers.md) (identifiers and format parsing), whose tests parse `pdf+smart` at the `Format::from_format_string` level.

## Overview

Quarto 1 reads a format name as `baseName[+extension][-extension][-variant]` (`src/core/pandoc/pandoc-formats.ts:95-128`: `baseName+<variants | modifiers>-<variants>[<extension>]`, modifiers and variants in any order) and also accepts a `variant: -smart` key inside a format map. q2 reads `latex-smart` as an extension-style name (`acm-html` is base `html`, extension `acm`): `parse_format_descriptor` (`crates/quarto-core/src/extension/discover.rs:339`) takes the part after the last `-` as the base, `smart` is no base format, and `FormatIdentifier::try_from` fails, so `Format::from_format_string` returns `Unknown format` (`crates/quarto-core/src/format.rs:1076`).

Measured on 2026-12-05 with `q2 render <doc> --to <name>`:

- `latex-smart`, `latex+without`, `latex+smart`, `pdf+smart`, `beamer-smart`, `beamer+smart`, `html-smart`, `html+smart`: all fail with `Unknown format: <name>`.

So this is not LaTeX-specific; no format accepts a modifier or a variant. The audit found it through two Quarto 1 documents (GH issue 13775), each with three specs.

## Quarto 1 reference

- `src/core/pandoc/pandoc-formats.ts:95-128` (`parseFormatString`: base name, `variants`, `modifiers`, the format "with extension and modifiers removed").
- The `variant:` key inside a format map is read where the format's Pandoc `to` is built; find it in `src/command/render/pandoc.ts` at `v1.11.9` in phase 0 and cite the line here.
- Tests: `tests/docs/smoke-all/2025/12/09/13775-latex-variants.qmd` and `13775-beamer-variants.qmd`.

## Failing documents (the first-phase tests)

Under `crates/quarto/tests/smoke-all/tex/q1/2025/12/09/`. Each carries three specs, tagged separately, and all three pass on Quarto 1 v1.11.9 (audit plan 3.5):

- `13775-latex-variants.qmd`: specs `latex` (with a `variant: -smart` key), `latex-smart` and `latex+without`. Each lists the quote forms and the `linkcolor={blue}` line to expect or avoid; read them in the document.
- `13775-beamer-variants.qmd`: the same three for `beamer`, `beamer-smart` and `beamer+without`.

Each spec also asserts a `printsMessage` at level INFO (`to: latex-smart` or `to: latex`): Quarto 1 prints the Pandoc `to` it used. Whether q2 should print the same line is a question for phase 0; if it should not, change the assertion (a harness-side decision, listed in the [overview](2026-12-05-latex-fix-plans-overview.md)).

## Checklist

### Phase 0: diagnose

- [ ] Read `parseFormatString` at `v1.11.9` and write the grammar down; list which of the eight failing names above are valid Quarto 1 names.
- [ ] Decide where q2 parses: extend `parse_format_descriptor` or add a parser ahead of it, and what `Format` stores (`target_format` keeps the full string, as the extension-style path does, so that the vendored Lua sees it in `format-identifier.target-format`).
- [ ] Decide how the Pandoc `--to` value is built from a variant or modifier (`latex-smart` as the Pandoc writer string) and how q2 passes it to Pandoc for the hybrid TeX targets.
- [ ] Decide the INFO message question above.

### Phase 1: tests first

- [ ] Unit-test the parser on every name in the grammar, including the extension-style names that must keep working (`acm-html`, `my-journal-pdf`) and the pseudo-formats (`q2-slides`).
- [ ] Run the two documents; confirm each of the six specs fails with `Unknown format`.

### Phase 2: fix

- [ ] Implement the parser and the `variant:` key. Keep every existing extension-style test green.
- [ ] Remove the six tags when the specs pass.

### Phase 3: gate

- [ ] `cargo clippy -p quarto-core --all-targets -- -D warnings`, `cargo nextest run -p quarto-core`, then `-p quarto` (the CLI gate), the tex tier, `cargo xtask verify --skip-hub-build`, `npm run build:wasm`.
- [ ] End to end: `q2 render 13775-latex-variants.qmd --to latex-smart` and `--to latex+without`; read the `.tex` for the quote forms the document asserts and record the commands.

## Acceptance

The six specs pass without tags; `html+smart` and `latex+smart` render.

## Notes

- Keep the parse in one place: the extension discovery and the format selection both read format names, and two parsers would drift.
