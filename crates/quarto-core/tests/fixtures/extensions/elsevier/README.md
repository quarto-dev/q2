# elsevier fixture (format-extensions epic, plan 8.4)

The `elsevier` journal template from `quarto-journals/elsevier`, pinned at
commit `b766702f8a0b625eefa78c23c5137c37ff84a43c` (v0.4.5). It exercises
`format-resources` (G3), a filter under `common` that calls
`quarto.doc.cite_method()`, `add_format_resource` and `include_file` (G17),
template partials and the plural `contributes.formats` spelling.

The files under `_extensions/elsevier/` are copied **unmodified**, byte for
byte (decision 7: never edit a copied class or style file):

| Files | License |
|---|---|
| `_extension.yml`, `elsevier.lua`, `partials/*.tex`, `styles/elsevier.scss`, `LICENSE` | MIT, Copyright 2022 RStudio, PBC |
| `elsarticle.cls`, `bib/elsarticle-*.bst` | LaTeX Project Public License 1.3, Copyright Elsevier Ltd (header, lines 9-17 of each file); the repository's MIT license does not cover them |
| `bib/elsevier-harvard.csl` | CC BY-SA 3.0 (see its `<rights>` element) |

The upstream `style-guide/`, `placeholder.png` and `.github/` are left out.

`doc.qmd` is the upstream `template.qmd` trimmed: the upstream file stops at a
qmd parse error (an unclosed `*` in `(*.bst)`, G15) and holds R chunks. `doc.bib`
is the upstream `bibliography.bib`.

`elsevier-html.q1.facts` and `elsevier-pdf.q1.facts` are facts captured once
from Quarto 1; their headers carry the provenance. Recapture by hand with
`cargo xtask capture-extension-facts elsevier`. CI never runs Quarto 1.

G3 for a real PDF is not tested here: TinyTeX ships `elsarticle.cls`, so a
missing class could not fail the compile. The synthetic `.cls` fixture of plan
5.1 (`format-resources-cls`) covers it.
