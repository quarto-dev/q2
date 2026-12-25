---
title: 'Research: license labels and notices for vendored resources'
date: 2026-11-19
date-modified: 2026-11-24
description: 'Records why q2 labeled Quarto-derived assets GPL-2.0, what the correct licenses are, the label fix, and the third-party headers and pandoc-derived files that the new repo''s notices file must cover.'
status: in-progress  # The label fix is committed; the notices file and the pandoc-derived TeX and pampa template questions are open.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Used by:** [01a repo seed](01a-repo-seed.md) (the `LICENSE` and `NOTICE` files)

## Finding

q2\'s `resources/vendored.toml` said `license = "GPL-2.0"` for `pandoc-filters`, `language`,
`formats` and `knitr-r-scripts`, and `resources/pandoc-filters/README.md` said the filters were
"licensed under the GPL v2 License (with Quarto-specific exceptions)". That is stale. Quarto 1 is
MIT: its `COPYING.md` is the MIT text (Copyright Posit Software, PBC), switched by commit `28cdb28f9`
("mit license") on 2023-11-15; the first release tag containing it is `v1.4.505`.

## Where the label came from

A subagent traced it on 2026-11-19 (verified with `git log -S`, partly inferred): the README
sentence was added on 2026-09-19 in `ee7d5d77b` ("Vendor Q1\'s Lua filter pipeline...", vendoring at
v1.11.3); every `license = "GPL-2.0"` line was added on 2026-10-21 in `e4bc9c8d6` ("vendored: checked
registry..."), likely reusing the README wording for the other quarto-cli copies; the wording looks
like a stale paraphrase of quarto-cli\'s old `COPYRIGHT` file, which before the relicense said "With
the exceptions noted below, this code is released under the GPL, version 2 or later". In v1.11.6 the
same file says "MIT License", and its "exceptions" are third-party components. It was not an
old-source problem: every pin (v1.10.3-116, v1.11.3, v1.11.6) is after the relicense, and no
vendored file carries its own GPL header.

## The label fix (committed, `13e0672b0`)

`vendored.toml`: `pandoc-filters`, `language`, `formats`, `knitr-r-scripts` now `MIT`; `pandoc-wasm`
now `GPL-2.0-or-later` (it is a build of pandoc itself); `pandoc-html-template` now
`GPL-2.0-or-later OR BSD-3-Clause (pandoc template, dual-licensed, John MacFarlane); MIT (Quarto
partials)`. The filters README\'s License section says MIT and points at Quarto\'s `COPYING.md` and
`COPYRIGHT`. Quarto v1.11.6\'s `COPYRIGHT` (25 lines) lists no exceptions, and no license files exist
under the filters, `rmd`, `language` or the copied `formats` paths. `formats/epub/styles.html` is
"adapted" from a Q1 file that came from pandoc\'s `styles.html`, but contains no pandoc default-style
text.

## Pandoc\'s rule

Pandoc is GPL-2.0-or-later; derived works use that license. Pandoc\'s own `COPYRIGHT` (lines 70-75)
states that its templates (`data/templates`) are dual-licensed as either GPL (v2 or later) or, at the
user\'s option, the BSD 3-clause license (Copyright (c) 2014-2024 John MacFarlane).

## Third-party headers that a bare MIT `LICENSE` does not cover

Verified by grep over `resources/pandoc-filters` on 2026-11-20. No `LICENSE`, `COPYING` or `NOTICE`
file exists anywhere under the vendored tree (only `modules/license.lua`).

| File | Header |
|---|---|
| `pandoc/datadir/luacov/reporter/html/prettify.js` (lines 3-15, Copyright 2006) and `lang-lua.js` (Copyright 2008) | Copyright Google Inc., Apache License 2.0 |
| `pandoc/datadir/_base64.lua` | the same public-domain Lua base64 header as `filters/common/base64.lua`, not byte-identical (`cmp` differs at line 54); list it separately |
| `filters/rmarkdown/pagebreak.lua:4-8` | Copyright 2017-2019 Benct Philip Jonsson and Albert Krewinkel, ISC-style permission notice (must stay in all copies) |
| `filters/common/base64.lua:4,160-190` | Public domain Lua base64, offered as MIT (Copyright 2018 Ilya Kolbin) or Unlicense |
| `pandoc/datadir/_json.lua:1-22` | Copyright 2020 rxi, full MIT text; notes it includes unreleased upstream changes |
| `filters/modules/jog.lua:3-4` | Copyright 2024 Albert Krewinkel and Carlos Scheidegger, MIT "see LICENSE" (no file present) |
| `pandoc/datadir/logging.lua:3-4` | Copyright 2022 William Lupton, MIT "see LICENSE file" (no file present) |
| `filters/modules/listtable.lua:2-5` | Copyright 2021 Martin Fischer, MIT, with Posit changes 2025 |
| `filters/quarto-post/latexdiv.lua:2-6` | "License: Public domain", ported from rstudio/rmarkdown |
| `filters/common/lunacolors.lua:3-4` | Copyright 2021 Hilbis; no license named in the header, upstream license not checked |
| `pandoc/datadir/luacov/**` (luacov proper) | No header; upstream is MIT (verified 2026-11-24: `lunarmodules/luacov` `LICENSE`, Copyright (c) 2007-2018 Hisham Muhammad; the vendored copy is 0.15.0) |
| `tests/unit-lua/luaunit.lua` (not in the vendored tree, but in plan 01\'s filter-repo paths) | BSD, "see LICENSE.txt" |

No GPL file header exists in the vendored tree.

## Pandoc-derived files in the new repo\'s scope

- **The Typst partials** in `typst-template/` carry no license headers. Q1\'s
  `llm-docs/pandoc-quarto-typst-templates.md:14-48` says they decompose pandoc\'s `default.typst`
  and `template.typst`. Evidence of verbatim pandoc text: `definitions.typ:1` reads "Some
  definitions presupposed by pandoc\'s typst output" and appears in `pandoc -D typst` (line 1, with
  `horizontalrule` at line 14). `typst-show.typ` shares 40 of 109 non-blank lines with pandoc
  3.13\'s default typst template, `template.typ` 8 of 17, `biblio.typ` 7 of 15, and `notes.typ`
  matches in structure and comment. `editorial-marks.typ` and `numbering.typ` share none. A bare MIT
  `LICENSE` does not carry the BSD-3 notice and terms.
- **The TeX trees.** `latex-template/` and `beamer-template/` carry seven and six `.latex` partials
  copied from pandoc (verified byte-identical to pandoc 3.13\'s own for the six that
  exist both places at the time of that check) plus the tweaked `common.latex`. Since then q2 has
  modified `hypersetup.latex` in both trees (the `pdfauthor` list join) and `latex-template/template.tex`
  (the KOMA guard), so they hold modified pandoc-derived files and are under the same
  dual license. The notice must cover the modifications, not only verbatim copies. The Quarto-division `.tex` partials were checked on 2026-11-24: they are mostly pandoc
text (table and numbers in plan 01, "Notices"), so they carry the same notice.
- Q1\'s `formats/typst/pandoc/` also holds `definitions.typst`, `template.typst` and
  `typst.template` (full pandoc copies), outside the `quarto/` path the repo takes.

## Open items

- **The notices file.** The new repo needs `LICENSE` (MIT, Copyright Posit Software, PBC) and a
  `NOTICE` carrying the Apache-2.0, ISC, MIT and BSD-3 texts and copyright lines above, and the
  attribution for the Typst and TeX partials derived from pandoc (plan 01).
- **The pampa HTML template carries no notice.** `crates/pampa/resources/templates/html/` is adapted
  from pandoc 3.8\'s `default.html5` and `styles.html` with no license or copyright header. If q2
  elects BSD-3-Clause, the copyright notice and terms must be retained: add a header or a notice
  file next to the templates. Not done.
- **Does q2 distribute pandoc?** `pandoc-wasm` is fetched, and the release may bundle pandoc
  binaries; GPL compliance for distribution (source offer and so on) is a question beyond
  relabeling. Not investigated.
- Whether the `lunacolors` upstream license is as assumed (not checked); luacov is MIT (verified).
- Whether other `resources/vendored.toml` entries have stale labels; only the GPL ones were checked.
