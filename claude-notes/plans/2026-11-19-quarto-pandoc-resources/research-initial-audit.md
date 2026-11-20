---
title: 'Research record: the 2026-10-05 static audit of init, normalize, and pre filters'
date: 2026-11-19
description: 'Preserves the findings of the three read-only subagent audits that opened the filter-pruning discussion, including the re-parse risks, the unknowns, and the shortcode example, all from code reading with no pandoc run.'
status: draft  # A record of unverified findings, kept because the original conversation exists only in agentsview.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Origin:** session `principled-lua-pipeline`, Oct 5, 2026, in agentsview
(`b2e89931-61c0-41a9-83ac-4b152e0d7a97`). Three Sonnet subagents read the filter source; nothing was
built or run against pandoc. Verdicts marked "inferred" in the original are noted below. Treat
every row as a lead to verify, not a fact.

## The question

q2 runs the vendored Q1 filters in pandoc after Rust hands off. Does it run all of them and disable
specific functionality when it gets in the way, or is there a principled cut that runs only the
back-end ("post-quarto") filters? The user's example: Q1 shortcodes were still running, and were
recently disabled on another branch (`bugfix/bd-2uva9urq-disable-lua-shortcodes`; see
[`2026-10-03-disable-lua-shortcodes.md`](../2026-10-03-disable-lua-shortcodes.md)).

## Short answer found

The first alternative. q2's `main.lua` assembles `init, shim, normalize, quarto-pre, crossref,
layout, quarto-post, finalize`, the same as Q1, with two q2 patches: it splices
`quarto2-shim.lua` after init and before normalize, and it gates the crossref group. The
`QUARTO_FILTER_PARAMS` blob (`params.rs`) forces `active-filters.normalization = true` and
`crossref = true` for every Pandoc-leg render. User-filter entry points are emptied because q2
runs user filters itself. The principled cut lives on the Rust side (B1-B4 in the hybrid design),
and `PANDOC_TRANSFORM_EXCLUDED` is a Rust-side deny-list. The Lua side avoids double work only in
a few places: the shim's ordering, `crossref-numbering: external`, and the patched files.

## Verdicts from the three audits (code reading)

Init, shim, and normalize:

- `meta-init`, `custom-meta-init`: needed (set up Lua globals the handlers read).
- `wire-shim`: needed (the bridge).
- `layer1-census`: inert unless an environment variable is set.
- `draft`: inert for non-HTML formats. `list-tables`: inert (inferred: pampa already converts these
  at parse time; the later survey disagreed and called it Lua-only front-end work, so this is an
  open conflict).
- `normalize`: mixed. Citation, license, and JATS-tag handling look like real work q2 does not do;
  author normalization may run a second time over metadata q2's `authors-normalize` already handled.
- `capture-reader-state`: needed but depends on `quarto_pandoc_reader_opts` being fed (unverified).
- `process-tables`: needed for raw-HTML tables from engine output.
- `parse_md_in_html_rawblocks`: inert unless an engine emits qmd or raw reader formats.

First half of the pre group:

- `flags`, `pre-read-options-again`: plumbing, needed.
- shiny, llms, `hidden()`: inert (gate parameters never set in `params.rs`: `is-shiny-python`,
  `llms-txt`, `keep-hidden`, `remove-hidden`, `clear-hidden-classes`; confirmed on 2026-11-19 that
  each is read in Lua and absent from q2's `pandoc_filters/*.rs`).
- `content_hidden()`: inert only because q2's `conditional-content` runs first and removes the
  markers; `quarto_profile` is not passed to Lua.
- `pre-bibliography-formats`: needed (carries the Typst raw-metadata workaround for pandoc issue
  11511).
- `pre-table-captions`, `pre-code-annotations`: needed (q2 has no equivalent).
  `pre-code-annotations-meta`: needed for LaTeX only.
- `pre-unroll-cell-outputs`: needed (`params.rs` sets `output-divs: false` for the formats that need
  it). `pre-output-location`: inert (revealjs is a native render).

Second half of the pre group and others: findings are in the survey (per-entry tables) and were
not separately recorded.

## Shortcodes (the user's example)

`has_shortcodes` is set by a `Shortcode` node or by `{{<` in raw or code text, link or image
targets, or attributes; a `Str` does not set it. After Q2's `ShortcodeResolve`, resolved shortcodes
are gone; escaped and passthrough ones become literal `Str`, which the Lua walk ignores. The Lua
shortcode filter is inert in the normal case. One active edge: shortcodes in code text. q2 keeps the
escaped `{{{< x >}}}`{shortcodes="false"} form there; it contains `{{<`, so the flag is set and Lua
rewrites it to `{{{< x >}}}`, which matches Q1 output (probably accidentally beneficial, an
unintended interaction). The second span uses the triple-brace escape on purpose: it renders as the
double-brace form the Lua produces.

## Re-parse risks (Q1 filter runs after the shim and could re-process Rust's work)

1. `parse_floatreftargets`, `parse_blockreftargets`: could double-wrap or renumber any `fig-` or
   `thm-` Div that Q2 left unconverted and the shim does not unwrap. Engine cells with `#fig-`
   subcells take a different path in Q1. Unverified either way.
2. `code_filename`: wraps any code block with a `filename` attribute in `DecoratedCodeBlock`; q2's
   `code-block-generate` also survives the cut, and the shim has no `DecoratedCodeBlock` route.
   One agent called it a double-wrap risk, another called it needed; both can be true.
3. Author normalization may run twice.
4. `forward_cell_subcaps` may overlap with the Rust `float_ref_target`.

## Unknowns

- `engine_escape`: does pampa already unescape fenced `{{python}}`?
- `include_paths`, `project_paths`: depend on file-metadata markers and `projectOffset()`; not traced.
- `resource_files`, `input_traits`: write to the results file; nobody checked what Rust reads.
- `capture-reader-state`, `fixup_data_uri`: depend on `quarto_pandoc_reader_opts` being fed.
- `knitr-fixup`: depends on `execution-engine` being set.
- `table_classes`: may conflict if Rust already parsed `{.striped}` out of captions.

## Suggested verification (never run)

Run the harness on a docx fixture and a typst fixture containing `fig-`, `thm-`, `filename=`,
code-text shortcodes, a `.cell` with subcaps, and an author block, and diff the AST around the
normalize group. With PR #1271's trace and plan 04's replay harness this becomes straightforward.

## Review findings (2026-11-20)

Evidence is marked: verified means read or run; inferred means deduced.

**Re-parse risks:**

1. `parse_floatreftargets`, `parse_blockreftargets`: **partly confirmed.**
   `crates/quarto-core/src/pandoc_filters/image_alt_encode.rs:1-25` states that the `Para` handler in
   `quarto-pre/parsefiguredivs.lua` (through `discoverFigure` and `discoverLinkedFigure`) is live and
   treats a paragraph holding only an image with alt text as an implicit figure; Rust works around it
   by respelling standalone alt as `fig-alt`. A test fixture showed no double-wrap in typst (each
   figure once, numbered 1 and 2). Verified.
2. `code_filename`: **not reproduced in typst or native** (`{.python filename="a.py"}`: no
   double-wrap, and no filename header, because `decoratedcodeblock.lua` drops the filename for
   typst). Not tested for docx. Verified for typst and native only.
3. Author normalization: **runs twice** (verified). `authors-normalize` is not in
   `PANDOC_TRANSFORM_EXCLUDED` (`pipeline.rs:3159-3229`) and `modules/authors.lua:1056-1079`
   re-processes the `authors` list. A two-author, two-affiliation fixture gave sane output (`aff-1`,
   `aff-2`, `by-author` entries, no duplicates). One case; idempotence is not proven.
4. `forward_cell_subcaps` overlap with `float_ref_target`: unresolved. The presenter (after the
   survey) handles `fig-subcap` and panel ids; whether it forwards subcaptions onto the children was
   not traced.

**Unknowns, answered or not:**

- **`engine_escape`: answered, and not as expected.** pampa deliberately does not unescape
  (`postprocess.rs:1031`, `:1228`; Q-2-50), and the Lua `engine_escape` undoes that in nested
  fences and in inline code (details in the Tier 2 note). Verified by fixture.
- `include_paths`, `project_paths`, `resource_files`, `input_traits`, `knitr-fixup`,
  `capture-reader-state`, `fixup_data_uri`: not traced.
- `table_classes`: not traced; the Rust `table-bootstrap-class` transform is excluded from the
  Pandoc leg (`pipeline.rs:3167`).

**Which unknowns the replay harness could answer without running pandoc by hand** (inferred):

| Answerable by replay and a leave-one-out diff | Needs more than the trace |
|---|---|
| Re-parse risks 1-4, by diffing the AST around the group on `fig-`, `thm-`, `filename=` and subcaption fixtures (`QUARTO_TRACE_FILTERS` gives per-entry ASTs) | `resource_files`, `input_traits`: they write a results file; replay shows its content but not whether Rust reads it (a Rust-side question) |
| `list-tables`, `table_classes`, `engine_escape`: the traced AST shows what pandoc receives | `include_paths`, `project_paths`: they depend on `projectOffset()`, `QUARTO_PROJECT_DIR`, the project layout and file reads, none of which the trace records |
| `capture-reader-state`, `fixup_data_uri`: whether `quarto_pandoc_reader_opts` is fed shows in the traced `params` | Anything needing engine output (the corpus must then include R, Python or Julia fixtures) |
| `knitr-fixup`: whether `execution-engine` is set shows in the traced AST meta | Which side of a Rust and Lua interference is correct (the plan\'s open "golden semantics" question) |
| The shortcode-in-code-text edge and the "inert" verdicts, as a leave-one-out identical-output check | Any claim about WASM pandoc |

**New unknown (replay-level):** `normalize-draft` for epub. Rust `draft-alert` is excluded from the
Pandoc leg while the Lua filter is live for epub (verified by code).
