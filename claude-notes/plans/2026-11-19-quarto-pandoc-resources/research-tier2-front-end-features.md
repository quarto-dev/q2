---
title: 'Research stub: Tier-2 front-end features and where they could live'
date: 2026-11-19
description: 'Explains what "Tier 2" means in the filter-pruning work, lists the candidate features the survey found, and records the options and questions without choosing a destination for any filter.'
status: draft  # Stub for an independent review session. No per-filter decisions are made here.
---

**Epic:** [`../2026-11-19-quarto-pandoc-resources.md`](../2026-11-19-quarto-pandoc-resources.md)
**Source data:** [`../../research/2026-10-05-q1-lua-filter-survey.md`](../../research/2026-10-05-q1-lua-filter-survey.md)
(unverified model output; see [the spot-check note](research-survey-spot-check.md))

The user wants to understand this area before deciding anything about individual filters. This
note explains the vocabulary and the data; it deliberately stops short of recommendations per
filter.

## Vocabulary

q2 renders non-HTML formats in a hybrid way: Rust does the front-end work, then hands an AST to
pandoc, where Quarto 1's Lua filters run before pandoc's writer. The hybrid design
([`pandoc-hybrid-architecture.md`](../../designs/pandoc-hybrid-architecture.md)) sorts q2's Rust
transforms into four buckets:

- **B1** the format-neutral core (shortcodes, conditional content, metadata and author and date
  normalization, callout/theorem/proof/float/equation sugar, crossref index and resolve,
  panel-tabset sugar, the front half of footnotes);
- **B2** family scaffolding (HTML and reveal only);
- **B3** shared services (resource collection, link rewriting, appendix structure);
- **B4** format presentation, which is what the Lua tail does for non-HTML formats.

The survey labelled each of Q1's 92 filter-list entries with a layer:

- `F`: a format-agnostic front-end feature, which would belong in B1-B3 and so in Rust;
- `B`: format-specific rendering (B4);
- `I`: infrastructure or state other filters read;
- `M`: mixed.

and a verdict: `KEEP-B`, `KEEP-I`, `EXCL-1` (obviously excludable: Rust does it, or it is inert for
every non-HTML format q2 supports), `EXCL-2` (arguably excludable), `SPLIT`, or `UNSURE`.

**Tier 1** is the `EXCL-1` set. **Tier 2** is the `EXCL-2` set: front-end work that only the Lua
filters implement today, plus filters where the Lua interferes with what Rust already did. The
user's **Clean Cut Scenario** was the hope that Q1's pipeline splits cleanly in the middle, with
all format-agnostic features first (and implemented in q2) and format-specific work after. The
survey's answer: the tail (entries 60-92) is clean back-end work; the front half is not, because
about eight format-agnostic features are Lua-only and about a third of the pre group is back-end.

## The principle and why it is not simple

The user's principle (2026-10-05): a format-agnostic Q1 feature that q2 lacks should be *excluded*
from q2's assembly, because q2 needs to implement it. The tension: excluding such a filter today
regresses q2's non-HTML output until the feature exists elsewhere. So "should q2 eventually own
this" and "should q2's assembly drop it now" are different questions, and the answer to the second
depends on the first being implemented. Where interference exists (Lua redoes what Rust did and
produces a wrong or doubled result), dropping the filter fixes a bug and there is no regression.

## Candidates the survey listed (unverified)

Front-end work with no Rust equivalent, per the survey: code-annotation marker stripping and the
ordered-list-to-definition-list conversion; `tbl-cap` on engine cells; `tbl-colwidths`; `fig-alt`;
line numbers; `engine_escape`; `strip-notes-from-hidden`; `list-tables`; raw-HTML table to Table;
citation and license metadata; `forward_cell_subcaps`; `code_filename`; `layout-panels` and
`columns-preprocess`; the annotation-lift half of `fold-code`. The note's text says excluding any
of them regresses q2 output until the Rust port exists.

Entries the survey called inert in Tier 1 (about 18 in the pre group, plus tail entries) mostly
depend on gate parameters q2 never sets. Four tail entries would switch on silently if Rust ever
set their parameters, so the survey advised excluding them from the list instead of relying on the
gate. Dead Lua: the `contents` and `brand` shortcodes are dropped by Rust (diagnostic Q-16-3)
before Lua sees them.

## Options per feature (a menu, not a decision)

1. Keep running the Q1 Lua in pandoc (status quo; keep in q2's assembly).
2. Implement in Rust as a q2 transform (the B1-B3 direction in the hybrid design).
3. Host a q2-owned Lua version in pampa before the handoff, for the plain-pandoc ones (see the
   [pampa runtime gap stub](research-pampa-lua-runtime-gap.md)); this forks from Q1's file.
4. Drop it deliberately (feature not supported in q2).

## Questions for the review session

- For each candidate, which of the four options, and who owns the follow-up (it may be a separate
  feature plan outside this epic)?
- How should "excluded-pending" entries be represented in q2's assembly and its tests so that
  nothing regresses silently while undecided?
- Which candidates are actually still Lua-only and live? The survey is model output; each row needs
  a spot-check against the Lua source and a corpus run before any decision rests on it.
- How does the decision interact with the [subfloat gap](research-subfloat-numbering-gap.md)?

## Review findings (2026-11-20)

A read-only reviewer checked each feature against the Lua source and the Rust crates, and ran q2 on
small fixtures. Evidence is marked: verified means read or run; inferred means deduced from the
shape Rust hands to Lua. No keep or drop decision is made here.

| Feature | Who does it today | What Q1 needs | If dropped from q2\'s assembly |
|---|---|---|---|
| Code annotations and OL to DL (`pre-code-annotations`, `-meta`) | Lua only (verified: the fixture yields `x = 1`, `y = 2` and a "Line 1/Line 2" `DefinitionList`; the Rust reader output keeps `# <1>` and the `OrderedList`) | `flags.has_code_annotations` (`main.lua:372,378`); the `-meta` pass depends on the first pass | Literal `# <1>` comments stay and the list stays a list |
| `tbl-cap` on engine cells (`pre-table-captions`) | Lua. Rust has `crossref/codeblock_shorthand.rs` for source blocks only; the presenter passes `tbl-cap` as a cell attribute | `flags.has_table_captions` (`main.lua:363`) | Captions and labels on executed-cell tables are not attached (inferred) |
| `tbl-colwidths` | Lua (`quarto-pre/resolvescopedelements.lua:5-9` calls `modules/tablecolwidths.lua`; the standalone filter is commented out at `main.lua:420`) | `flags.has_tables` | Column widths ignored (inferred) |
| `fig-alt` | **Rust now** (`image-alt-normalize`, `pipeline.rs:2617`, respells alt as `fig-alt`). Late Lua consumers still read it (`quarto-post/typst.lua`, `docx.lua`, `html.lua`) | none | The survey\'s "none" is stale. Dropping a late consumer loses alt text in typst, docx and epub (inferred) |
| Line numbers | Lua (`quarto-pre/line-numbers.lua`, inside `pre-combined-figures-theorems-etc`); Rust feeds `code-line-numbers` for typst only (`typst_params.rs:65-69,113-115`) | The bundle; a param for typst | The `number-lines` class is never added (inferred) |
| `engine_escape` | Neither in intent. **Lua is active and undoes pampa\'s decision** (below) | none (inside the pre bundle) | Doubled-brace text stays literal, matching Q-2-50 |
| `strip-notes-from-hidden` | Lua only (Rust side inferred, no `.hidden` footnote handling found) | `flags.has_notes` | A `Note` stays inside `.hidden` Divs (inferred) |
| list-tables | **Rust** (resolved below) | none | No change for qmd input (verified) |
| Raw HTML table to `Table` | Lua only (verified by fixture) | none; the entry is not flag-gated and sets `flags.has_tables` (`astpipeline.lua:165`) | Engine-produced raw HTML tables stay `RawBlock` |
| Citation and license metadata | Lua (`normalize/normalize.lua:38-42`); Rust has no normalization (`transforms/appendix.rs:161` builds an HTML license section only) | `quarto_global_state.active_filters.normalization` (Rust sets true, `params.rs:252`) | Typst and JATS templates lose the normalized keys (inferred) |
| `forward_cell_subcaps` | Lua; the presenter\'s status is open | none | Unknown; needs a `fig-subcap` cell through the Pandoc leg |
| `code_filename` | Lua; Rust `code_block_generate.rs` also reads `filename` | none | The `DecoratedCodeBlock` wrapper goes away; only latex, html and markdown renderers use the filename (`customnodes/decoratedcodeblock.lua:59-170`) |
| `layout-panels`, `columns-preprocess` | Lua (inferred); Rust has `html-columns`, excluded from Pandoc (`pipeline.rs:3176`) | none | Not tested |

**list-tables conflict: resolved for qmd input; the audit was right.** `crates/pampa/src/pandoc/desugar.rs:19-20`
(and `:72-86`) turns a `Div` with class `list-table` into a `Table` at parse time (malformed ones warn
Q-2-35). `git log -S` shows the handling since December 2025, before the survey. A `{.list-table
header-rows="1"}` fixture gives `blocks[0].t == "Table"` from `pampa -t json`, and a `Table` from
`q2 render --to native` (verified). The survey\'s grep covered `crates/` but missed `crates/pampa`.
The Lua filter still matters for a `list-table` Div that reaches the Pandoc leg without passing the
reader; `desugar.rs:28-44` lists Rust\'s entry paths (lmd cell results, `pandoc.read` JSON, import)
and nothing else was found (inferred).

**`engine_escape` interaction (verified with a fixture through `q2 render --to native`).** The
reader deliberately does not unescape doubled-brace engine syntax (`postprocess.rs:1031` and
`:1228`; Q-2-50, "displayed exactly as written"). The Lua `engine_escape` then undoes that in two
places: a fenced block nested inside a markdown display block changes from the doubled-brace opener
to the single-brace form, and inline code changes the same way. A top-level fenced block is left
alone, because Rust adds the `code-with-copy` class and the Lua class test requires a single
class. `pampa` alone keeps all three forms literal. This is an active divergence, not an inert
filter, and the survey and audit both missed it.

**Interactions to carry:** `fig-alt` and the cell-option rows now have a Rust producer (the
presenter, `image-alt-normalize`) with the Lua still consuming; the subfloat gap is tracked in the
[subfloat note](research-subfloat-numbering-gap.md).
