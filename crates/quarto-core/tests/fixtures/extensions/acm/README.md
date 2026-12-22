# acm fixture (format-extensions epic, plan 8.5)

The `acm` journal template from `quarto-journals/acm`, pinned at commit
`7cdb5410434dcd6007d2699ed54d5637037d3e2e`. It is the regression fixture for
the singular `contributes.format` (G4), a document's own `acm-pdf:` key (G19)
and the extension's `csl` and `bibliography` handling (G20).

The files under `_extensions/acm/` are copied **unmodified**, except that
`acmart.cls`, `acmart.dtx` and `sample-franklin.png` are left out:

- `acmart.cls` names no license ("see the source file") and `acmart.dtx`
  belongs with it, so neither is vendored until the license is established
  (decision 7). `_extension.yml` does not list them under `format-resources`,
  so the facts tests do not need them; a real PDF compile uses TinyTeX's own
  `acmart.cls`.
- `sample-franklin.png` is an unused sample image.

| Files | License |
|---|---|
| the extension (`_extension.yml`, `*.lua`, `*.tex`, `*.scss`, `*.csl`) and `LICENSE` | MIT, Copyright (c) 2022 RStudio, PBC |
| `aft.cls`, `te.bst` | LaTeX Project Public License 1.3c (as stated in each file) |
| `acmnumeric.bbx`, `acmauthoryear.bbx`, `acm*.cbx`, `acmdatamodel.dbx` | no license stated in the files |
| `ACM-Reference-Format.bst` | public domain (its header says so) |
| the `.csl` files | CC BY-SA 3.0 (see each file's `<rights>` element) |

`build-acm-authors.lua` is empty upstream and is copied as is.

`doc.qmd` is the upstream `template.qmd` trimmed to its front matter and the
first sections (its later indented code block is a Q-2-59 case, G15), with a
two-entry `doc.bib` in place of the 1,600-line upstream bibliography.

`acm.q1.facts` and `acm-pdf.q1.facts` are facts captured once from Quarto 1;
their headers carry the provenance. Recapture by hand with
`cargo xtask capture-extension-facts acm`. CI never runs Quarto 1.
