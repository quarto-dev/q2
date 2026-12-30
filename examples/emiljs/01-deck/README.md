# An emil.js deck

A slide deck written in Quarto Markdown and drawn by
[emil.js](https://github.com/posit-dev/emil.js) (`format: emiljs`).

```bash
q2 render slides.qmd
q2 preview --static slides.qmd
```

Rendering needs Node.js 24 or later. See the
[emil.js page](../../../docs/presentations/emiljs/index.qmd) of the
documentation.

What the deck shows:

- slides from headings, as in `format: revealjs`;
- slide options in a metadata block under the heading;
- a bundled theme adjusted by a Sass file (`custom.scss`);
- columns, a callout, steps and a positioned block.

This example is not in `manifest.yml`: the documentation build does not
run Node.js.
