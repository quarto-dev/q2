---
title: 'BibTeX howpublished and type in the bibliography (bd-ctnkg44q)'
date: 2026-12-25
description: 'The BibTeX reader maps howpublished to the CSL publisher and type to the genre, as in Pandoc.'
status: done
braid:
  strand: bd-ctnkg44q
---

Issue: <https://github.com/quarto-dev/q2/issues/1758>

## Overview

`biblatex_entry_to_reference` in `crates/pampa/src/citeproc_filter.rs` ignored
two BibTeX fields, so a news item lost its outlet and a white paper its kind.
It now follows Pandoc's reader (checked against Pandoc 3.13):

- The CSL `publisher` joins `school`, `institution`, `howpublished` and
  `publisher`, in that order, with `; `. Before, the first of `publisher`,
  `institution` and `school` won.
- `type` sets `genre` for every entry type and overrides the thesis defaults.
  biblatex keys such as `techreport` become their English text.
- A report's `number` is the CSL `number` instead of `issue`. Without this,
  the default style prints "White paper. no. 12", not "White Paper No. 12".
- `\url{...}` in the publisher fields is unwrapped, because it is common in
  `howpublished` and the `biblatex` crate leaves it as raw LaTeX.

Not done here, filed as strands: other LaTeX commands and other fields, the
`organization` field, and `number` on entry types other than reports.

## Work items

- [x] Failing tests for the field mapping and the rendered entries
- [x] Map the fields
- [x] Compare a real render with Pandoc
