---
title: "Unlabelled fig-cap on an executable cell"
date: 2026-11-30
status: done  # verified 2026-12-15 against main 8a1eeafc2: merged in #1417 (crossref/codeblock_shorthand.rs; unlabelled_fig_cap_on_an_executable_cell_stays_in_the_body)
description: "Keep an executable cell's unlabelled fig-cap in the body so the plot becomes a captioned figure (GH #1409)."
---

Strand: bd-qnn57org. Issue: <https://github.com/quarto-dev/q2/issues/1409>

## Overview

Current behaviour: `try_desugar_code_block` in
`crates/quarto-core/src/crossref/codeblock_shorthand.rs` wraps any cell
with a `fig-cap` and no `label` in a `Block::Figure`. For an executable
cell, the AST goes back through the qmd writer before the engine runs.
`write_figure` writes a figure that doesn't hold a lone image as a bare
fenced div plus a caption paragraph, which the reader can't turn back
into a figure (bd-emr4). The page ends up with the plot and a stray
`<p>` caption.

New behaviour: only diagram cells (mermaid, dot) get the pre-engine
`Block::Figure`. An executable cell keeps `fig-cap` in its body. The
presenter already writes it as the plot's alt text (`figure_cap`), and
the reader turns the lone captioned image into an implicit figure.

## Work items

- [x] Unit test: python cell with unlabelled `fig-cap` stays untouched
- [x] Restrict the unlabelled `Wrapper::Figure` to diagram languages
- [x] Check the issue's repro end to end (knitr locally; no Jupyter here)
- [x] `cargo nextest run -p quarto-core`, clippy (host and Windows), xtask lint
