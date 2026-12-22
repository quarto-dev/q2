# typst-packages-browser

Synthetic extension for plan 6.4 of the format-extensions epic: `acme` ships a `@preview` and a
`@local` Typst package that its `typst-show.typ` partial imports. A PDF render of `acme-typst`
(native `q2 render`, `q2 preview`, or the hub-client Download menu) tints the page and prints
`ACME-PKG-HEADER ACME-LOCAL-NOTE` in the header only when the extension's packages reach the compile.
