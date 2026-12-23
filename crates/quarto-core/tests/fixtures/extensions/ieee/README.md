# ieee fixture (format-extensions epic, plan 8.3)

The `ieee` journal template from `quarto-ext/typst-templates` (directory
`ieee`, v0.2.0), pinned at commit `79fcc3a4cd1b59543d962367c6d6d257c7beab56`.
It is the real-extension check for staging an extension's own Typst packages
(G21): the template requests `@preview/charged-ieee:0.1.4`, which the extension
ships under `_extensions/ieee/typst/packages/`, so the render must work with
the network closed.

Everything under `_extensions/ieee/` is copied **unmodified**. Left out:
`ieee.png`, an unused 1.4 MB sample image, and `.quartoignore`.

| Files | License |
|---|---|
| the extension (`_extension.yml`, `*.typ`) and `LICENSE` | CC0-1.0 (repository root `LICENSE`) |
| `typst/packages/preview/charged-ieee/0.1.4/` | MIT-0, Typst GmbH (its own `LICENSE`) |

`doc.qmd` is the upstream `template.qmd` unmodified; `refs.bib` is upstream's.

`ieee-typst.q1.facts` holds the PDF text lines captured once from Quarto 1;
its header carries the provenance (Quarto 1 version and commit, date, pin).
Recapture by hand with `cargo xtask capture-extension-facts ieee`. CI never
runs Quarto 1.
