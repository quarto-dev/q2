---
title: 'Count the dropping particle when telling same-family names apart (bd-vprpuokl)'
date: 2026-12-25
description: 'Citations of "Jan Dijk" and "Jan van Dijk" get given names, as in pandoc, instead of year suffixes.'
status: done
braid:
  strand: bd-vprpuokl
---

Issue: <https://github.com/quarto-dev/q2/issues/1764>

## Overview

In APA style, "Jan Dijk" and "Jan van Dijk" ("van" is a dropping particle) were
cited as "Dijk, 2026a" and "Dijk, 2026b". Pandoc cites them as "Jan Dijk, 2026"
and "Jan van Dijk, 2026", and q2 now does the same.

`crates/quarto-citeproc/src/disambiguation.rs` compared only given names within a
family, in three places. Each now includes the dropping particle:

- `apply_global_name_disambiguation`: whether full given names tell people apart
  (all rules except `by-cite`).
- `get_name_signature`: whether "et al." must be expanded.
- `find_year_suffix_with_full_author_match`: whether two works have the same
  authors, and so need a year suffix. The `by-cite` rule needed only this change
  and the previous one.

Initials are still compared without the particle. The `-with-initials` rules
therefore keep year suffixes for these names, as in pandoc.

Names that differ only in the suffix ("John Smith" and "John Smith Jr.") appear
to have the same gap, tracked as bd-umpto66y.

## Work items

- [x] Tests in `crates/quarto-citeproc/tests/integration/dropping_particle.rs`,
  with pandoc's output as the expected values; seen to fail first
- [x] Include the dropping particle in the three comparisons
- [x] Compare `q2 render` with pandoc on the issue's example
