# Survey E: portability of F/M/EXCL-2/SPLIT Q1 filters to pampa's Lua engine

Q1 sources: `/Users/gordon/src/q2/.worktrees/spike-filter-registry/resources/pandoc-filters/filters/` (`F/`).
pampa Lua: `crates/pampa/src/lua/`.

## What pampa's engine actually provides (verified by grep of the Rust registrations)
- `pandoc.*`: all block/inline/Table/Row/Cell/Caption/Figure/List/Attr constructors, `walk` (incl. `Pandoc:walk` = full doc walk with Meta + Pandoc handlers),
  `pandoc.utils` = `stringify, blocks_to_inlines, equals, type, sha1, normalize_date, to_roman_numeral, to_simple_table, from_simple_table`,
  `pandoc.text` (incl. `sub`), `pandoc.path`, `pandoc.json`, `pandoc.mediabag`, `pandoc.system`, `pandoc.log`, `pandoc.read` (formats: markdown/qmd/json ONLY), `pandoc.write` (html/json/native/qmd/plain; no `markdown` name check needed for error paths).
- Globals: `PANDOC_READER_OPTIONS`, `FORMAT`, `quarto.{version,base64,json,log,warn/error,config,utils.{type,as_inlines,as_blocks},attribution,doc.{is_format,isFormat,hasBootstrap,add_html_dependency,include_text}}`.
- **Absent** (grep finds nothing): `param()`, `_quarto.*` (ast.walk, format.is\*Output, traverser, modules.\*, projectOffset, ast.vault, scaffold_element, resolve_custom_data), `flags`, `quarto.utils.match`, `quarto.DecoratedCodeBlock/FloatRefTarget/Theorem/Proof/Callout` constructors, `is_regular_node/is_custom_node`, `crossref` global, `currentFileMetadataState`/filemetadata, `pandoc.pipe`, `pandoc.read(...,"html")`, `import()`, `string_to_quarto_ast_blocks`, run emulation.
- Shimmable in ~50 lines of Lua with no Rust: `param()` (backed by a table), `_quarto.format.is*Output` (from `FORMAT`/`quarto.doc.is_format`), `_quarto.ast.walk` (= `el:walk(filter)` when no custom nodes are present), `_quarto.modules.constants/patterns/path` (pure Lua modules, copy verbatim), `tcontains/attribute/parseTableCaption` (common/\*.lua helpers, pure Lua).

Legend: `pure-pandoc` = only std pandoc API (+ the trivial shims above). `needs-Q1-runtime` = needs a named piece pampa lacks that is NOT custom nodes. `needs-custom-nodes` = depends on Q1 custom-node machinery. "Standalone?" = can be lifted from its entry without bundle siblings.

## Table

| Filter (source) | Lines (filter + helper libs) | Class | Needs / evidence | Standalone? |
|---|---|---|---|---|
| post-cell-cleanup (`F/quarto-post/cellcleanup.lua`) | 15 | pure-pandoc | `Div` only; zero Q1 calls | yes, trivially |
| strip-notes-from-hidden (`F/quarto-pre/hidden.lua:84-111`) | 28 | pure-pandoc | `Div/Span` + `_quarto.ast.walk` -> `el:walk{Note=...}` | yes (separate function from `hidden()`) |
| normalize_fixup_data_uri_image_extension (`F/normalize/fixupdatauri.lua`) | 38 | pure-pandoc | `Image` + `PANDOC_READER_OPTIONS.default_image_extension` (global exists in pampa, `filter.rs:217`); likely moot because pampa's reader never appends the extension | yes |
| line_numbers (`F/quarto-pre/line-numbers.lua`) | 35 (+ `attribute()` helper, `constants`) | pure-pandoc (w/ shims) | `CodeBlock`; `param("code-line-numbers")`, `isRevealJsOutput/isDocusaurusOutput` | yes |
| engine_escape (`F/quarto-pre/engine-escape.lua`) | 225 (+ `modules/patterns.lua` 108) | pure-pandoc | `CodeBlock/Code` + `_quarto.modules.patterns.engine_escape/shortcode` (pure Lua module) | yes |
| astpipeline-process-list-tables (`F/modules/listtable.lua`, wrapper `normalize/astpipeline.lua`) | 265 | pure-pandoc | Div -> Table via constructors (Table/Row/Cell/Caption all in pampa); `pandoc.write(...,'markdown')` only in an assert message path (use `qmd`) | yes (the module is self-contained; only the 5-line wrapper in astpipeline.lua needed) |
| pre-table-captions (`F/quarto-pre/table-captions.lua`) | 242 (+ `common/tables.lua` 153, `patterns.lua`) | pure-pandoc (w/ shims) | `.cell` Div walk, `quarto.json.decode` (present), `isLatexOutput`, `_quarto.patterns.latex*` (pure patterns). Latex-kable wrapper half is B and can be dropped/kept in pandoc | yes (F half; B half is a separable `RawBlock` branch) |
| tbl-colwidths / pre-scope-resolution (`F/quarto-pre/table-colwidth.lua` 150 is dead/commented; live code `F/modules/tablecolwidths.lua` + `resolvescopedelements.lua`) | 143 + 18 + `tableutils` 32 + `scope` 45 (+ `ast/scopedwalk.lua` 320 if reused) | needs-Q1-runtime (light) | `to_simple_table/from_simple_table` present. Needs the `context = true` scoped traversal (`_quarto.traverser` / `scopedwalk.lua`) to see ancestor `tbl-colwidths`; replaceable by a ~30-line hand-rolled recursive walk. `param("tbl-colwidths")` shim | yes (given a scope walker) |
| forward_cell_subcaps (`F/quarto-pre/parsefiguredivs.lua:813-872`) | 60 (+ `refType`, `discoverFigure`, `discoverLinkedFigure` helpers from same 872-line file, ~100) | pure-pandoc (w/ helper extraction) | Div/Table/Para/Figure traversal via `_quarto.traverser` (= nested walks), `quarto.utils.as_blocks/as_inlines`, `quarto.json.decode`: all present or shimmable | yes, but helpers live in the big `parsefiguredivs.lua` and must be copied out |
| normalize: author / citation / license meta (`F/normalize/normalize.lua` 68 + `modules/authors.lua` 1221 + `modules/license.lua` 186) | ~1475 | pure-pandoc (w/ caveats) | `Meta` handler (pampa supports it); `pandoc.utils.type/stringify/blocks_to_inlines`, `param(...)` x2, `_quarto.format.isAstOutput/parse_format/isMarkdownOutput`, `pandoc.read(bibtex,'bibtex')` at authors.lua:395 (no bibtex reader in pampa; one branch only). Q2 Rust already does author normalization, so only citation + license halves are new work | partially: `license.lua` standalone (186); `authors.lua` is huge and overlaps Rust. `shortcode_ast.parse(meta)` (also in normalize) is custom-node work and must stay out |
| project_paths (`F/quarto-pre/project-paths.lua`) | 69 (+ `constants`, `path` module) | needs-Q1-runtime (light) | `_quarto.projectOffset()` (value derivable from project context: could be a plain param); rest is `Image/Link`, `pandoc.path.join`, `pandoc.text.sub` (all in pampa). Q2 Rust `link-rewrite` may already do this (UNSURE per survey B) | yes |
| include_paths (`F/quarto-pre/include-paths.lua`) | 39 (+ `common/paths.lua` 72, `common/filemetadata.lua` 56) | needs-Q1-runtime | `currentFileMetadataState().file.include_directory` = the `<!-- quarto-file-metadata -->` RawBlock stream state machine (filemetadata.lua); pampa has none, and Rust `IncludeExpansionStage` expands includes before Lua | no (depends on file_metadata filter running first in the same traversal) |
| resourceRefs (bundle `init-metadata-resource-refs`) | ~50 + filemetadata 56 | needs-Q1-runtime | `fileMetadataState`, `file.resourceDir` | no (shares traversal state with `file_metadata`) |
| astpipeline-process-tables (raw HTML table/pre -> AST) (`F/normalize/astpipeline.lua`) | ~190 of 339 | needs-Q1-runtime | `pandoc.read(html+raw_html)` (pampa has no html reader), `pandoc.pipe`/`quarto call inline-css` (Typst branch), `quarto.org`, `quarto.config.cli_path`, `_quarto.ast.scaffold_element`, `flags.has_tables`, `quarto.utils.match` | no |
| pre-table classes (`F/quarto-pre/table-classes.lua`) | 101 (+ `parseTableCaption` in common/tables.lua) | needs-custom-nodes (half) | `Table` branch is pure; `FloatRefTarget` branch needs the float node (`float.content/caption_long`, `ref_type_from_float`) | Table half yes; Float half no |
| fig-alt / quarto_pre_figures (`F/quarto-pre/figures.lua`) | 67 | needs-custom-nodes | `FloatRefTarget` handler is the whole point (fig-alt on the float); only the `Figure` fig-pos/env latex branch is plain (and is B) | no |
| pre-code-annotations (`F/quarto-pre/code-annotation.lua`) | 589 | needs-custom-nodes | `is_regular_node`, `is_custom_node(DecoratedCodeBlock)`, `_quarto.ast.resolve_custom_data` on `.cell` Divs (lines 381-419, 546), `_quarto.ast.walk`, ~25 `_quarto.modules.constants.k*`, `param("code-annotations")`, `_quarto.format.is*`; `quarto.doc.include_text/use_latex_package` (include_text present, use_latex_package absent). Marker-strip + OL->DL conversion (F half) is plain Div/CodeBlock/OrderedList work but is interleaved with cell/DecoratedCodeBlock lifting | no (pairs with `post-fold-code-and-lift-codeblocks-from-floats`) |
| code_filename (`F/quarto-pre/code-filename.lua`) | 72 | needs-custom-nodes | emits `quarto.DecoratedCodeBlock` | no |
| parse_floatreftargets (`F/quarto-pre/parsefiguredivs.lua`) | 872 | needs-custom-nodes | constructs `quarto.FloatRefTarget`, `crossref.categories`, `_quarto.traverser`, `string_to_quarto_ast_blocks`, DecoratedCodeBlock; also a re-parse risk vs. Rust | no |
| parse_blockreftargets (`F/quarto-pre/parseblockreftargets.lua`) | 72 | needs-custom-nodes | `quarto.Theorem/Proof`, `crossref.using_theorems/categories` | no |
| parse_md_in_html_rawblocks / extractquartodom (`F/normalize/extractquartodom.lua`) | 149 | needs-custom-nodes | `string_to_quarto_ast_blocks`, `_quarto.ast.vault`, `scaffold_element`, `pandoc.read` of Q1 reader-options state | no |
| crossref-preprocess-floats (`F/crossref/preprocess.lua`) | 29 | needs-custom-nodes | FloatRefTarget `parent_id/has_subfloats`, `crossref.subfloats` | no |
| crossref sections (`F/crossref/sections.lua`) | 113 | needs-Q1-runtime | `crossref.index.section`, `crossref.startAppendix`, `file_metadata().appendix`; Header-only AST work but index/state is Q1's crossref runtime (Rust already builds the index) | no |
| crossref figures / equations / theorems / callouts (`F/crossref/{figures 42, equations 253, theorems 136}.lua` + callout part in `crossref.lua`) | ~430 | needs-custom-nodes | `float.order`, `thm.order`, `callout.order`, `indexAddEntry`, `renderEquation` | no (Rust already owns crossref index) |
| crossref-resolveRefs (`F/crossref/refs.lua`) | 213 | needs-custom-nodes | rewrites `Cite` using `crossref.index.entries` and float/theorem/callout nodes; emission is B | no |
| post-fold-code-and-lift-codeblocks-from-floats (`F/quarto-post/foldcode.lua`) | 163 | needs-custom-nodes | lifts DecoratedCodeBlock/annotation DL out of FloatRefTargets; fold half is HTML B | no |

Excluded as non-F on closer reading: init-quarto-custom-meta-init (I), normalize-draft (B, HTML only), finalize-combined/bookCleanup (I/B), layout-lightbox (B), pre-unroll-cell-outputs (B per survey B).

## Counts (26 table rows)
- pure-pandoc: 9
- needs-Q1-runtime: 6 (tbl-colwidths, project_paths, include_paths, resourceRefs, process-tables, crossref sections)
- needs-custom-nodes: 11

## Summary (10 lines)
1. pampa already implements the std pandoc surface these filters use (constructors, walk, utils.stringify/blocks_to_inlines/to_simple_table, text, path, json, read(qmd/json), write(qmd/html/native)); the gap is Q1's own runtime, not pandoc.
2. Absent in pampa: `param()`, all of `_quarto.*`, `flags`, filemetadata state, `crossref` global, custom-node constructors, `pandoc.pipe`, html reader.
3. `param()`, `_quarto.format.is*`, `_quarto.ast.walk` (as plain `:walk`) and the pure-Lua `modules/{constants,patterns,path}` are cheap (~50 lines) shims; they unlock the whole pure-pandoc class.
4. Most portable (tiny, truly standalone): post-cell-cleanup (15), strip-notes-from-hidden (28), fixup_data_uri_image_extension (38, probably moot), line_numbers (35).
5. Next tier with real F value and no Rust equivalent: list-tables (265), table-captions (242, F half), engine_escape (225), forward_cell_subcaps (60+helpers), normalize citation/license (license.lua 186).
6. tbl-colwidths and project_paths need one small runtime piece each (scoped walker; project offset) - cheap to add, not custom nodes.
7. Everything that creates or reads FloatRefTarget / DecoratedCodeBlock / Theorem / Callout (fig-alt, code-annotations, code_filename, parse\_\*reftargets, crossref, foldcode) is custom-node-bound and not portable without reimplementing `_quarto.ast` (customnodes.lua + run emulation) or re-targeting to Q2's own node shapes.
8. include_paths / resourceRefs depend on the `quarto-file-metadata` RawBlock state machine; moot if Rust include expansion already rebases paths.
9. code-annotations (589 lines) is the largest real F gap with no Rust equivalent but is the hardest: it must be rewritten against Q2 node shapes rather than ported.
10. Caution: running pure-F filters pre-handoff on Q2's AST must not re-process what Rust already produced (table_classes, author normalization, parse\_* re-parse risks per RUBRIC); and these ports bring only ~800 lines of genuinely portable code (counting the "pure" and "light" rows), versus ~2400 lines that are not.
