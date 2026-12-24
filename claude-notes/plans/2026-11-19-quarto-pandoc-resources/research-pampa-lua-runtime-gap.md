---
title: 'Research: what a pampa-hosted Lua stage could run'
date: 2026-11-19
date-modified: 2026-11-20
description: 'Lists what pampa''s Lua runtime provides today (built from the source and confirmed by a probe), corrects the survey''s claims about what it lacks, and keeps the open questions about hosting Q1 front-end filters before the pandoc handoff.'
status: draft  # Runtime surface verified 2026-11-20; the portability table is still unverified model output.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Source:** [`../../research/2026-10-05-q1-lua-filter-survey/out-E-portability.md`](../../research/2026-10-05-q1-lua-filter-survey/out-E-portability.md)

**Status (2026-11-20):** a pampa-hosted Lua stage is **out of scope** for the epic; this note records the
evidence in case it is revisited.

## The idea

The user asked (2026-10-05) whether the filters that sit in the middle of the pandoc chain but are
really front-end work could run in a "compatible q2 Lua filter pipeline" inside pampa, before the
handoff, instead of in pandoc afterward. pampa hosts a Lua engine (`crates/pampa/src/lua/`);
`UserFiltersStage` runs user filters through it.

## What pampa provides today

Built from `create_filter_environment_with` (`crates/pampa/src/lua/filter.rs:170-278`) and
`register_pandoc_namespace` (`constructors.rs:966-1025`), then confirmed by running a probe filter
through `q2 render --to docx` with the installed q2 0.39.0 (built 2026-11-04; the registration code
matches the dump, but the binary may not be exactly this branch). Evidence: verified.

- **Globals:** `FORMAT`, `PANDOC_VERSION` (fixed at 3.0.0 in `create_filter_environment_with`), `PANDOC_API_VERSION`,
  `PANDOC_SCRIPT_FILE`, `PANDOC_READER_OPTIONS` and `PANDOC_WRITER_OPTIONS` (defaults only),
  `PANDOC_STATE`, `meta`, `text`, `warn`, `fatal`, a scoped `require`, and every safe stdlib plus `debug` on native (`native_lua_state`, GH #1012)
  (a restricted stdlib plus synthetic `io` and `os` on WASM).
- **`pandoc.*`:** all inline and block constructors, `Pandoc`, `Meta*`, `Cell`, `Row`, `Table*`,
  `Figure`, `Caption`, `Citation`, `ListAttributes`, `Blocks`, `Inlines`, `Nodes`, `List`,
  `SimpleTable`; `read`, `write`, `readers`, `writers`, `ReaderOptions`, `WriterOptions`, **`pipe`**
  (`system.rs:142`; a non-zero exit raises, as in Pandoc), `types.Version`; `utils` (`blocks_to_inlines`,
  `equals`, `from_simple_table`, `normalize_date`, `sha1`, `stringify`, `to_roman_numeral`,
  `to_simple_table`, `type`); `system`, `path`, `text`, `mediabag`, `json`.
- **`quarto.*`:** `warn`, `error`, `config` (str, md, path, glob, expr, null), `version`,
  `base64.encode`, `json`, `log` (output, debug, info, warning, error, trace, setloglevel,
  loglevel; `warning` and `error` record located diagnostics), `utils` (as_blocks, as_inlines,
  dump, resolve_path, type), `doc` (is_format, isFormat,
  add_html_dependency (scripts and stylesheets with their `attribs`, `meta` entries written as `<meta>`
  tags, `resources`, per-file `name`), attach_to_dependency, add_resource, include_text, has_bootstrap,
  input_file, output_file, `language` (the resolved language terms), and camelCase aliases), `paths.typst`, `project.profile`, `metadata.get`, `attribution.*`, `markdown`,
  `component`, `include`, `lmd`.

## What it lacks (verified)

- **Q1 runtime:** `param`, `_quarto`, `flags` and `crossref` are nil. Every `quarto.<CustomNode>`
  constructor is absent (Callout, Tabset, Theorem, Proof, FloatRefTarget, PanelLayout,
  DecoratedCodeBlock, ConditionalBlock, Shortcode, and the rest).
- **Q1 helpers:** `quarto.utils.combineFilters`, `file_metadata_filter`, `match`;
  `quarto.doc.file_metadata`, `quarto.doc.crossref`; `quarto.shortcode`, `quarto.format`,
  `quarto.project.directory`; and `quarto.paths.tinytex_bin_dir` (only the vendored `init.lua`
  defines it, and it loads only in the real-Pandoc leg; the TeX epic recorded that a user filter
  calling it fails with "attempt to call a nil value", and decided not to expose it to pampa,
  `06.4-tinytexbindir-and-discovery.md:61,69`).
- **Pandoc modules:** `require` fails for `lpeg`, `re`, `pandoc.template`, `pandoc.layout`,
  `pandoc.structure`, `pandoc.zip`, `pandoc.format`, `pandoc.log`, `pandoc.scaffolding`,
  `pandoc.cli`, `pandoc.lpeg`; and `pandoc.utils.make_sections`, `run_lua_filter` and
  `citeproc` are nil (`pandoc.utils.references` exists since #1407: `lua/references.rs`). Live Q1 users: lpeg in `customnodes/shortcodes.lua`,
  `common/wrapped-filter.lua`, `quarto-pre/shortcodes-handlers.lua`, `datadir/readqmd.lua`,
  `lpegshortcode.lua`, `lpegfenceddiv.lua`; `pandoc.template` in `common/pandoc.lua`;
  `make_sections` and `pandoc.structure` in `quarto-post/dashboard.lua`; `pandoc.utils.references`
  in `quarto-pre/bibliography-formats.lua` (met since #1407); `pandoc.format` in `readqmd.lua`.

**The "about 50 lines of shim" claim is unsupported.** `param()` is 7 lines
(`pandoc/datadir/init.lua:599-605`). The format predicates are `datadir/_format.lua`, 360 lines of
pure Lua that need `FORMAT`, `param()` (for five predicates) and
`PANDOC_WRITER_OPTIONS.extensions` (`_format.lua:146`). If pampa loaded `_format.lua` verbatim,
`param` plus glue could plausibly be about 50 lines (inferred); that covers only `_quarto.format.*`.
It does not unlock the custom-node rows: the main consumers of `_quarto` in the filters are
`_quarto.ast.walk` (119 uses), `add_renderer` (41), `resolve_custom_data` (24), `traverser` (20),
`add_handler` (15), `scaffold_element` (9) and `modules.*`, which need the custom-node machinery
(`ast/customnodes.lua`, 574 lines; `customnodes/*` about 3,900 lines). There are 117 `param(` call
sites in 60 files, and 8 files use `flags.`. `param()`, `_quarto` and Q1\'s own `quarto` table all
come from `datadir/init.lua` (1,098 lines; `_quarto = {` at 763, `quarto.doc` at 842, `quarto.utils`
at 995); pampa never runs `init.lua`.

## What was established earlier

- For the pandoc-hybrid formats (docx, pptx, typst, ...), Q1\'s whole `main.lua` chain runs only
  inside the pandoc subprocess, after the Rust stages and JSON serialization (read in the 2026-10-05
  session).
- A comment in `crates/quarto-core/src/stage/stages/user_filters.rs` (in the hybrid-target post-filter forwarding) states that user
  "post" filters are forwarded into `main.lua`\'s entry points for hybrid targets because "pampa\'s Lua
  engine never implemented the Q1-ported pure-Lua helpers" such as
  `quarto.utils.file_metadata_filter`. Verified 2026-11-19.
- The survey\'s portability pass (unverified model output) classified 26 front-end-shaped rows: 9
  `pure-pandoc`, 6 `needs-Q1-runtime`, 11 `needs-custom-nodes`. Its per-row labels were not checked.
- Candidate filters the table named as easy: `post-cell-cleanup` (15 lines),
  `strip-notes-from-hidden` (28), `line_numbers` (35, needs a trivial shim),
  `fixup_data_uri_image_extension` (38, likely moot in q2); plain pandoc with no Rust equivalent:
  `list-tables` (265, now known to be inert for qmd input; see the
  [Tier 2 note](research-tier2-front-end-features.md)), `engine_escape` (225), the front-end half of
  `table-captions` (242).
- The TeX epic touches `UserFiltersStage` (`user_filters.rs`; the TeX additions are citeproc defaults per
  target, `keeps_cites_for_margin` (q2's citeproc keeps each resolved `Cite` node for margin citations
  on the TeX family, so no warning is raised), and citation-key checks restricted to Typst) and adds no
  pampa Lua API. The pampa Lua APIs added since the first survey (`quarto.utils.dump`,
  `quarto.doc.attach_to_dependency`, `quarto.doc.language`, `add_html_dependency` `attribs` and `meta`,
  located `warn` diagnostics) came from separate fixes.

## Trade-offs to understand

- Running front-end filters before the handoff would keep q2\'s front end a single pipeline, let
  traces record their effect, and shrink the pandoc chain toward back-end work only.
- A pampa-hosted filter would be Lua that q2 owns and that diverges from Q1\'s file, unless the same
  file can run in both runtimes.
- Eleven of the 26 depend on Q1\'s custom-node machinery (the reason the wire shim exists); they
  cannot move without reimplementing it.
- Moving a filter between pampa and pandoc changes where user "post" filters must be placed and the
  double-execution risk.

## Questions

- Could a small shim library (in the shared repo) give `param()` and the format predicates to both
  runtimes, so one file serves both? The profile\'s `services` could carry the runtime-specific
  part.
- Does the stage belong in the `UserFilters` machinery or as a separate stage with its own trace
  entry?
- Which of the nine pure-pandoc filters are still live and unported, after verification?
- Interaction with plan 06: is a pampa stage a new "destination" the pruning ledger records?
- Whether the survey\'s per-row portability labels are right (not checked).
