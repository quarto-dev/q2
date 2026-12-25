# TeX fixup source (pinned upstream)

This directory holds no vendored bytes. It records the Quarto 1 TypeScript that
`crates/quarto-core/src/tex_fixup/` ports to Rust, so that a Quarto 1 pin bump cannot change
one half of a marker pair (the Lua that emits a marker, or the text pass that resolves it)
without the other showing up in `cargo xtask vendored outdated`.

Ported at quarto-cli ref `v1.11.6` (the same ref as `resources/pandoc-resources`).

## Ported files

| Upstream file | What is ported |
|---|---|
| `src/format/pdf/format-pdf.ts` | `pdfLatexPostProcessor` (`:387-474`), `processLines` (`:487-522`) and every line processor it registers (through `:1271`) |
| `src/command/render/output-tex.ts` | the post-Pandoc `.tex` handling the processors run behind |

## Order contract

The processors run in two passes, in Quarto 1's registration order; the slot names and the
registration conditions are in `crates/quarto-core/src/tex_fixup/mod.rs` (`Slot`,
`pass1_processors`, `pass2_processors`), and a test pins them. Two orderings are observable:
the sidenote conversion precedes the caption-footnote lifter, and a processor that returns a
multi-line replacement hands a later processor that text as one line.

## Refreshing

When `cargo xtask vendored outdated` reports that `format-pdf.ts` or `output-tex.ts` changed:

1. Diff the two files between the recorded ref and the new one in
   `external-sources/quarto-cli`.
2. Port each processor change into the matching submodule of `tex_fixup/` (`floats`,
   `bibliography`, `margin`, `annotations`) or, for a registration change, into `mod.rs`.
3. Update the ref above and the `version` of the `tex-fixup-source` asset in
   `resources/vendored.toml` together.
