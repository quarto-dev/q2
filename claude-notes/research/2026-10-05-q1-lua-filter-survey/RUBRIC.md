# Survey rubric: Q1 Lua filter list vs Q2's Rust pipeline

Goal: classify every entry (and, for bundled `combineFilters` entries, every member) of
Q1's filter list for non-HTML output formats, to test the **Clean Cut hypothesis**:
"Q1's pipeline splits cleanly in the middle: almost all format-agnostic (front-end)
features are in the first half and are implemented in Q2 Rust; the second half is
format-specific rendering that Q2 should keep running as Lua."

Worktree (read-only, do NOT edit anything): /Users/gordon/src/q2/.worktrees/spike-filter-registry
- Q1 entry point + group tables + assembly: resources/pandoc-filters/filters/main.lua
  (groups: quarto_init_filters, quarto_pandoc_shim_filters, quarto_normalize_filters,
  quarto_pre_filters, quarto_crossref_filters, quarto_layout_filters,
  quarto_post_filters, quarto_finalize_filters; ordering/assembly ~ lines 719-800)
- Full ordered list of the 92 registry names: scratchpad/q1-list.txt (path given in your task)
- Q2 design: claude-notes/designs/pandoc-hybrid-architecture.md (§5 unified cut, §6 buckets B1-B4)
- Q2 authoritative classification: `BUCKETS` const + `PANDOC_TRANSFORM_EXCLUDED` in
  crates/quarto-core/src/pipeline.rs; Rust transforms in crates/quarto-core/src/transforms/
- Params Rust feeds Lua: crates/quarto-core/src/pandoc_filters/params.rs
- The wire-format shim (Q2 -> Q1 nodes): resources/pandoc-filters/filters/quarto2-shim.lua
- Prior audit finding (hints, verify don't trust): real Lua-only front-end work with no Rust
  equivalent: code annotations, tbl-cap/table-captions, tbl-colwidths, unroll-cell-outputs,
  fig-alt, line-numbers, table_classes, normalize's citation/license/JATS parts. Re-parse
  risks (Q1 filter re-wrapping something Q2's Rust already produced): parse_floatreftargets,
  parse_blockreftargets, code_filename, author normalization, forward_cell_subcaps.
  Inert-by-params: shiny, llms, hidden(), bootstrap panel filters, output-location,
  draft, list-tables, latex font/meta injection.

## What Q2 does now
Rust runs a B1 (format-neutral core: shortcodes, conditional content, metadata/author/date
normalization, callout/theorem/proof/float/equation sugar, crossref index+resolve, panel-tabset
sugar, footnotes B1 half), B2 (family scaffolding, HTML/reveal only), B3 (resource collection,
link rewrite, appendix structure). Then emits a wire-format AST (CustomNodes with plain_data)
and pandoc runs the vendored Q1 Lua: the quarto2 shim decodes the wire nodes into real Q1
nodes, then Q1's own chain runs, then pandoc's writer. B4 (format presentation) is the Lua tail.

## Per-entry fields (one row each)
- `name`: registry name (for bundles: `bundle/member`)
- `group`: Q1 group
- `does`: one line, what it does
- `layer`: one of
  - `F` = format-agnostic front-end feature (transforms document semantics identically for
    every output format; would belong in Q2 Rust B1/B2/B3)
  - `B` = format-specific rendering/backend (B4: output depends on the target format)
  - `I` = infrastructure/state (sets up or tears down state other filters read; entry-point
    markers; flags; metadata plumbing)
  - `M` = mixed (names which parts are F, which are B)
- `q2_rust`: the Rust transform/stage that already does this (cite file), or `partial: ...`,
  or `none` (an F feature q2 has not built), or `n/a` (B/I)
- `gate`: how the filter is gated (param, format predicate, flag); and whether Q2's params.rs
  makes it inert/active for docx, pptx, typst, latex, gfm, odt, epub, jats, markdown-family,
  ipynb. Read params.rs; say which gate params Rust never sets.
- `interference`: does running it AFTER Q2's Rust + shim risk double-processing or wrong output
  (e.g. re-parses something Rust already produced)? yes/no/unknown + why
- `provides`: state/flags/AST shape later filters need from this one (so removing it breaks them)
- `needs`: state this filter needs from earlier ones
- `verdict`: one of
  - `KEEP-B` genuinely format-specific; Q2 should keep running it
  - `KEEP-I` infrastructure other kept filters need
  - `EXCL-1` obviously excludable: Rust does it, or inert for every non-HTML format Q2 supports,
    or HTML-only
  - `EXCL-2` arguably excludable: F feature with no Rust equivalent yet (Q2 must implement it)
    OR interferes with Q2 output. State precisely which, and what Q2 would lose today
  - `SPLIT` mixed entry; says how to split
  - `UNSURE` with the specific question that would resolve it
- `confidence`: high/medium/low, and `evidence` (file:line cites)

## Clean Cut evidence (the point of the exercise)
In addition to rows, report the cut itself:
1. Position of every `F` or `EXCL-2` entry relative to entry `post-quarto` and relative to the
   Q2 shim position (entry `quarto2-wire-shim`). List every INVERSION: an F entry in the second
   half (after post-quarto), or a B entry in the first half.
2. Any ordering/state dependency that crosses the cut in either direction (a kept B filter that
   reads state an excluded F filter writes -> Q2 must supply that contract).
3. Whether the cut is better described per-entry than per-position.

Be concrete and cite file:line. Do not speculate: when you can't determine something say UNSURE
and what would resolve it. Do NOT spawn sub-agents. Do NOT edit any repo file. Write your result
as a markdown file at the output path in your task (table of rows + the three cut sections).
