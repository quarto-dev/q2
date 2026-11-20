---
title: 'Research stub: license labels and notices for vendored resources'
date: 2026-11-19
description: 'Records why q2 labeled Quarto-derived assets GPL-2.0, what the correct licenses are, the edits already made on this branch, and the notice question that remains for the pampa HTML template.'
status: in-progress  # The label fix is made but uncommitted; the template notice is open.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)

## Finding

q2's `resources/vendored.toml` said `license = "GPL-2.0"` for `pandoc-filters`, `language`,
`formats`, and `knitr-r-scripts`, and `resources/pandoc-filters/README.md` said the filters were
"licensed under the GPL v2 License (with Quarto-specific exceptions)". That is stale. Quarto 1 is
MIT: its `COPYING.md` is the MIT text (Copyright Posit Software, PBC), switched by commit
`28cdb28f9` ("mit license") on 2023-11-15; the first release tag containing it is `v1.4.505`.

## Where the label came from

A subagent traced it on 2026-11-19 (verified with `git log -S`, partly inferred):

- The README sentence was added on 2026-09-19 in `ee7d5d77b` ("Vendor Q1's Lua filter pipeline...",
  vendoring at v1.11.3).
- Every `license = "GPL-2.0"` line was added on 2026-10-21 in `e4bc9c8d6` ("vendored: checked
  registry...", co-authored with Claude); the registry author likely reused the README wording for
  the other quarto-cli copies.
- The wording looks like a stale paraphrase of quarto-cli's old `COPYRIGHT` file, which before the
  relicense said "With the exceptions noted below, this code is released under the GPL, version 2 or
  later". In v1.11.6 the same file says "MIT License", and its "exceptions" are third-party
  components.
- It was not an old-source problem: every pin (v1.10.3-116, v1.11.3, v1.11.6) is after the
  relicense, and no vendored file carries its own GPL header.

## Corrections made (uncommitted, branch `feature/quarto-pandoc-resources`)

- `vendored.toml`: `pandoc-filters`, `language`, `formats`, `knitr-r-scripts` now `MIT`;
  `pandoc-wasm` now `GPL-2.0-or-later` (it is a build of pandoc itself);
  `pandoc-html-template` now `GPL-2.0-or-later OR BSD-3-Clause (pandoc template, dual-licensed,
  John MacFarlane); MIT (Quarto partials)`.
- `resources/pandoc-filters/README.md`: License section now says MIT and points at Quarto's
  `COPYING.md` and `COPYRIGHT`.
- Checked: Quarto v1.11.6's `COPYRIGHT` lists no exceptions, and no license files exist under the
  filters, `rmd`, `language`, or the copied `formats` paths (license files in Q1's `src/resources`
  are third-party code in other directories). `formats/epub/styles.html` is "adapted" from a Q1
  file that came from pandoc's `styles.html`, but contains no pandoc default-style text.

## Pandoc's rule

Pandoc is GPL-2.0-or-later; derived works use that license. Pandoc's own `COPYRIGHT` states that its
templates (`data/templates`) are dual-licensed as either GPL (v2 or later) or, at the user's option,
the BSD 3-clause license (Copyright (c) 2014-2024 John MacFarlane).

## Open items

- **The pampa HTML template carries no notice.** `crates/pampa/resources/templates/html/` is adapted
  from pandoc 3.8's `default.html5` and `styles.html` and has no license or copyright header. If q2
  elects BSD-3-Clause, the copyright notice and terms must be retained: add a header or a NOTICE
  file next to the templates. Not done.
- **Does q2 distribute pandoc?** `pandoc-wasm` is fetched, and the release may bundle pandoc
  binaries; GPL compliance for distribution (source offer and so on) is a question beyond
  relabeling. Not investigated.
- **The new repo needs an MIT `LICENSE`** matching Quarto's, copyright Posit Software, PBC (plan 01),
  and its README should say what is third-party, if anything.
- Whether the `quarto-cli` `COPYRIGHT` file's "exceptions noted below" wording (the file is 25 lines
  and lists none at v1.11.6) matters for copying filters.
- Whether other `resources/vendored.toml` entries have similar stale labels; only the GPL ones were
  checked.

## Review findings (2026-11-20)

A reviewer read file headers across `resources/pandoc-filters` and Pandoc\'s `COPYRIGHT`. Evidence:
verified by grep unless marked inferred. Q1\'s `COPYING.md` is MIT and its `COPYRIGHT` (v1.11.6, 25
lines) lists no exceptions. No `LICENSE`, `COPYING` or `NOTICE` file exists anywhere under the
vendored tree (only `modules/license.lua`).

**Third-party headers that contradict a bare MIT:**

| File | Header |
|---|---|
| `pandoc/datadir/luacov/reporter/html/prettify.js` (lines 3-15) and `lang-lua.js` | Copyright Google Inc., Apache License 2.0 |
| `filters/rmarkdown/pagebreak.lua:4-8` | Copyright 2017-2019 Benct Philip Jonsson and Albert Krewinkel, ISC-style permission notice (must stay in all copies) |
| `filters/common/base64.lua:4,160-190` | Public domain Lua base64, offered as MIT (Copyright 2018 Ilya Kolbin) or Unlicense |
| `pandoc/datadir/_json.lua:1-22` | Copyright 2020 rxi, full MIT text; notes it includes unreleased upstream changes |
| `filters/modules/jog.lua:3-4` | Copyright 2024 Albert Krewinkel and Carlos Scheidegger, MIT "see LICENSE" (no file present) |
| `pandoc/datadir/logging.lua:3-4` | Copyright 2022 William Lupton, MIT "see LICENSE file" (no file present) |
| `filters/modules/listtable.lua:2-5` | Copyright 2021 Martin Fischer, MIT, with Posit changes 2025 |
| `filters/quarto-post/latexdiv.lua:2-6` | "License: Public domain", ported from rstudio/rmarkdown |
| `filters/common/lunacolors.lua:3-4` | Copyright 2021 Hilbis; no license named in the header, upstream license not checked |
| `pandoc/datadir/luacov/**` (luacov proper) | No header; upstream is MIT (inferred, not verified) |
| `tests/unit-lua/luaunit.lua` (outside the current scope) | BSD, "see LICENSE.txt" |

No GPL file header exists in the vendored tree.

**Pandoc-derived Typst partials, a case the stub did not cover.** The `typst-template/` partials
carry no license headers. Q1\'s `llm-docs/pandoc-quarto-typst-templates.md:14-48` says they decompose
pandoc\'s `default.typst` and `template.typst`. Evidence of verbatim pandoc text: `definitions.typ:1`
reads "Some definitions presupposed by pandoc\'s typst output" and appears in `pandoc -D typst`
(line 1, with `horizontalrule` at line 14). `typst-show.typ` shares 40 of 109 non-blank lines with
pandoc 3.13\'s default typst template, `template.typ` 8 of 17, `biblio.typ` 7 of 15, and `notes.typ`
matches in structure and comment. `editorial-marks.typ` and `numbering.typ` share none. Pandoc\'s
`COPYRIGHT` (lines 70-75) licenses `data/templates` as GPL-2.0-or-later or BSD-3-Clause, Copyright
2014-2024 John MacFarlane; a bare MIT `LICENSE` does not carry the BSD-3 notice and terms. The
pampa HTML template is therefore not the only pandoc-derived file.

**The TeX trees add a larger case.** `latex-template/` and `beamer-template/` carry seven and six
`.latex` partials that override Pandoc\'s own partials by name and track Pandoc\'s template at the
pin (`resources/vendored.toml`, from `feature/tex-output`). Whether those files are Pandoc-derived
and under the same dual license was not checked; do so before the new repo ships them under MIT.

**For plan 01:** the repo needs a `NOTICE` or third-party file in addition to the MIT `LICENSE`,
carrying the Apache-2.0, ISC, MIT and BSD-3 texts and copyright lines above, plus the
Pandoc-derived Typst and TeX partials\' attribution.
