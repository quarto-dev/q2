# Pandoc Filters

This directory contains Lua filters from Quarto 1 that are used with Pandoc to produce non-HTML output formats (docx, pptx, etc.). These files are copied from the TypeScript Quarto repository (`quarto-cli`) at the pinned tag and maintained locally.

## Contents

- `filters/` - Quarto's pandoc filter suite
  - `main.lua` - Main filter entry point (172 `import()` directives, two of
    which — `quarto2-shim.lua` and `quarto-finalize/docx-bookmarks.lua` — are
    q2's own, not from `v1.11.6`)
  - `ast/` - AST manipulation utilities
  - `common/` - Common functionality
  - `crossref/` - Cross-reference processing
  - `customnodes/` - Custom node handling
  - `customwriter/` - Custom writer implementation
  - `layout/` - Layout processing
  - `llms/` - LLM-related filters
  - `modules/` - Module system
  - `normalize/` - Normalization filters
  - `quarto-finalize/` - Final processing
  - `quarto-init/` - Initialization
  - `quarto-internals/` - Internal utilities
  - `quarto-post/` - Post-processing
  - `quarto-pre/` - Pre-processing
  - `rmarkdown/` - R Markdown compatibility

- `pandoc/datadir/` - Pandoc data directory with Lua utilities
  - `init.lua` - Main initialization script
  - `_base64.lua`, `_format.lua`, `_json.lua`, `_utils.lua` - Utility modules
  - `logging.lua`, `lpegfenceddiv.lua`, `lpegshortcode.lua` - Parsing utilities
  - `profiler.lua`, `readqmd.lua` - Performance and parsing tools
  - `luacov/` - Code coverage utility

- `typst-template/` - the 8-partial typst doctemplate (pandoc-hybrid-typst
  Phase 1), vendored **unmodified** from
  `src/resources/formats/typst/pandoc/quarto/` (a different upstream
  subtree than `filters/`/`pandoc/datadir/` above, but the same pin — see
  Source below). `template.typ` is the orchestrator passed to pandoc's
  `--template`; the other 7 (`numbering.typ`, `definitions.typ`,
  `typst-template.typ`, `page.typ`, `typst-show.typ`, `notes.typ`,
  `biblio.typ`) are `$partial.typ()$`-included by it and by each other, and
  must stay flat siblings — Pandoc resolves a partial relative to the
  *including* template's own directory, so nesting them would break the
  chain. Materialized by
  `crate::pandoc_filters::bundle::extract_typst_template`, independent of
  the `filters/`/`pandoc/datadir/` layout above (`--template` and
  `--data-dir`/`-L` are unrelated pandoc mechanisms). One Q2 customization
  lives here (the editorial-mark functions, GH #1102); see its "Ours vs.
  pinned" entries below.

- `latex-template/` - the 23-file latex template tree, vendored
  from `src/resources/formats/pdf/pandoc/` at the same pin, with q2-only
  patches to `template.tex` and `hypersetup.latex` (see "Ours vs. pinned"):
  `template.tex`, 15 Quarto-division `.tex` partials (`babel-lang`,
  `before-bib`, `biblio`, `biblio-config`, `citations`, `doc-class`,
  `graphics`, `after-body`, `before-body`, `pandoc`, `tables`, `tightlist`,
  `before-title`, `title`, `toc`) and 7 Pandoc-division `.latex` partials
  (`after-header-includes`, `common`, `document-metadata`, `font-settings`,
  `fonts`, `hypersetup`, `passoptions`) that override Pandoc's built-in
  partials by name. Upstream's reference copies `latex.template` and
  `latex.common` are skipped (not used at render time). Flat siblings, for
  the same `$partial()$` reason as `typst-template/`. Embedded as
  `crate::pandoc_filters::LATEX_TEMPLATE_DIR` and extracted by
  `bundle::extract_latex_template`; nothing renders with it yet (plan 3.4
  stages it). The sibling `latex-template.sha256` (one `<sha256>  <name>`
  line per file, kept outside the embedded directory) is checked by the
  `latex_template_manifest` test. The seven `.latex` partials also track
  Pandoc's own template at `PANDOC_PIN`, so refresh them on a pandoc bump
  (`dev-docs/pandoc-wasm-bump.md`), then rewrite the manifest. Q2-only
  patches: `template.tex` and `hypersetup.latex` (see "Ours vs. pinned").

- `beamer-template/` - the 22-file beamer template tree, vendored
  from `src/resources/formats/beamer/pandoc/` at the same pin, with one q2-only
  patch to `hypersetup.latex` (see "Ours vs. pinned"):
  `template.tex` plus the same partials as `latex-template/` minus
  `document-metadata` (15 Quarto-division `.tex` partials and 6 `.latex`
  partials: `after-header-includes`, `common`, `font-settings`, `fonts`,
  `hypersetup`, `passoptions`). Upstream's reference copies `beamer.template`
  and `latex.common` are skipped. Flat siblings, as for `latex-template/`.
  Embedded as `crate::pandoc_filters::BEAMER_TEMPLATE_DIR` and extracted by
  `bundle::extract_beamer_template`; nothing renders with it yet (plan 7.2).
  The sibling `beamer-template.sha256` is checked by the
  `beamer_template_manifest` test. The six `.latex` partials also track
  Pandoc's own template at `PANDOC_PIN`, so refresh them on a pandoc bump
  (`dev-docs/pandoc-wasm-bump.md`), then rewrite the manifest. No q2-only
  changes yet.

### Required runtime layout

At runtime these two subtrees must be materialized on disk as **siblings
under one shared root**, not extracted independently:

```
<share>/
├── filters/
│   └── main.lua
└── pandoc/
    └── datadir/
        └── init.lua
```

`init.lua:257` builds pandoc's Lua filter search path as
`pandoc.path.normalize(PANDOC_STATE.user_data_dir .. '/../../filters/?.lua')`,
where `PANDOC_STATE.user_data_dir` is set by pandoc's own `--data-dir` flag.
Climbing two levels up from `<share>/pandoc/datadir` lands at `<share>`, so
`filters/` must sit exactly two directories above `pandoc/datadir/`. Two
independent extractions (e.g. two separate `ResourceBundle`s, each with its
own temp directory) cannot produce this layout. `--data-dir` alone is also
not sufficient: `init.lua` additionally requires `QUARTO_SHARE_PATH` set to
`<share>` (so its own `require '_format'` etc. resolve) and
`QUARTO_FILTER_DEPENDENCY_FILE` set to a writable file path. See
`crates/quarto-core/src/pandoc_filters/bundle.rs` (materializes the layout)
and `crates/quarto-core/src/pandoc_filters/harness.rs` (the env contract and
the `pandoc` invocation shape), with tests in
`crates/quarto-core/tests/integration/pandoc_transport.rs`.

## Source

These files are copied from:
- quarto-cli tag: `v1.11.6`
- pandoc version: `3.13`

To update: Check the original repository at that tag for any changes.

## Updating

To re-vendor these files when quarto-cli updates:

1. Ensure v1.11.6 (or newer tag as needed) is available in the quarto-cli checkout
2. Extract the subtrees:
   ```bash
   cd /path/to/quarto-cli
   git archive v1.11.6 src/resources/filters src/resources/pandoc/datadir | \
     tar -xf - -C /path/to/q2/resources/pandoc-filters
   ```
3. Move extracted files to correct locations:
   ```bash
   mv src/resources/filters/* resources/pandoc-filters/filters/
   mv src/resources/pandoc/datadir/* resources/pandoc-filters/pandoc/datadir/
   ```
4. **IMPORTANT:** After re-vendor, read the "Ours vs. pinned" section below and restore any Q2 customizations

## Why Local Copy?

These files are maintained as a local copy rather than referencing `external-sources/` directly because:

1. **Build reproducibility**: The build should work without external-sources being checked out
2. **Embedded at compile time**: Files are embedded into the binary via `include_dir!`
3. **Version control**: Changes to these resources are tracked in the repository
4. **CI/CD compatibility**: CI builds don't need to check out quarto-cli

## Ours vs. pinned

The following files and modifications are *not* from `v1.11.6` and should be preserved on re-vendor. Check the list is complete with a tree diff before and after any re-vendor (`git archive <tag> src/resources/filters | tar -x -C <tmp>; diff -rq <tmp>/src/resources/filters resources/pandoc-filters/filters`): the 2026-10-21 resync (bd-jsfg1494) found five patched files missing from this list.

**Format for entries:** List items must be shaped exactly as `` - `<path/from/repo/root>` — description `` (backtick immediately after `- `) so the `cargo xtask lint` rule `vendored-pandoc-filters` can verify the path exists. The rule checks that every path listed here actually exists on disk.

- `resources/pandoc-filters/filters/main.lua` — patched six times, independently.
  (0) bd-2uva9urq: the `pre-shortcodes-filter` entry's flag is changed from
  `has_shortcodes` to `q2_lua_shortcodes_disabled` (never set), marked
  `QUARTO2-PATCH`. The `shortcodes_filter()` call stays, since
  `process_shortcodes()` needs the `_shortcodes_filter` it assigns.
  Re-enable by restoring the flag (see `bd-qwgu94f4`).
  (1) Task 8: two edits marked `QUARTO2-PATCH`: an
  `import("./quarto2-shim.lua")` line after the `customnodes/*.lua` import
  block, and a `tappend(quarto_filter_list, quarto_pandoc_shim_filters)`
  line spliced between `quarto_init_filters` and `quarto_normalize_filters`.
  Both are anchored by group name in the patch comments, not by line
  number, since `main.lua`'s group contents have been refactored twice in
  two years. (2) P3 Task 6, upstream PR quarto-dev/quarto-cli#14913: edits
  marked `QUARTO-PATCH` convert the old `if enableCrossRef then` gate to
  `_quarto.modules.crossref_numbering.assign_crossref_numbers()`, and add a
  fail-fast guard rejecting `crossref-numbering: external` combined with a
  LaTeX-family or Typst target.
  (3) bd-ykjwiqcc, backport of upstream PR quarto-dev/quarto-cli#15077
  (c1800b927; not in any tag through the v1.11.6 pin): the
  `post-render-docx-fixups` entry after `post-render-latex-fixups`, marked
  `QUARTO-PATCH`. Drop on a re-vendor to a tag that contains #15077.
  (4) GH #1650 (bd-xhf16265; ours, no upstream PR — marked
  `QUARTO2-PATCH`): the `post-finalize` entry point's own filter gets a
  docx-only `Meta` handler that removes the metadata keys q2 and these
  filters set for their own use (`biblio-config`, `format`,
  `header-includes`, `include-after`, `include-before`, `labels`,
  `listing-item`, `pagetitle`, `quarto`, `quarto-template-params`,
  `rendered`), so Pandoc's docx writer doesn't write them as custom
  document properties. User filters injected at `post-finalize` run before
  it. Test: `crates/quarto-core/tests/integration/docx_custom_properties.rs`.
  (5) GH #1649 (ours — marked `QUARTO2-PATCH`): an `import` line and a
  `docx-bookmarks` entry after `post-finalize`, for the next file.
- `resources/pandoc-filters/filters/quarto-finalize/docx-bookmarks.lua` — new
  (ours, GH #1649; a stopgap until Pandoc does this itself, see
  quarto-dev/quarto-cli#15331). Rewrites ids and the links to them just
  before Pandoc's docx writer, so a bookmark is named after its id
  (`fig-plot` → `_fig_plot`) instead of after a hash. Runs after every
  filter, including user filters, so they all see the original ids. Drop it
  once `PANDOC_PIN` has a Pandoc whose `toBookmarkName` keeps readable names.
  Test: `crates/quarto-core/tests/integration/docx_bookmark_names.rs`.
- `resources/pandoc-filters/filters/quarto-post/docx.lua` — patched (backport
  of upstream PR quarto-dev/quarto-cli#15077, c1800b927, marked
  `QUARTO-PATCH`; bd-ykjwiqcc). Appends `render_docx_fixups()`, which folds
  an image's `fig-alt` (or `alt`) into its alt inlines after figure layout,
  so Pandoc's docx writer gets the picture description. q2 depends on it:
  `crate::pandoc_filters::image_alt_encode` respells a standalone image's
  alt text as `fig-alt` at the Pandoc cut, so `parsefiguredivs.lua` does
  not read it as an implicit-figure caption. Tests:
  `crates/quarto-core/tests/integration/fig_alt.rs`. Drop on a re-vendor to
  a tag that contains #15077.
- `resources/pandoc-filters/filters/crossref/crossref.lua` — patched (ours,
  bd-2uva9urq; no upstream PR — marked `QUARTO2-PATCH`). The
  `pre-shortcodes-filter` entry's flag is changed from `has_shortcodes` to
  `q2_lua_shortcodes_disabled`, the same flag-gate as in `main.lua`; Rust owns
  shortcode expansion, and the Lua pass double-expanded escaped shortcodes.
- `resources/pandoc-filters/filters/quarto-post/latex.lua` — patched (ours,
  bd-bsfr5p6u; no upstream PR — marked `QUARTO2-PATCH`). A numbered
  callout's LaTeX title takes the `crossref-<type>-title` term from the
  `language` param when one is set, as q2's HTML does (`crossref:
  nte-title: …` reaches it through `language_resolve`; Quarto 1's schema
  rejects that key and no shipped catalog defines the term for a callout
  type). The simple box's fallback is the localized `callout-<type>-title`
  term rather than the English category prefix, so `lang: nl` reads
  "Opmerking 1" in both appearances. Test:
  `test_latex_callout_title_honors_crossref_title_option` in
  `crates/quarto-core/tests/integration/pandoc_shim.rs`.
- `resources/pandoc-filters/filters/quarto2-shim.lua` — new (ours, Task 8;
  body implemented across P5 Tasks 1-8, plus a post-review fix wave).
  Decodes Q2's wire-format `CustomNode` scaffold back into real Q1 nodes,
  so Q1's own render handlers run: Route R (Callout, Tabset, Theorem,
  Proof, FloatRefTarget — a real Q1 constructor exists) and Route N
  (CrossrefResolvedRef, Equation — no Q1 constructor; the shim calls Q1's
  render functions directly). The `routes` R/N classification is derived
  from `route_handlers`'s keys, not hand-maintained as a second table.
  LaTeX cross-references (plan 1.2 of the LaTeX fix plans, `QUARTO2-PATCH`
  in `route_crossref_resolved_ref`): for `_quarto.format.isLatexOutput()`
  (`latex`, `pdf`, `beamer`) a resolved reference is the prefix half plus a
  raw `\ref{id}` (`refs.lua:51-86`), honoring `custom_ref_command` first,
  with no baked number and no `Link`. An unresolved reference is the bold
  `?@id` (`refs.lua:127-130`). Unlike Quarto 1, the shim does **not** call
  `warn("Unable to resolve crossref ...")` there: q2's own unresolved-crossref
  warning is the only one (a Lua `warn` would add an unlocated `Q-11-1`).
  Equation alt text (plan 3.6, `QUARTO2-PATCH` in `route_equation`): the
  span's `alt` attribute is passed to `renderEquation` (Quarto 1,
  `equations.lua:55-65`), so Typst writes `alt:` for an equation with `alt=`.
  Figure floats (plan 3.6, `QUARTO2-PATCH` in `route_float_ref_target`): for
  LaTeX output an image caption equal to the float caption is cleared, as
  Quarto 1's `parsefiguredivs.lua:508` does, so it is not written as `alt=`.
- `resources/pandoc-filters/filters/quarto2-shim-probe.lua` — new (ours, P5
  Task 1). A test-only observer `-L` filter appended after `main.lua` by the
  harness's `run_main_lua_capturing_ast`, capturing the post-filter AST for
  assertions without displacing the real writer. Never part of the
  production filter chain.
- `resources/pandoc-filters/filters/modules/crossref_numbering.lua` — new
  (upstream, carried early via P3 Task 6, upstream PR
  quarto-dev/quarto-cli#14913). Defines `crossref_present()` /
  `assign_crossref_numbers()`, separating "should captions/refs still show
  numbers" from "should quarto itself compute those numbers" — the second
  question is false under `crossref-numbering: external`.
- `resources/pandoc-filters/filters/modules/import_all.lua` — patched (P3
  Task 6, upstream PR quarto-dev/quarto-cli#14913). One line marked
  `QUARTO-PATCH`: registers `crossref_numbering` in `_quarto.modules`.
- `resources/pandoc-filters/filters/customnodes/floatreftarget.lua` —
  patched (P3 Task 6, upstream PR quarto-dev/quarto-cli#14913). Four call
  sites marked `QUARTO-PATCH`: converted from `param("enable-crossref",
  true)` to `_quarto.modules.crossref_numbering.crossref_present()`.
- `resources/pandoc-filters/filters/modules/callouts.lua` — patched (P3
  Task 6, upstream PR quarto-dev/quarto-cli#14913). Two sites marked
  `QUARTO-PATCH`: one call site converted the same way as
  `floatreftarget.lua`; the other adds a guard against a missing
  `callout.order` field.
- `resources/pandoc-filters/filters/crossref/format.lua` — patched (P3
  Task 6, upstream PR quarto-dev/quarto-cli#14913). One site marked
  `QUARTO-PATCH`: `refNumberOption` guards against `crossref.startAppendix`
  being nil. Plan 2.2 of the docx book epic adds a `QUARTO2-PATCH` in
  `formatNumberOption`: when `order.chapter` is present (Rust's chapter
  component for a merged book: the chapter number or the appendix letter),
  it replaces the `section[1]`, `maxHeading`, and `startAppendix` logic and
  is composed as `chapter.order` (also in the list-style branch), so the
  label styles keep working. Without `order.chapter` (single documents,
  EPUB's Lua-computed orders) the Q1 logic runs unchanged.
- `resources/pandoc-filters/filters/layout/ipynb.lua` — comment-only
  addition (P3 Task 6, upstream PR quarto-dev/quarto-cli#14913, not
  marked `QUARTO-PATCH` since no logic changed). Explains why the two
  `param("enable-crossref", true)` reads here are deliberately *not*
  converted to `crossref_present()`: both predicates dispatch to the same
  `render_ipynb_layout` callback, so the pair is a verified no-op
  regardless of which flag it reads.
- `resources/pandoc-filters/filters/quarto-pre/book-numbering.lua` — new
  (ours, book-projects P2; no upstream PR — marked `QUARTO2-PATCH`, not
  `QUARTO-PATCH`, per the `main.lua` Task 8 convention for Q2-authored
  changes). The `Header` handler reads `quarto-book-item-*` Pandoc
  attributes (stamped by Q2's single-file merge step,
  `crates/quarto-core/src/project/book/merge.rs`) directly, instead of
  `currentFileMetadataState().file` (Q1's own mechanism, populated from
  the paired `<!-- quarto-file-metadata: ... -->` comment markers by
  `common/filemetadata.lua`). Additive, not a replacement: the merge step
  still emits both forms from the same data, since the comment markers
  are the *only* channel the unpatched `orange-book` Typst extension's own
  filter reads via `quarto.doc.file_metadata()`. Along the way, this fixes
  a read that was dead in Q1 too — Q1's `bookItemMetadata`
  (`book-render.ts`) never sets a `file.appendix` field, so the "mark
  appendix chapters for epub" rule was unreachable; the new
  `quarto-book-item-appendix` attribute (set only on appendix chapters —
  kind `Appendix`, `file: Some`) makes it live. Tests:
  `crates/quarto-core/tests/integration/book_numbering_lua.rs`.
- `resources/pandoc-filters/filters/quarto-post/typst-brand-yaml.lua` —
  patched (ours, P8 orange-book; no upstream PR — marked `QUARTO2-PATCH`).
  One site: the `Meta` handler's guard that replaces `meta.brand` with an
  empty table before building `meta.brand.typography` only recognized
  `not meta.brand` or `pandoc.utils.type(meta.brand) == 'Inlines'` — Q1's
  own YAML-metadata-block parser always encodes a scalar front-matter
  string (e.g. `brand: _brand.yml`, a bare path) as `MetaInlines`. Q2
  pre-types metadata in Rust from `ConfigValue` and serializes a literal
  scalar string as `MetaString` instead, which Lua sees as a plain
  `string`, not `Inlines` — the guard let it through and the next line
  crashed indexing a string. Added `pandoc.utils.type(meta.brand) ==
  'string'` to the guard. Tests: the `typst/orange-book` smoke-all
  fixture (`crates/quarto/tests/smoke-all/typst/orange-book/`).
- `resources/pandoc-filters/filters/modules/mediabag.lua` — patched (ours,
  b372c3d39, typst smoke-all P5; no upstream PR). Adds `typst_root_relative`,
  which rebases `write_mediabag_entry`'s filesystem-absolute path to the
  `typst-root-dir` filter param, because Typst's `image()` treats a leading
  `/` as rooted at `--root` (the absolute path was doubled). No-op for every
  non-typst format. Used by the next two entries.
- `resources/pandoc-filters/filters/quarto-finalize/mediabag.lua` — patched
  (ours, b372c3d39). Routes the mediabag path it assigns to `el.src` through
  `typst_root_relative`. Since quarto-cli 1.11.6 dropped `quarto-post/typst.lua`'s
  hand-built `#box(image(...))` path, this is the site every Typst image goes
  through.
- `resources/pandoc-filters/filters/quarto-post/typst.lua` — patched (ours,
  f36eff1c5; no upstream PR). Pass 0 records each `Cite` node's own
  citeproc-rendered content (`citeprocInstances`, by document order) and the
  `Cite` handler emits it, so a margin citation keeps its locator, prefix and
  suffix; q2 runs citeproc only on Pass 0's side copy. (Its b372c3d39
  `typst_root_relative` call site went away with upstream's image-path
  removal in 1.11.6.)
- `resources/pandoc-filters/filters/quarto-post/typst-css-property-processing.lua`
  — patched (ours, bd-znmicp5y; no upstream PR: the two repos' filters are
  being consolidated). The `Table` handler also translates the CSS of cells
  in each body's intermediate head rows (`TableBody.head`, a list-table
  `.list-table-body` with `header-rows`) and in the foot rows; upstream
  annotates only the table head and the body rows.
- `resources/pandoc-filters/filters/normalize/astpipeline.lua` — patched
  (ours, bd-sccaj7u4, 845681b9e/761f0f114/1d0847912; no upstream PR). Q1's
  `juice()` (the `juice` npm package via `quarto run juice.ts`, which q2 does
  not ship) is replaced by `inline_css()`, which pipes the raw HTML table
  through q2's hidden `call inline-css` subcommand; there is no size limit, so
  Q1's data-URI placeholder dance is gone. Leaves the HTML as is outside the
  q2 CLI or when the call fails.
- `resources/pandoc-filters/filters/quarto-init/resourcerefs.lua` — patched
  (ours, bd-7ansf9cq, f3b6925fd). Returns early under the `single-file-book`
  param: the Rust book merge has already re-anchored chapter-relative image
  targets (`project/book/images.rs`), and doing it again prefixed the chapter
  directory twice.
- `resources/pandoc-filters/typst-template/editorial-marks.typ` — new (ours,
  GH #1102; no upstream counterpart, since editorial marks are q2-only
  syntax). Defines `quarto-insert`, `quarto-delete`, `quarto-highlight`,
  `quarto-edit-comment` and their `-block` variants, which
  `crate::transforms::EditorialMarksTypstTransform` calls. Users restyle the
  marks by redefining them in a raw-Typst `header-includes`.
- `resources/pandoc-filters/typst-template/definitions.typ` — patched (ours,
  GH #1102, marked `QUARTO2-PATCH`). Two lines appended at the end: a
  pandoc-template comment and `$editorial-marks.typ()$`. The include hangs
  off `definitions.typ` rather than `template.typ` so a user's custom
  `template:` (which replaces only `template.typ`) still gets the functions.
- `resources/pandoc-filters/latex-template/template.tex` — patched (backport of
  upstream PR quarto-dev/quarto-cli#15154, fix for #15143; not in any tag through
  the v1.11.6 pin). After `$document-metadata.latex()$`, and only when
  `pdfstandard` is set, a seven-line `\ExplSyntaxOn` block defines KOMA-Script's
  `\komascript_documentmetadata_test:` as a no-op unless it already exists.
  KOMA-Script 3.49.3 (2026-10-19) otherwise aborts every `\DocumentMetadata`
  with "\DocumentMetadata not supported!". Drop on a re-vendor to a tag that
  contains #15154 (upstream #15234 proposes a cleaner route for standards that
  need no tagging). The `latex-template.sha256` manifest carries the patched hash.
- `resources/pandoc-filters/latex-template/hypersetup.latex` — patched (ours, plan 3.4 of the
  LaTeX fix plans). The `pdfauthor` line joins the list: `pdfauthor={$for(author-meta)$$author-meta$$sep$; $endfor$}`.
  q2's `AuthorsNormalizeTransform` always sets `author-meta` as a list of plain names (for the HTML
  template), so Pandoc's own `; `-joined string never applies and the stock line printed the names
  with no separator. Quarto 1 gives the template a string, and writes `Ada Lovelace; Charles Babbage`.
  This partial now differs from both pins (the seven `.latex` partials otherwise track Pandoc's
  template at `PANDOC_PIN`). Drop on a re-vendor to a tag whose partial joins the list, or if
  `author-meta` becomes a string. The `latex-template.sha256` manifest carries the patched hash.
- `resources/pandoc-filters/beamer-template/hypersetup.latex` — patched (ours, plan 3.4 of the
  LaTeX fix plans). The `pdfauthor` line joins the list: `pdfauthor={$for(author-meta)$$author-meta$$sep$; $endfor$}`.
  q2's `AuthorsNormalizeTransform` always sets `author-meta` as a list of plain names (for the HTML
  template), so Pandoc's own `; `-joined string never applies and the stock line printed the names
  with no separator. Quarto 1 gives the template a string, and writes `Ada Lovelace; Charles Babbage`.
  This partial now differs from both pins (the seven `.latex` partials otherwise track Pandoc's
  template at `PANDOC_PIN`). Drop on a re-vendor to a tag whose partial joins the list, or if
  `author-meta` becomes a string. The `beamer-template.sha256` manifest carries the patched hash.

Upstreamed and no longer ours: `modules/typst_css.lua`'s generic-font-family
resolution (bd-hkf3r8i1) shipped in quarto-cli 1.11.6 (742f015bc) and is now
vendored verbatim, as is `typst-template.typ`'s `title: title` outline fix
(61c81493f), which q2 had carried unrecorded.

## License

These filters are part of Quarto, licensed under the GPL v2 License (with Quarto-specific exceptions). See the original quarto-cli repository for full licensing information.
