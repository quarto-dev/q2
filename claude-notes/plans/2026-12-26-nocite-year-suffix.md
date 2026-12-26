---
title: 'citeproc: works listed only in nocite take part in disambiguation (GH #1763)'
date: 2026-12-26
description: 'Uncited works in the bibliography now count when citeproc looks for ambiguous citations, so they get year suffixes, as in Pandoc.'
status: done
braid:
  strand: bd-d975li5a
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1763>

## Overview

`process_citations_with_disambiguation_to_outputs`
(`crates/quarto-citeproc/src/types.rs`) only compared cited works. A work listed
only in `nocite` got no year suffix, and neither did a cited work by the same
author from the same year.

The detection passes now also render one "ghost" citation for each loaded
reference that no citation cites, after the real citations, as Pandoc's
`disambiguateCitations` does. The final pass and the returned outputs cover only
the real citations. Ghosts take part in name disambiguation too, as in Pandoc.

The author+year grouping sees every organisation, and every work without an
author, as the same author (#1754). Ghosts without a personal name skip that
grouping, so `nocite` doesn't spread the bug. They are still compared by
rendered text.

## Not covered

These need ambiguities to be detected without locators and author modes, which
open PR #1760 does:

- An organisation cited with a locator, whose other work is only in `nocite`.
- A work cited only as `[-@key]`.

## Work items

- [x] Failing tests in `same_author_year.rs` and `citeproc_filter.rs`
- [x] Ghost citations in the detection passes
- [x] CSL conformance suite
- [x] Compare `q2 render` with Pandoc
