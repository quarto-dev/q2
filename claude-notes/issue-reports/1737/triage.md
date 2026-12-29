# Issue #1737 — the `quarto.brand` Lua module is missing

- **GitHub**: https://github.com/quarto-dev/q2/issues/1737
- **Reporter**: @mcanouil (Mickaël Canouil), 2026-12-24
- **Triage date**: 2026-12-29
- **Branch**: `issue-1737` (topic branch in the main checkout, not a worktree, at the user's request), based on `main` @ `88f2a0e04`
- **Braid**: bd-k2nrlocb
- **Scope**: all five `quarto.brand` functions, in q2's own Lua environment and in filters after `quarto`. The sibling gaps (#1735, #1736, #1738, #1739, #1742) and the overall design (#1743) are excluded.

## Summary

A filter that calls `quarto.brand` stops an HTML render, because q2's own Lua
environment does not define the module. I reproduced that, and the related
report that docx filters after `quarto` have the module but no brand data.
**Conclusion: real gap; the brand data exists in q2 and has to be passed to
Lua.** `get_color` and `get_typography` need a design of their own, because
Quarto 1 builds them on its Typst CSS module.

## Reproduction

`repro/` is the project from the issue:

```bash
cd repro && q2 render index.qmd
```

```text
Error: Lua filter error: runtime error: filter.lua:2: attempt to index a nil value (field 'brand')
```

Expected, as in Quarto 1: the page contains `PRIMARY=#b22222`.

`probe/` calls every function with a range of colors, sizes and logos, and
writes the results to `out-FORMAT.txt`. `before.qmd` runs it before `quarto`,
`after.qmd` after it. It needs an `icon.png` (an empty file will do). The
recorded output:

- `quarto1-html.txt`, `quarto1-typst.txt`: Quarto 1, `before.qmd`
- `q2-after-quarto-docx.txt`, `q2-after-quarto-typst.txt`: q2, `after.qmd`

The Typst renders of the probe fail to compile, in both versions, after the
filter has written its output. The probe's brand uses colors that Quarto 1's
Typst conversion does not support.

## Localization

- `crates/pampa/src/lua/quarto_api.rs`, `register_quarto_api`: the `quarto`
  table, with no `brand`.
- `crates/pampa/src/lua/host_context.rs`: how host values such as
  `quarto.project` reach filters and shortcodes; the model to copy.
- `crates/quarto-core/src/pandoc_filters/typst_brand.rs`, `build_brand_param`:
  builds the data `brand.lua` reads, for Typst only.
- `crates/quarto-core/src/pandoc_filters/typst_params.rs`: its module comment
  records that the other Pandoc formats do not get `brand`.
- `crates/quarto-sass/src/config.rs`, `resolve_brand_modes`: loads the brand.
- Quarto 1: `src/resources/filters/modules/brand/brand.lua` and
  `modules/typst_css.lua`.

## Open questions — resolved during triage

**What do Quarto 1's functions return outside Typst?** `get_color` returns the
CSS value. `get_typography` returns Typst syntax for literal colors
(`rgb("#0066cc")`) and for `rem` sizes (`0.9*12pt`), in HTML and docx as well.

**Is Quarto 1's Typst output worth copying exactly?** Not entirely. `get_color`
returns `nil` for `rebeccapurple` and `hsl(...)`, and `red` becomes Typst's
`red`, a different color. The plan leaves this choice to the maintainer.

**Does q2 have a CSS color parser?** No general one: `hephaestus.rs` parses hex
colors only. The `color` crate is in `Cargo.lock` through hephaestus.

## Outcome / recommended next step

Filed bd-k2nrlocb. The plan is `claude-notes/plans/2026-12-29-lua-quarto-brand.md`,
awaiting review.

## Verification commands used

```bash
gh issue view 1737 --repo quarto-dev/q2 --json title,body,author,createdAt,labels,comments
braid search 1737; braid search quarto.brand; braid search get_color
cargo xtask verify --skip-hub-build
q2 render index.qmd                      # in a copy of repro/
quarto render before.qmd --to html       # and typst, in a copy of probe/
q2 render after.qmd --to docx            # and typst, in a copy of probe/
```

## Cross-references

- bd-qnylgu69: the `brand` shortcode, which can reuse the same data
- bd-pqj37chw: Lua API parity gaps; added `HostContext`
- #1743: the Lua environment as a whole
