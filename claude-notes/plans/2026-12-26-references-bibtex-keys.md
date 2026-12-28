---
title: 'pandoc.utils.references: lower-case identifier names for BibTeX entries'
date: 2026-12-26
description: 'Entries read from a BibTeX file have doi, url, isbn and issn in Lua, as in Pandoc. Other sources keep the upper-case CSL names.'
status: done
braid:
  strand: bd-nju0hu39
---

Issue: <https://github.com/quarto-dev/q2/issues/1722>

## Overview

`pandoc.utils.references` serialized every entry with the CSL JSON names, so a
filter that reads `reference.doi` got `nil` for a BibTeX entry. Pandoc 3.13
returns `doi`, `url`, `isbn` and `issn` for a `.bib` file, and `DOI`, `URL`,
`ISBN` and `ISSN` for CSL JSON, CSL YAML and inline `references:`.

`document_references` (`crates/pampa/src/citeproc_filter.rs`) now reports
whether each entry comes from a BibTeX file, and
`crates/pampa/src/lua/references.rs` picks the names from that. The serde names
of `Reference` are shared with citeproc and don't change.

## Work items

- [x] Failing test over the four sources in `crates/pampa/src/lua/filter_tests.rs`
- [x] Carry the origin of each entry to the Lua conversion and rename the keys
- [x] Correct the header comment of `references.rs`
- [x] Check the issue's example with `q2 render`

## Out of scope

Other differences seen in the same Pandoc probe, filed as strands: value types
(Pandoc returns a BibTeX `note`, and `DOI`/`URL`/`ISBN`/`ISSN` from YAML and
inline references, as `Inlines`), and the BibTeX `pmid` and `pmcid` fields,
which q2 doesn't read.
