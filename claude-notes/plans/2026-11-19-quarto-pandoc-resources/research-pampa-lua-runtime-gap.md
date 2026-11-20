---
title: 'Research stub: what a pampa-hosted Lua stage could run'
date: 2026-11-19
description: 'Records the survey''s portability data for running Q1 front-end filters inside pampa before the pandoc handoff, and the open questions about the runtime pieces pampa lacks.'
status: draft  # Stub. The portability table is unverified model output.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Source:** [`../../research/2026-10-05-q1-lua-filter-survey/out-E-portability.md`](../../research/2026-10-05-q1-lua-filter-survey/out-E-portability.md)

## The idea

The user asked (2026-10-05) whether the filters that sit in the middle of the pandoc chain but are
really front-end work could run in a "compatible q2 Lua filter pipeline" inside pampa, before the
handoff, instead of in pandoc afterward. pampa hosts a Lua engine (`crates/pampa/src/lua/`);
`UserFiltersStage` runs user filters through it.

## What was established

- For the pandoc-hybrid formats (docx, pptx, typst, ...), Q1's whole `main.lua` chain runs only
  inside the pandoc subprocess, after the Rust stages and JSON serialization. Verified in the
  2026-10-05 session by reading the stages.
- A comment in `crates/quarto-core/src/stage/stages/user_filters.rs` (near line 274) states that
  user "post" filters are forwarded into `main.lua`\'s entry points for hybrid targets because
  "pampa's Lua engine never implemented the Q1-ported pure-Lua helpers" such as
  `quarto.utils.file_metadata_filter`. Verified on 2026-11-19.
- The survey's portability pass (unverified model output) classified 26 front-end-shaped rows:
  9 `pure-pandoc` (only the standard pandoc Lua API), 6 `needs-Q1-runtime`, 11
  `needs-custom-nodes`.
- Per that table, pampa lacks `param()`, every `_quarto.*` module, `flags`, the file-metadata state,
  the `crossref` global, the custom-node constructors, `pandoc.pipe`, and an HTML reader. A 2026-11-19
  grep for pampa's Lua API was too loose to confirm or refute this. The claim that `param()` plus the
  format predicates are about 50 lines of shim is unverified.
- Candidate filters named by the table as easy: `post-cell-cleanup` (15 lines),
  `strip-notes-from-hidden` (28), `line_numbers` (35, needs a trivial shim),
  `fixup_data_uri_image_extension` (38, likely moot in q2); plain pandoc with no Rust equivalent:
  `list-tables` (265), `engine_escape` (225), the front-end half of `table-captions` (242).

## Trade-offs to understand

- Running front-end filters before the handoff would keep q2's front end a single pipeline, let
  traces record their effect, and shrink the pandoc chain toward back-end work only.
- A pampa-hosted filter would be Lua that q2 owns and that diverges from Q1's file, unless the same
  file can run in both runtimes.
- Eleven of the 26 depend on Q1's custom-node machinery (the reason the wire shim exists); they
  cannot move without reimplementing it.
- Moving a filter between pampa and pandoc changes where user "post" filters must be placed (see the
  forwarding comment above) and the double-execution risk.

## Questions

- What exactly does pampa's Lua runtime provide today, as a list from the source, not a grep?
- Could a small shim library (in the shared repo) give `param()` and the format predicates to both
  runtimes, so one file serves both?
- Does the stage belong in the `UserFilters` machinery or as a separate stage with its own trace
  entry?
- Which of the nine pure-pandoc filters are still live and unported, after verification?
- Interaction with plan 06: is a pampa stage a new "destination" the pruning ledger records?

## What pampa provides today (2026-11-20)

Built from `create_filter_environment_with` (`crates/pampa/src/lua/filter.rs:170-277`) and
`register_pandoc_namespace` (`constructors.rs:966-1015`), then confirmed by running a probe filter
through `q2 render --to docx` with the installed q2 0.39.0 (built 2026-11-04; the registration code
matches the dump, but the binary may not be exactly this branch). Evidence: verified.

- **Globals:** `FORMAT`, `PANDOC_VERSION` (fixed at 3.0.0, `filter.rs:249`), `PANDOC_API_VERSION`,
  `PANDOC_SCRIPT_FILE`, `PANDOC_READER_OPTIONS` and `PANDOC_WRITER_OPTIONS` (defaults only),
  `PANDOC_STATE`, `meta`, `text`, `warn`, `fatal`, a scoped `require`, and the full stdlib on
  native (a restricted stdlib plus synthetic `io` and `os` on WASM).
- **`pandoc.*`:** all inline and block constructors, `Pandoc`, `Meta*`, `Cell`, `Row`, `Table*`,
  `Figure`, `Caption`, `Citation`, `ListAttributes`, `Blocks`, `Inlines`, `Nodes`, `List`,
  `SimpleTable`; `read`, `write`, `readers`, `writers`, `ReaderOptions`, `WriterOptions`, `pipe`,
  `types.Version`; `utils` (`blocks_to_inlines`, `equals`, `from_simple_table`, `normalize_date`,
  `sha1`, `stringify`, `to_roman_numeral`, `to_simple_table`, `type`); `system`, `path`, `text`,
  `mediabag`, `json`.
- **`quarto.*`:** `warn`, `error`, `config` (str, md, path, glob, expr, null), `version`,
  `base64.encode`, `json`, `log` (output, debug, info, warning, error, trace, setloglevel,
  loglevel), `utils` (as_blocks, as_inlines, resolve_path, type), `doc` (is_format, isFormat,
  add_html_dependency, add_resource, include_text, has_bootstrap, input_file, output_file, and
  camelCase aliases), `paths.typst`, `project.profile`, `metadata.get`, `attribution.*`, `markdown`,
  `component`, `include`, `lmd`.

**Absent** (verified):

- Q1 runtime: `param`, `_quarto`, `flags` and `crossref` are nil. Every `quarto.<CustomNode>`
  constructor is absent (Callout, Tabset, Theorem, Proof, FloatRefTarget, PanelLayout,
  DecoratedCodeBlock, ConditionalBlock, Shortcode, and the rest).
- Q1 helpers: `quarto.utils.combineFilters`, `file_metadata_filter`, `match`, `dump`;
  `quarto.doc.file_metadata`, `quarto.doc.crossref`; `quarto.shortcode`, `quarto.format`,
  `quarto.project.directory`; and `quarto.paths.tinytex_bin_dir` (only the vendored `init.lua`
  defines it, and it loads only in the real-Pandoc leg).
- Pandoc modules: `require` fails for `lpeg`, `re`, `pandoc.template`, `pandoc.layout`,
  `pandoc.structure`, `pandoc.zip`, `pandoc.format`, `pandoc.log`, `pandoc.scaffolding`,
  `pandoc.cli`, `pandoc.lpeg`; and `pandoc.utils.make_sections`, `references`, `run_lua_filter`,
  `citeproc` are nil. Live Q1 users: lpeg in `customnodes/shortcodes.lua`,
  `common/wrapped-filter.lua`, `quarto-pre/shortcodes-handlers.lua`, `datadir/readqmd.lua`,
  `lpegshortcode.lua`, `lpegfenceddiv.lua`; `pandoc.template` in `common/pandoc.lua`;
  `make_sections` and `pandoc.structure` in `quarto-post/dashboard.lua`; `pandoc.utils.references`
  in `quarto-pre/bibliography-formats.lua`; `pandoc.format` in `readqmd.lua`.

**Corrections to the claims above:**

- **`pandoc.pipe` exists** (`crates/pampa/src/lua/system.rs:142`; a non-zero exit raises, as in
  Pandoc). The table\'s claim that it is missing is wrong.
- **"`param()` plus the format predicates is about 50 lines" is unsupported.** `param()` is 7 lines
  (`pandoc/datadir/init.lua:599-605`). The predicates are `datadir/_format.lua`, 360 lines of pure
  Lua that need `FORMAT`, `param()` (for five predicates) and
  `PANDOC_WRITER_OPTIONS.extensions` (`_format.lua:146`). If pampa loaded `_format.lua` verbatim,
  `param` plus glue could plausibly be about 50 lines (inferred). That covers only `_quarto.format.*`.
- **It does not unlock the custom-node rows.** The main consumers of `_quarto` in the filters are
  `_quarto.ast.walk` (119 uses), `add_renderer` (41), `resolve_custom_data` (24), `traverser` (20),
  `add_handler` (15), `scaffold_element` (9) and `modules.*`. These need the custom-node machinery
  (`ast/customnodes.lua`, 574 lines; `customnodes/*` about 3,900 lines). There are 117 `param(`
  call sites in 60 files, and 8 files use `flags.`.
- `param()`, `_quarto` and Q1\'s own `quarto` table all come from `datadir/init.lua` (1,098 lines;
  `_quarto = {` starts at 763, `quarto.doc` at 842 and `quarto.utils` at 995). pampa never runs
  `init.lua`.
- The user-filter tracer overlaps: see plan 04.

**Not checked:** whether the survey\'s per-row portability labels are right.
