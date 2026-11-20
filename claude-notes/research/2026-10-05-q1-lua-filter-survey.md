# Q1 Lua filter list vs Q2's Rust pipeline: Clean Cut survey (2026-10-05)

Question: does Q1's 92-entry filter list (non-HTML formats) split cleanly, with
format-agnostic front-end (F) work first (and implemented in Q2 Rust) and format-specific
back-end (B4) work after? Four read-only survey slices, rubric in
`2026-10-05-q1-lua-filter-survey/RUBRIC.md`, per-entry tables in `out-A..D.txt` in that
directory (A = entries 1-17, B = 18-36, C = 37-59, D = 60-92). The four tables are raw
subagent output kept verbatim as `.txt`, not `.md`: their dense inline markup does not parse
as qmd, and the notes site renders every `.md` file. Verdicts: `EXCL-1` obviously
excludable, `EXCL-2` arguably excludable (F work with no Rust yet, or interference),
`KEEP-B`, `KEEP-I`, `SPLIT`, `UNSURE`. The agents' claims are model output; spot-verify
before acting on any single row.

## Result: the Clean Cut holds at the tail, fails in the front half

**Per-position it does not hold; per-entry it does.** The shim (entry 6) is already the
cut where Q2's AST enters Q1, but Q1's own order does not respect the F/B boundary.

- **Tail (D, entries 60-92): clean B.** Nothing live is format-agnostic. Per-format entries
  are builders that check the format at construction and return `{}`; only gfm and hugo gate
  on the `format-identifier` param rather than `FORMAT`. A flat union list is therefore
  format-correct; per-format lists would add little.
- **Pre group (B, 18-36): not clean.** All entries lie between the shim and `post-quarto`,
  but roughly a third are B (bibliography-formats, code-annotations-meta,
  unroll-cell-outputs, font-fallback, meta-inject, book_numbering, docx fixup). Mixed entries
  needing SPLIT: table-captions, code-annotations, fig-alt, line_numbers.
- **Init/normalize (A, 1-17): not "F done in Rust".** About eight format-agnostic features
  are Lua-only: list-tables, raw-HTML table -> Table, citation meta, license meta,
  forward_cell_subcaps, code_filename, qmd/pandoc-reader raw blocks, parts of
  parse_floatreftargets. `normalize` and `astpipeline-process-tables` are SPLIT.
- **Crossref/layout/early post (C, 37-59):** Lua crossref (internal mode) is mostly
  redundant with Rust B1. Inversions: crossrefMetaInject, resolveRefs emission and
  equations/renderEquation are B filters before `post-quarto`; layout-panels,
  columns-preprocess and the annotation-lift half of fold-code are F-shaped but after
  `post-quarto`, with no Rust equivalent (all feed B renderers).

## Tier 2 candidates (F work with no Rust equivalent; Q2 must implement)

code-annotation marker strip + OL-to-DL; `tbl-cap` on engine cells; `tbl-colwidths`;
fig-alt; line-numbers; `engine_escape`; `strip-notes-from-hidden`; list-tables; raw-HTML
table -> Table; citation/license meta; forward_cell_subcaps; code_filename;
layout-panels / columns-preprocess; annotation-lift half of fold-code. Excluding any of
these regresses Q2 output until the Rust port lands (roadmap decision, not a pruning one).

## Inert entries (Tier 1 material)

About 18 pre-group entries are inert because Rust never sets their gate param (shiny, llms,
hidden(), has-bootstrap, output-location). In the tail: jats x2, asciidoc, dashboard, ipynb,
hugo, email, revealjs-in-Lua, ojs, code-options, finalize-cites, wrapped-writer; the last
four gate on params Rust never sets and would activate silently if it ever sets them (prefer
excluding from the list over relying on the gate). Also inert: both manuscript entries,
lightbox, indexCites, figCleanup, responsive\*, delink, reveal, writeIndex. Dead Lua: the
`contents` and `brand` shortcodes are dropped by Rust with Q-16-3 before Lua sees them.

## Must stay (infrastructure / state-coupled)

- `flags` (entry 17) gates 19 downstream entries incl. B-only ones in the second half
  (`runemulation.lua:62`); dropping it breaks them unless Q2 sets the flags.
- `post-quarto` and `pre-render` are user-filter anchors.
- Live tail core, state-coupled: `render_extended_nodes`, the descaffold half of
  `finalize-combined-1`, `finalize-dependencies`, `layout-meta-inject-latex-packages` (reads
  `layoutState.hasColumns`, written only by layout filters), the `has_pandoc3_figure` flag.
- `pre-write-results` and its feeders have no Rust reader; `pre-code-annotations-meta`
  depends on `pre-code-annotations` state.

## State Q2 must supply across the cut

`crossref.options`, `crossref.categories` (shim needs them); `reader_options` via
`quarto_pandoc_reader_opts`; `_content_hidden_meta`; `fileMetadataState`.

## Risks found

- **Subfloat latent gap:** `crossref-preprocess-floats` is the only provider of
  `float.parent_id`/`has_subfloats`; Rust's index defers subfloats (`crossref_index.rs:461`).
  It is skipped for docx/pptx/odt/gfm/html-presentation (external numbering), so subfloats
  there are a latent gap. For typst/epub it overwrites Rust's order (documented at
  `params.rs:312-334`).
- Authors may be normalized twice (Rust, then Lua `normalize`); idempotence UNSURE.

## Consequences for the spike design

1. Bundles must be split into named members before pruning is expressible
   (`normalize-combined-1/2`, `pre-combined-*`, `post-figureCleanupCombined`, `finalize-combined*`).
2. Mixed entries (SPLIT list above) need either a split or a keep-with-reason.
3. Infrastructure dependencies (`flags`, crossref state) need explicit "provides/needs" in the
   registry so the assembly can be checked, not just run.
4. A union list is sufficient; per-format lists are optional.
5. Portability of F filters to a pampa-hosted Lua stage (`out-E-portability.md`, 26 rows):
   9 `pure-pandoc`, 6 `needs-Q1-runtime`, 11 `needs-custom-nodes`. pampa lacks `param()`, all
   `_quarto.*`, `flags`, filemetadata state, the `crossref` global, the custom-node constructors,
   `pandoc.pipe`, and an html reader; `param()` plus the format predicates are ~50 lines of shim.
   Most portable: post-cell-cleanup (15 lines), strip-notes-from-hidden (28), line_numbers (35),
   fixup_data_uri_image_extension (38, likely moot in Q2); plain-pandoc with no Rust equivalent:
   list-tables (265), engine_escape (225), table-captions F half (242).
