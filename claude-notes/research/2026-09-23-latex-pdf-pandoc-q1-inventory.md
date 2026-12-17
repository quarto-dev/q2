# Research: latex & pdf as pandoc-hybrid-writer follow-ons

**Date:** 2026-09-23
**Status:** Complete (Rev 2, 2026-09-30: the tinytex-vs-Q1 comparison in Part 4 was re-verified
and rewritten; the compile-leg design now lives in
`../designs/2026-09-30-tinytex-rs-api.md`). Compiled from first-hand reads plus a delegated full-tree
inventory; every load-bearing claim the delegate reported (marker strings, recipe
predicates, the `srcbook` typo, the tectonic fall-through) was re-verified against
`external-sources/quarto-cli` (`c57d2a483`) before inclusion.
**Sibling research:** `2026-09-18-typst-epub-pandoc-q1-inventory.md` (on branch
`explore/typst-epub-followons`) — Parts 1–4 cover Pandoc's Typst/EPUB writers and Q1's
typst/epub formats; Part 5 covers Q2's binary-discovery infrastructure. This note is the
latex/pdf counterpart. All Q1 citations are against the `external-sources/quarto-cli` checkout
(v1.11.x); the epic's vendoring pin is release tag `v1.11.3`.
**Q2-side anchors** are against `main` (`c9aee7b51`) unless noted; the epic + typst/epub
implementation work lives on branches not yet merged to `main`
(`pandoc-hybrid-typst`, `pandoc-hybrid-epub`), and is cited with branch prefixes.

## The one-paragraph shape

Q1's LaTeX support is **two tiers sharing one format definition family**
(`src/format/pdf/format-pdf.ts`, 1,388 lines — `pdfFormat()`, `beamerFormat()`,
`latexFormat()` all built on `createPdfFormat()`):

- **`--to latex` (Tier 1)** — Pandoc's own `latex` writer emits `.tex` directly. The file
  extension wins over the inner `pdf` recipe (`formats.ts:101-103`, `latexFormat("LaTeX")`
  → `createFormat(displayName, "tex", …)`), so **no compile step runs**. But the format
  still carries Q1's richest `formatExtras`: KOMA-script template context, a custom
  `template.tex` + 22 partials, heading-shift logic, `pdf-standard` handling, and a
  **two-pass line-rewriting postprocessor** over the emitted `.tex`.
- **`--to pdf` (Tier 2)** — the same format definition, but the output recipe
  (`src/command/render/output.ts:58-89`) dispatches to `quartoLatexmkOutputRecipe`
  (`src/command/render/latexmk/latexmk.ts`), which writes `.tex` via Pandoc and then runs
  **`generatePdf`** (`src/command/render/latexmk/pdf.ts`, 621 lines) — a **Quarto-authored
  reimplementation of latexmk in TypeScript** (not the `latexmk` program): a multi-pass
  compile loop with log parsing for missing packages/fonts, auto-install via `tlmgr`,
  bibliography and index engine runs, and cleanup. Backed by `texlive.ts` (504 lines,
  TinyTeX/TeX Live detection and management), `parse-error.ts` (494 lines, `.log`
  diagnostics), `pkgmgr.ts`, and `latex.ts` (298 lines, `runPdfEngine`/`runBibEngine`/
  `runIndexEngine`).

The format-identifying fact for the port: **the Lua filter side is already vendored
wholesale** by the epic's P4 Task 1 (`resources/pandoc-filters/filters/`, commit
`ef0e30020` on the epic line) — including all latex-conditional Lua
(`filters/quarto-post/latex.lua` 642 lines, `filters/layout/latex.lua` 760,
`customnodes/latexenv.lua`, `latexcmd.lua`, `quarto-post/latexdiv.lua`,
`common/latex.lua`, `quarto-post/pdf-images.lua`; ~1,700 lines total). What is **not**
vendored, and is therefore the real port surface, is the TypeScript: `format-pdf.ts`\'s
extras + postprocessors, the 25-file template tree, and the whole latexmk compile layer.

## Part 1 — Format registration and the latex/pdf/beamer split

`src/format/formats.ts`:

- `case "pdf"` → `pdfFormat()` (`format-pdf.ts:63`) — `createPdfFormat("PDF")` + a book
  extension (`pdfBookExtension`, self-contained output, `keep-tex` rename hook).
- `case "beamer"` → `beamerFormat()` (`:74`) — `createPdfFormat("Beamer", false, false)`
  (no auto heading shift, no KOMA) + execute defaults (`fig-width: 10`, `fig-height: 7`,
  `echo: false`, `warning: false`) + `classoption: [notheorems]`.
- `case "latex"` → `latexFormat("LaTeX")` (`:91`) — `createFormat(displayName, "tex", …)`
  wrapping `createPdfFormat`; the `"tex"` output extension is what makes `--to latex`
  stop at `.tex`. Book extension forces `keep-tex: true` and an output dir
  (`book-latex`).
- `case "context"` → `latexFormat("ConTeXt")` — same machinery, different writer. (The
  context *recipe* is separate; `output.ts:86`.)

`createPdfFormat(displayName, autoShiftHeadings = true, koma = true)`
(`format-pdf.ts:120`) sets the shared defaults:

- `execute`: `fig-width: 5.5`, `fig-height: 3.5`, `fig-format: "pdf"`, `fig-dpi: 300`.
- `pandoc`: `pdf-engine: lualatex` (the format default; `pdfEngine()` in
  `src/config/pdf.ts:33-71` resolves flags → format default → `"pdflatex"`),
  `standalone: true`, `variables: { graphics: true, tables: true }`,
  `default-image-extension: pdf`.
- `metadata`: `block-headings: true`.

`pdfEngine` (`src/config/pdf.ts:33`) returns `{pdfEngine, pdfEngineOpts, bibEngine,
indexEngine, indexEngineOpts, tlmgrOpts}`. `isLatexPdfEngine()` (`pdf.ts:73`) =
`pdflatex | xelatex | lualatex | latexmk`. The schema's full `pdf-engine` enum
(`src/resources/schema/document-options.yml`) additionally lists `tectonic`,
`wkhtmltopdf`, `weasyprint`, `pagedjs-cli`, `prince`, `context`, `pdfroff`, `typst` —
but **`tectonic` has zero references in `src/command/render/`**: it is *not* routed
through Quarto's latexmk recipe. It falls through to the default recipe, where **Pandoc
itself compiles** (`to: pdf` + `-o out.pdf` triggers `--pdf-engine`; verified empirically
with pandoc 3.11 — see "Open questions" for the full mechanism). The HTML-engine family
(wkhtmltopdf/weasyprint/prince/pagedjs) is a different pipeline entirely (HTML → PDF
print engines), out of scope for a latex port.

## Part 2 — `formatExtras`: the richest of any format

`createPdfFormat`\'s `formatExtras` (`format-pdf.ts:147-386`) is gated on
`isLatexPdfEngine(engine)` — **a ConTeXt or HTML-engine render gets none of this**.

### KOMA-script defaulting (`:170-239`)

- If the user set a custom `template`, `template-partials`, or a `documentclass` outside
  `{srcbook, scrreprt, scrreport, scrartcl, scrarticle}`, KOMA defaulting is disabled.
- Otherwise: `documentclass: scrartcl`, `papersize: letter`, class options `DIV=11` and
  `numbers=noendperiod` (unless `lang: de`), each dropped if the user's own
  `classoption` sets the same key; and a `\KOMAoption{captions}{…}` header-include
  derived from `tbl-cap-location` / `fig-cap-location` (`tableheading`/`tablesignature`,
  `figureheading`).

### Template context (`:241-290`)

A **custom template plus 22 partials**, all under `src/resources/formats/pdf/pandoc/`
(beamer variant under `formats/beamer/pandoc/`, minus `document-metadata`):

- `template.tex` (the orchestrator; `latex.template`/`latex.common` are upstream-Pandoc
  reference copies kept alongside),
- 15 Quarto-division partials (`babel-lang`, `before-bib`, `biblio`, `biblio-config`,
  `citations`, `doc-class`, `graphics`, `after-body`, `before-body`, `pandoc`, `tables`,
  `tightlist`, `before-title`, `title`, `toc`),
- 7 Pandoc-division partials, **kept in sync with Pandoc ≥3.6.3 upstream**
  (`after-header-includes`, `common`, `document-metadata`, `font-settings`, `fonts`,
  `hypersetup`, `passoptions` — the `.latex` files).

This is the same "vendor a template tree + materialize at render time" problem the typst
follow-on solved for its 8 `.typ` files (see its plan's Rev 4 note item 4: reuse
`pandoc_filters/{mod,bundle,harness}.rs`\'s `include_dir!` + materialization pattern).

### Heading shift (`:292-311`)

`shift-heading-level-by: -1` when: no level-1 headings in the **post-engine-execution**
markdown (`hasL1Headings` — same caveat as the typst plan's Rev 3 item 4: must run on the
fully-resolved AST before the wire cut, not `DocumentProfile.outline`), `number-sections`
on, and no explicit `top-level-division`/`shift-heading-level-by` override. Beamer opts
out (`autoShiftHeadings: false`). Separately: `documentclass: scrbook` force-enables
`number-sections` (`:313-321`, quarto-cli#2369).

### `pdf-standard` (`:323-345`, `normalizePdfStandardForLatex` `:1343`)

PDF/A, PDF/UA, PDF/X conformance: normalized into a `pdfstandard` template variable map
(`standards`/`version`/`tagging`), with the applied subset recorded in metadata
(`kPdfStandardApplied`) for verapdf validation. Source precedence:
`format.render` → `format.metadata` → **`QUARTO_PDF_STANDARD` env**
(`config/constants.ts:92-99`). Supported-standards allow-list
(`kLatexSupportedStandards`, `:1288-1311`: a-1b, a-2a/b/u, a-3a/b/u, a-4/e/f, x-4…x-6p,
ua-2) with version inference (`kStandardRequiredVersion`) and tagging
(`kTaggingRequiredStandards`). (Compare the typst leg's simpler `--pdf-standard` flag
forwarding in `TypstCompileStage`.)

### Key census (consumed / produced by `formatExtras`)

Consumed: `documentclass`, `classoption`, `papersize`, `header-includes`, `lang`,
`tbl-cap-location`/`fig-cap-location`/`cap-location`, `template`, `template-partials`,
`number-sections`, `top-level-division`, `shift-heading-level-by`, `pdf-standard`,
`cite-method`, `bibliography`, `citation-location`, `reference-location`,
`code-annotations`. Produced: `documentclass`, `classoption`, `papersize`,
`header-includes`, `shift-heading-level-by`, `number-sections`, `variables.pdfstandard`,
`pdf-standard-applied`.

**Quirk to decide on at port time:** the KOMA opt-out list contains the literal `"srcbook"`
(`format-pdf.ts:180`) — a **typo for `scrbook`** that ships in Q1 today — while the
number-sections force-on check three hundred lines later uses the correct `"scrbook"`
(`:319`). Bug-compatible replication vs. fix is an explicit decision for the plan; it
changes whether `documentclass: scrbook` disables KOMA defaulting.

### Lua↔TS marker coupling (the port-relevant structure)

The `.tex` postprocessor does not work on Pandoc's raw output alone — several **vendored
Lua filters emit marker comments that the TypeScript postprocessor then rewrites**. These
pairs are a coupled unit; a port must handle both sides together:

| Lua emitter (already vendored) | Marker | TS consumer (to port) |
|---|---|---|
| `customnodes/floatreftarget.lua:424-426` | `%quarto-define-uuid:` | `guidsProcessor` (`:681-721`) |
| `quarto-post/bibliography.lua` | `%bib-loc-124C8010` (`#refs` div, cite-method ≠ citeproc) | biblatex/natbib refs-div processors (`:941`/`:960`) |
| `quarto-post/cites.lua` + `layout/cites.lua` | `{?quarto-cite:key}` | margin-citation processors (`:1004`/`:1012`/`:1102`) |
| `quarto-pre/code-annotation.lua:271,357,483` | `5CB6E08D-list-annote-N` | code-annotation processors (`:1211`/`:1262`) |
| `quarto-post/latex.lua:186-268` | `% quarto-tables-in-margin-AB1927C9` | `tableColumnMarginLineProcessor` (`:723-767`) |

So "the Lua is already vendored, done" is true only for what the Lua *renders*; the
marker protocol half of these features lives in the TS postprocessor. Replacing a pair
wholesale with AST-level rendering (emitting final LaTeX from the Lua directly) is a
possible per-pair simplification — but that means patching vendored Lua, which the epic
has deliberately minimized (only the 3-file crossref patch is carried).

## Part 3 — The `.tex` postprocessors (the largest TS-only chunk)

`pdfLatexPostProcessor` (`format-pdf.ts:387-470`) runs **two passes** of line processors
over the Pandoc-emitted `.tex` (via `processLines`, `:487`). Pass 1:

| Processor | Trigger | What it does |
|---|---|---|
| `sidecaptionLineProcessor` (`:527`) | always | side-caption environments (margin captions) |
| `calloutFloatHoldLineProcessor` (`:913`) | always | `[H]` float-hold for callouts |
| `tableColumnMarginLineProcessor` (`:723`) | always | margin-table column handling |
| `guidsProcessor` (`:681`) | always | GUID placeholder resolution |
| `bibLatexBibligraphyRefsDivProcessor` (`:941`) | `cite-method: biblatex` | bibliography placement |
| `natbibBibligraphyRefsDivProcessor` (`:960`) | `cite-method: natbib` | bibliography placement (reads `bibliography` metadata) |
| `suppressBibLatexBibliographyLineProcessor` + `bibLatexCiteLineProcessor` (`:982`/`:1004`) | `citation-location: margin` + biblatex | margin citations |
| natbib equivalents (`:993`/`:1012`) | `citation-location: margin` + natbib | margin citations |
| `indexAndSuppressPandocBibliography` + `cleanReferencesChapter` (`:1102`/`:1074`) | `citation-location: margin` + citeproc | two-pass rendered-bibliography relocation |
| `longtableBottomCaptionProcessor` (`:1026`) | `tbl-cap-location: bottom` | move longtable captions |
| `sideNoteLineProcessor` (`:1020`) | margin refs (`reference-location: margin` etc., `marginRefs` `:480`) | footnotes → sidenotes |
| `captionFootnoteLineProcessor` (`:769`) | always | footnotes inside captions |
| `codeAnnotationPostProcessor` + `codeListAnnotationPostProcessor` (`:1211`/`:1262`) | `code-annotations` not false/none | code annotation markers in `Verbatim` environments |
| `tableSidenoteProcessor` | always | sidenotes inside tables |

Pass 2: `longTableSidenoteProcessor`, plus `placePandocBibliographyEntries` (`:1142`)
when citeproc margin citations were indexed in pass 1.

These are **text-level rewrites of the `.tex` source** — they cannot be "vendored" (they
are TS, not Lua, and run *after* Pandoc, not inside it). A Q2 port must reimplement them
in Rust as a post-Pandoc stage, or make an explicit per-processor keep/drop decision.
Note the `bd-` precedent for preferring AST transforms over text rewriting where the
information is available earlier (repo rule: "no DOM postprocessor — port as AST
transforms" is the HTML analogue); some of these (e.g. float-hold for callouts,
sidenote conversion) may be expressible as AST transforms on the Q2 side before the wire
cut, but anything reacting to *Pandoc's* latex writer output (longtable caption
placement, Verbatim annotation markers) is inherently post-Pandoc text work.

## Part 4 — The compile leg (`--to pdf` only)

### Recipe dispatch

`outputRecipe()` (`src/command/render/output.ts:58-89`): `useQuartoLatexmk(format,
flags)` (`latexmk.ts:28-48`) is true when `to ∈ {beamer, pdf}`-ish (`["beamer","pdf"]`
on `format.pandoc.to`), extension is `pdf`, `latex-auto-mk` not false, and
`isLatexPdfEngine(engine)`. Then `quartoLatexmkOutputRecipe` (`latexmk.ts:50-108`) wraps
`texToPdfOutputRecipe` (`output-tex.ts:44`, shared with ConTeXt): Pandoc writes the
intermediate `.tex` (kept iff `keep-tex`, `output-tex.ts:105`), then `generate()` calls
`generatePdf(mkOptions)`.

`LatexmkOptions` (`latexmk/types.ts`): `{input, engine, autoInstall, autoMk, minRuns,
maxRuns, tinyTex, texInputDirs, outputDir, clean, quiet}`.

### `generatePdf` — a latexmk reimplementation, not latexmk

`latexmk/pdf.ts:31-…`. Despite the directory name, **Q1 never delegates the build to the
`latexmk` program** — it reimplements latexmk's algorithm in TypeScript (a
`pdf-engine: latexmk` value only selects `latexmk` as the per-pass *engine command*, run
inside Q1's own loop, not a different orchestration). The loop (`pdf.ts:31-140`):

1. `texLiveContext(mkOptions.tinyTex !== false)` + `packageManager(...)` — TinyTeX-aware
   tlmgr wrapper; `autoInstall` is force-disabled when no TeX Live (`hasTexLive()`).
2. `initialCompileLatex` — `runPdfEngine` in a retry loop: on each pass, check success
   (exit code **and** output file exists — some templates eat errors), then scan the
   `.log` with `findMissingHyphenationFiles` / `findMissingFontsAndPackages`
   (`parse-error.ts`); if `autoInstall`, `tlmgr install` the missing pieces and retry,
   else warn/fail.
3. If an index intermediate exists: recompile once more first (bookdown#1274), then
   `makeIndexIntermediates` → `runIndexEngine` (makeindex et al.).
4. `makeBibliographyIntermediates` → `runBibEngine` (`bibtex`/`biber` per cite-method;
   skipped for citeproc).
5. `recompileLatexUntilComplete` — repeat `runPdfEngine` while
   `needsRecompilation(log)` ("Rerun to get cross-references right" detection), bounded
   by `latex-min-runs` (default 1) / `latex-max-runs` (default 10).
6. `latex-clean` (default true) removes intermediates; `latex-output-dir` relocates both
   intermediates and the final PDF.

### `generatePdf`\'s origin: the R package `tinytex`, and how the two compare today

**Q1's `generatePdf` is a TypeScript port of `tinytex::latexmk()`** (R,
`rstudio/tinytex`, CRAN package `tinytex`) — not an independent design. Three inline
comments in `pdf.ts` cite specific `tinytex` commits by permalink, which makes the
lineage explicit rather than inferred. This matters for the Rust port: **the question
is not "port Q1's TS" but "which upstream is authoritative, and how do the two differ
today?"** — verified 2026-09-23 (delegated research, re-checked against the live GitHub
source) and re-verified 2026-09-30 against `external-sources/quarto-cli` (`c57d2a483`)
and `external-sources/tinytex` `main` (`7818777`) by reading the matchers and both test
suites.

**Identity.** Repo `github.com/rstudio/tinytex` (still under the `rstudio` org, not
migrated to `posit-dev`), CRAN package `tinytex`, `MIT + file LICENSE`, current version
`0.61.1`. Cloned locally and symlinked as `external-sources/tinytex` (`main` branch
fast-forwarded to `origin/main` at `7818777`, 2026-09-17 — the working tree stays on
Gordon's own feature branch; use `git -C external-sources/tinytex show main:R/latex.R`
to read the canonical file without disturbing it). `DESCRIPTION`\'s `Authors@R` (checked
against `external-sources/tinytex/DESCRIPTION`, quoted verbatim):
Yihui Xie (`aut, cre, cph` — original author, maintainer of record), Posit Software
PBC (`cph, fnd`), **Christophe Dervieux** (`ctb`), plus three smaller contributors. So:
Dervieux is a real, active contributor — by commit count on `R/latex.R` specifically,
the #2 author after Xie — but not the original author or maintainer of record. Recent
`R/latex.R` history (`github.com/rstudio/tinytex/commits/main/R/latex.R`, checked
directly) shows commits from Dervieux dated 2026-01-23, 2025-11-26, 2025-11-04, and
2024-09-02, plus one merged **2026-09-10** (`ccf2c89`, 13 days before this research;
corrected 2026-09-24 — a prior draft said "2026-09-09... 14 days," verified wrong by the
blank-slate review) — the file is under live, active maintenance by two people, not a
frozen legacy artifact.

**Independence, confirmed via `rmarkdown`\'s own history, not inference.** Cloned locally
and symlinked as `external-sources/rmarkdown`. `rmarkdown`
does not reimplement LaTeX compilation — it *used to* have its own `latexmk_emu()`
(~160 lines in `R/util.R`) and **deleted it** in favor of calling `tinytex::latexmk()`
directly: `rstudio/rmarkdown@0031859` ("remove the old code for latexmk() in rmarkdown,
and just use tinytex::latexmk()" — commit message and diff summary confirmed by direct
fetch), which also moved `tinytex` from `Suggests` to `Imports`. No independent
reimplementation was found in `bookdown` either (delegates through `rmarkdown` →
`tinytex`; not yet cloned locally — no local claim depends on it). **`tinytex` is the
single canonical implementation Quarto 1's TS port drew from — not vendored/forked code
living inside a bigger package.**

**Current `latexmk()` signature** (`external-sources/tinytex/R/latex.R` at `main`,
quoted verbatim):
```r
latexmk = function(
  file, engine = c('pdflatex', 'xelatex', 'lualatex', 'latex', 'tectonic'),
  bib_engine = NULL, engine_args = NULL, emulation = TRUE,
  min_times = 1, max_times = 10, install_packages = emulation && tlmgr_writable(),
  pdf_file = NULL, clean = TRUE
)
```
Same overall shape Q1 ported (initial run → log-parse → package-install retry →
index pass → bib pass → recompile-until-stable, bounded by `min_times`/`max_times` →
cleanup).

**Q1's cited commits do not date its last sync.** The three permalinks in `pdf.ts`
(`6c0078f2`, 2021-01-07; `b2d1bae7`, 2021-02-02; `0f200742`, 2019-02-13) are line pins
and one feature citation in comments; they show which upstream commits Q1 referred to,
not when Q1 last absorbed R changes. The code itself shows Q1 has since taken a subset of
later R fixes (table below), and it has Quarto-only additions. Neither implementation is
a superset of the other.

**Recent R changes on the compile side, and Quarto 1's status** (each checked against
`parse-error.ts`, `pdf.ts`, `texlive.ts`, and `tests/unit/latexmk/parse-error.test.ts`):

| Date | R change | In Quarto 1? |
|---|---|---|
| 2026-09-10 | `bib_engine` defaults to `NULL`, inferred from `.aux`/`.bcf` (`ccf2c89`, #19) | Not applicable: Q1 takes the engine from `cite-method` (`pdf.ts:368`: `natbib` → `bibtex`, else `biber`); q2 does the same (epic Decision 5) |
| 2026-01-23 | PDF/A error detection → installs `latex-lab` | **Present**: `No support files for \DocumentMetadata found` → `latex-lab`; `(pdf backend): cannot open file for embedding` → `colorprofiles`; `pdfx` colour profile → `colorprofiles.sty`; `latex-lab` is also in the `tlmgr search` shortcut list |
| 2025-11-26 | Font names containing spaces (#478/#479) | **Present**: `fontSearchTerm` turns whitespace into `\s*`; unit tests for "Noto Emoji" and "DejaVu Sans" |
| 2025-11-04 | Babel missing-language files from the newer error format (#476) | **Present**: `Package babel Error: Unknown option` → `<name>.ldf` (matcher compared; not separately exercised by a test) |
| 2025-03-03 | Strip `.*:`/`:.*` artifacts from detected font filenames (#465) | **Present**: `formatFontFilter` (quarto-cli#12194); test with `file:HaranoAjiMincho-Regular.otf:-kern;jfm=ujis` |
| 2024-09-02 | Newer `fontspec` "font cannot be found" format | **Present**: `\(fontspec\)\s+The font "…" cannot be` |
| 2025-02-22 | `pdf_file` defaults to the input path with a `.pdf` extension | Not applicable (R API parameter) |
| 2024-11-11 | `--no-pdf` / `--output-format=dvi` engine-arg support (DVI output, #455) | Absent (no known Quarto use case) |
| — | **`tectonic` bypasses the whole emulation/retry loop** (`system2_quiet('tectonic', …); return(check_pdf())`) | Absent from Q1's loop: Q1 never reaches it, because `useQuartoLatexmk` requires a latexmk-family engine, so tectonic falls through to Pandoc's default recipe (see Open questions) |
| 2021-05-20 | `glossaries`, `datetime2`, `polyglossia` (and babel) missing-module warnings handled after a *successful* run (`check_extra`, from the fix for #311) | Absent: Q1 handles babel hyphenation only |
| — | `needs_rerun` accepts `Please \(?re\)?run` | Partial: Q1's `Please \(re\)run` needs literal parentheses (its `[rR]erun LaTeX\.` still matches "Please rerun LaTeX.") |

**In Quarto 1 only:** luaotfload font-fallback crash detection with an actionable message
and `;-fallback` handling (quarto-cli#14558); hyphenation detection from
`Package babel Info: Hyphen rules for 'X' set to \l@nil` (with `chinese`/`chinese-hans`
skipped and `ngerman` → `hyphen-german`); PDF/UA accessibility warnings; `marginnote`
resolving rerun detection; an explicit rerun request for a missing `.aux` (#6226);
Ghostscript hints; `No pages of output` fallback; `latex-input-paths` →
`TEXINPUTS`/`BSTINPUTS`; `latexmk` as a per-pass engine command.

**A Quarto 1 defect to avoid porting.** The Windows `.bib`-strip fixup in `.aux`
(`pdf.ts:393-412`) is guarded by `!hasTexLive()`, but `hasTexLive()` is an `async`
function that is never awaited there (it is awaited correctly at `pdf.ts:53`), so the
guard is always false and the fixup never runs. R's equivalent condition
(`!tlmgr_available() && os == 'windows'`) is the one to port.

**Conclusion.** The R package on `main` is the maintained upstream and the structural
baseline for the Rust port — the compile loop, tlmgr semantics, detection, and install
behavior — and Phase 2 re-derives from `external-sources/tinytex/R/` directly. Quarto 1's
TS is not a stale copy to discard: it carries a real additional layer (list above) that
the crate adopts, and it is the reference for the Quarto-specific wiring P3 adds (config
keys, `QUARTO_FILTER_PARAMS`). The row-by-row merge decisions, including tlmgr and
install behavior, are in
[`../designs/2026-09-30-tinytex-rs-api.md`](../designs/2026-09-30-tinytex-rs-api.md) §3.

### Test suites on both sides (seeds for the port's test strategy)

Both upstreams ship tests for this code, and they are **complementary** — verified
by direct read of both suites on 2026-09-24.

**tinytex's own suite** (`external-sources/tinytex/tests/`, `testit`-based — not
testthat — in two tiers):
- `tests/test-cran/test-latex.R` — CRAN-safe, hermetic (no TeX needed): ~24
  `detect_files()` log-line→missing-file cases (including the 2025–26 additions:
  fonts with spaces, `latex-lab`, `colorprofiles.sty`), 4 `needs_rerun()` cases,
  and `font_ext()` space-escaping.
- `tests/test-ci/` (gated on the `CI` env var + `tlmgr_available()`, needs a real
  TeX Live): `test-latex.R` end-to-end `latexmk()` runs (DVI modes for all three
  engines; output-path semantics incl. `pdf_file`), `test-tlmgr.R` (`tlmgr_search`,
  `tlmgr info`, `tl_sizes`, plus full-pipeline `parse_packages()` log→*package-name*
  cases — these need the TeX Live database), `test-install.R` (`normalize_repo`).

**Q1's suite for the TS port** (`external-sources/quarto-cli/tests/`) — larger than
tinytex's own on the pure log-parsing side:
- `tests/unit/latexmk/parse-error.test.ts` (165 lines) — tests
  `findMissingFontsAndPackages` / `findLatexError` / `findMissingHyphenationFiles`.
  A **superset of tinytex's cases**: it re-imported tinytex's R examples verbatim
  (explicit comment citing `latex.R` L537-607 at a pinned commit — the lineage
  flows R→TS for tests too) and adds Q1-only ones: the `expl3-aborted.log` fixture
  (quarto#7417), single-quote message variants, the luaotfload `;-fallback` chain
  case plus its actionable-hint error message (quarto-cli#14558), LuaTeX-ja `jfm`,
  and babel-hyphenation detection (`ngerman`→`hyphen-german` mapping; chinese → no
  package exists → undefined).
- `tests/unit/latexmk/fmtutil-handler.test.ts` (45 lines) — `fmtutilFailureMessage`
  (the auto-install side's format-rebuild failure handling).
- `tests/unit/tools/tinytex.test.ts` (411 lines) — TinyTeX *installer* pure logic
  (per-platform package names, repo resolution). It seeds the tests of the crate's
  `install` feature (milestone M5, after this epic), not the latex/pdf epic's P2.
- E2E: `tests/smoke/render/render-pdf.test.ts` driving `tests/docs/latexmk/*.Rmd`
  fixtures — biblatex/natbib/citeproc bibliographies, `make-index` (+custom),
  babel, eps→pdf conversion, missing-font; `all.Rmd` is an auto-install recovery
  test (its setup *removes* fontawesome5/makeindex/sansmath/xindy and expects the
  render to reinstall them). Plus `render-pdf-standard-env.test.ts` and
  `render-pdf-svg-conversion.test.ts`.

**Net for Phase 2:** seed the crate's hermetic log-parsing tests from the **union**
of tinytex's `detect_files`/`needs_rerun`/`font_ext` cases and Q1's `parse-error.test.ts`.
The suites overlap on fonts with spaces, `colorprofiles` via `pdfx`, `tikz` libraries,
and `lua-uni-algos`. The cases only in tinytex's suite are `latex-lab`/`DocumentMetadata`,
`(pdf backend): cannot open file for embedding`, and the `needs_rerun` cases; the cases
only in Q1's suite are `expl3-aborted.log`, the single-quote variants, the luaotfload
`;-fallback` chain, LuaTeX-ja `jfm`, and babel hyphenation. The e2e `.Rmd` fixtures map
onto P3's end-to-end verification item (port to `.qmd` equivalents).

### Engine invocation detail (Q1's TS, for the config-key wiring only)

Engine runners live in `latex.ts` (`runPdfEngine` `:53`, `runIndexEngine` `:132`,
`runBibEngine` `:166`, all over `runLatexCommand` `:207`):

- Engine args: `-interaction=batchmode -halt-on-error`; engine `latexmk` additionally
  gets `-pdf` (unless the user passed a `-pdf*` variant themselves) and `-quiet`; plus
  `-output-directory=` and user `pdf-engine-opts`. **No `latexmkrc` is ever generated.**
- `latex-input-paths` becomes `TEXINPUTS`/`BSTINPUTS`, semicolon-joined with a trailing
  `;` (append-default semantics); the TinyTeX bin dir is prepended to `PATH`.
- On ENOENT: if no TeX at all, the error tells the user to `quarto install tinytex`; if
  auto-install is on, the *command's* package is located via `tlmgr search`
  (texindy→xindy mapping) and installed, then retried once.
- Bib engine mapping: `cite-method: natbib` → `bibtex`, otherwise `biber`
  (`pdf.ts:368`); biber runs on `<stem>.bcf`, bibtex on `<stem>.aux` (with a Windows
  non-TeXLive `\bibdata` `.bib`-strip fixup, `:393-412`); `.blg` parse + auto-install
  retry on "open style file" failures.
- **`cite-method` is also written verbatim into the Pandoc defaults file** — Pandoc 3.11
  itself accepts `cite-method: natbib` and switches to `\citep` (verified empirically).
  So the value flows on *both* paths: Pandoc's own cite handling and Q1's bib-engine
  selection. `bibEngine()` (`config/pdf.ts:20-30`) resolves CLI `--natbib`/`--biblatex`
  flags first; `citeMethod()` (`filters.ts:806-844`): explicit `citeproc: true` wins
  (error if a bib engine is also set), no bibliography → null, else engine or citeproc.
- `cite-method` and `pdf-engine` are also injected into `QUARTO_FILTER_PARAMS`
  (`filters.ts:653-654`) and read in Lua via `quarto.doc.cite_method()` /
  `quarto.doc.pdf_engine()` (`datadir/init.lua:966-975`) — two more keys for Q2's
  P4 params builder.
- Cleanup extension list (`pdf.ts:590-621`): log idx aux bcf blg bbl fls out lof lot
  toc nav snm vrb ilg ind xwm brf run.xml missfont.log.
- Windows: tlmgr/fmtutil routed through `safeWindowsExec` (temp `.bat` via `cmd /c`) to
  dodge `runscript.tlu` 8.3-path issues (`texlive.ts:424-504`) — the cross-platform rule
  applies to the Q2 port too.
- `quarto-latexmk.ts` is a standalone cliffy CLI (exe name literally `"tinitex"`) that
  is **not wired into the quarto CLI** — vestigial dev entry point; ignore for the port.

### TeX distribution management

`texlive.ts` (504 lines) + `src/tools/impl/tinytex.ts` + `tinytex-info.ts`. **Q1 does
not bundle TeX binaries.** Resolution per command (`texLiveCmd`, `texlive.ts:377-390`):
if `preferTinyTex && hasTinyTex` → `<tinytexBinDir>/<cmd>`; else bare command on PATH.
`hasTinyTex()` probes `<installDir>/bin/<arch-os>/tlmgr` (`tinytex-info.ts:14-24`), with
install dirs `%APPDATA%/TinyTeX` (Windows), `~/.TinyTeX` (Linux), `~/Library/TinyTeX`
(macOS) and bin subdirs `bin/windows`, `bin/<arch>-linux`, `bin/universal-darwin`.
`latex-tinytex: false` opts out of preferring TinyTeX. `quarto install tinytex`
(`tools/impl/tinytex.ts`) downloads the **latest, unpinned** GitHub release of
`rstudio/tinytex-releases`, unpacks, reconfigures fonts, selects a CTAN repository
(env `QUARTO_TINYTEX_REPOSITORY` / `CTAN_REPO` → `tlnet.yihui.org` probe →
`mirror.ctan.org`), optionally `tlmgr path add`s into `QUARTO_TEXLIVE_BINPATH`.
`tlmgr` package queries/installs (`latex-tlmgr-opts`) include verify-via-`tlmgr info`,
retry-with-`update --self --all` + `fmtutil-sys --all`, and an "older than remote
repository" error special case. Q2 currently has **no** TeX distribution management at
all (`q2 install` is an unimplemented stub). Decided: the latex/pdf epic uses discovery
only, like the typst leg (`PATH`, per-tool `QUARTO_*` overrides, and the platform-standard
TinyTeX directories, probed by the crate); the crate's API includes an `install` module for
a later milestone (see the design note's §3.2 and §5), tracked by strand `bd-6s1fi9c7`.

### Template staging mechanism (how the 25-file tree reaches Pandoc)

`src/command/render/template.ts:95-148`: the template + all partials are **copied into a
temp staging dir** (as `template.patched` etc.) and Pandoc resolves `$partial()$` calls
relative to the template's directory — so the staged files **override Pandoc's built-in
partials by name**. `latex.template` (148 lines) and `latex.common` (263) in the resource
dir are *reference copies* of Pandoc's `default.latex`/`common.latex` refreshed by
`package/src/common/update-pandoc.ts:221-231` at Pandoc-bump time — not used by renders;
`common.latex` is the one Pandoc-division partial Q1 actually tweaks. The 7
Pandoc-division partials therefore carry a **pandoc-version coupling** to the epic's
pinned pandoc floor (3.10 per P4) that the vendoring/lint bookkeeping needs to record.
For Q2 this maps onto the typst follow-on's embed-and-materialize pattern (its Rev 4
note item 4) — plus this override-by-name staging step, which typst didn't need
(Pandoc's typst template has no partial mechanism).

`template-partials` user metadata resolves at `template.ts:31-93`;
`applyTemplatePatches` (`:170-214`) currently only patches math for HTML — nothing
latex-specific.

### Config surface (authoritative: `src/resources/schema/document-latexmk.yml`)

`latex-auto-mk` (true), `latex-auto-install` (true), `latex-min-runs` (1),
`latex-max-runs` (10), `latex-clean` (true), `latex-makeindex` (`makeindex`),
`latex-makeindex-opts`, `latex-tlmgr-opts`, `latex-output-dir`, `latex-tinytex` (bool),
`latex-input-paths`. Plus the shared `pdf-engine` / `pdf-engine-opt[s]`,
`pdf-standard` (document-pdfa.yml), `cite-method` (`citeproc` default, `natbib`,
`biblatex`), `keep-tex`, and the KOMA/documentclass metadata family.

## Part 5 — Q2-side seams (what exists today)

Against `main` (`c9aee7b51`):

- `FormatIdentifier` (`crates/quarto-core/src/format.rs:23-…`) has **no `Latex`
  variant** (unlike `Typst`/`Epub`, which pre-existed). `Pdf` exists with
  `output_extension: "pdf"`. The CLI gate at `crates/quarto/src/commands/render.rs:680-684`
  rejects everything non-native.
- `BinaryDependencies` (`crates/quarto-core/src/render.rs:122-141`) has `pandoc`,
  `typst`, `dart_sass`, `esbuild`, `git` — **no** latexmk/pdflatex/tlmgr discovery.
- The typst implementation branch (`pandoc-hybrid-typst`) is the direct template:
  `TypstCompileStage` (`crates/quarto-core/src/stage/stages/typst_compile.rs`, ~600
  lines) runs after `PandocWriteStage`, native-only subprocess, unconditional version
  floor check, error-catalog diagnostics. A `LatexCompileStage` would follow this shape
  but is substantially bigger (multi-pass loop, log parsing, package install, bib/index
  engines vs. typst's single-shot compile).
- The same branch has `crates/quarto-core/src/pandoc_formats/latex.rs` — a **documented
  stub only** (no `Latex` variant, by design; records the scope-out). **Its Q1 citation
  is stale**: it points at `src/format/latex/format-latex.ts`, but `latexFormat` actually
  lives in `src/format/pdf/format-pdf.ts:91` (verified 2026-09-23; there is no
  `src/format/latex/` directory).
- The epic's P7 plan explicitly scopes latex as "stub only" and `--to pdf` as out of
  scope (`2026-08-20-pandoc-hybrid-epic.md` Prioritization; corrected 2026-09-17: the
  latexmk Tier-2 compile belongs to `--to pdf`, not `--to latex`).

## Part 6 — Miscellaneous latex-adjacent facts

- **`pdf-engine` has two different defaults**: `lualatex` at the format level
  (`format-pdf.ts:136`) but `pdflatex` at the engine-resolution fallback
  (`config/pdf.ts:39`). The format default wins for `format: pdf`/`latex`, but any path
  that bypasses the format (or overrides `pdf-engine` away) lands on pdflatex.
- **There is no `latexoptions` key.** Hyperref tuning is entirely Pandoc template
  variables (`hyperrefoptions`, `colorlinks`, `linkcolor`/`citecolor`/`urlcolor`/
  `filecolor`/`toccolor`, `urlstyle`, `links-as-notes`, `boxlinks`) handled inside the
  `passoptions.latex`/`hypersetup.latex` partials — nothing to port in TS/Rust; they
  ride along with the vendored template tree.
- **Raw LaTeX passthrough**: raw `tex`/`latex` blocks pass through Pandoc's latex writer
  natively; the only Quarto-added *editing* of raw LaTeX is in the vendored Lua
  (`render_latex_fixups`\' captionless-longtable → `longtable*`,
  `common/tables.lua:130`, `crossref/tables.lua:38`) — no TS-side raw handling.
- **Supporting-file cleanup** (`src/command/render/cleanup.ts:27-110`): figure format
  for latex output is derived from the output extension; `supporting/`figures/mediabag
  dirs removed unless `keep-md`/`keep-tex`/`keep-typ`; debug mode forces all three
  (`config/metadata.ts:129-134`). Compare Q2's existing cleanup semantics before
  assuming parity is free.
- **Books/manuscript hooks** (all out of scope — no book-project support in Q2):
  `pdfBookExtension` renames `index.tex` → `texSafeFilename(output).tex` under
  `keep-tex`; latex books force `keep-tex` + a `book-latex` output dir
  (`format-pdf.ts:91-118`, `365-384`); manuscript builds a `.tex` output bundle
  (`manuscript.ts:647-649`). `texSafeFilename` (`src/core/tex.ts:10-12`) scrubs
  TeX-hostile filename characters — note the *latexmk recipe itself* also tex-safes the
  intermediate stem (`output-tex.ts:59-67`), which IS in scope for single-document
  renders.
- **Journals extensions** (jasa etc.) layer `documentclass`/partials on top of all of
  this — the format-extension surface (`bd-mamqirfz` territory) intersecting the latex
  tail; not this plan's problem but worth a compatibility note once extension formats
  land.

## Appendix

The delegated full-tree inventory this note distills (per-partial template descriptions,
the complete config-key/constant/consumer table, and the engine-arg minutiae) is
committed alongside as `2026-09-23-latex-q1-inventory-appendix.md`.

## Open questions / to-verify

- **`pdf-engine: tectonic` mechanism — resolved 2026-09-23 (verified two ways, including
  empirically against pandoc 3.11).** The pdf format's
  `format.pandoc.to` is literally `"pdf"`; `useQuartoLatexmk` requires a latexmk-family
  engine (`isLatexPdfEngine`), so with `tectonic` the recipe dispatch falls through to
  `output.ts`\'s **default recipe**: Pandoc writes the final output itself
  (`pandoc … -o out.pdf --pdf-engine=tectonic` — Pandoc's own latex→PDF driver, and
  tectonic self-manages multi-pass + package fetching). The quarto-latexmk recipe exists
  precisely for the engines that *don't* self-manage. `texToPdfOutputRecipe`
  (`output-tex.ts:154`) is where `to: "pdf"` is rewritten to the `"latex"` writer for the
  intermediate `.tex` on the latexmk path.
- **Q1 drives Pandoc via a generated defaults YAML file** (`quarto-defaults-*.yml`,
  `src/command/render/defaults.ts:107-123`) into which `format.pandoc` (`to`,
  `pdf-engine`, `cite-method`, `template`, `variables`, …) is dumped verbatim; and the
  CLI `--to` value becomes `format.pandoc.to` verbatim (`formats.ts:298-299`). The
  compile-vs-no-compile axis is `render["output-ext"]` (set by
  `createFormat(displayName, ext, …)`, `formats-shared.ts:85-99`): `pdf`/`beamer` →
  `"pdf"`, `latex` → `"tex"`. Verify at plan time how Q2's P4 harness (`harness.rs`)
  passes the equivalent — argv vs. defaults file — since the recipe-selection logic Q2
  needs keys off both `to` and output extension.
- **Resolved (Gordon's decisions, 2026-09-23 and 2026-09-30):** Phase 2 is a **faithful
  port**, re-derived from live `rstudio/tinytex` `R/latex.R` and merged with the
  Quarto-only layers (not a straight port of Q1's TS, and not a tectonic-only shortcut).
  It lands in its **own crate with no `quarto-core` dependency**, named `tinytex-rs`, in
  its **own repository, `posit-dev/tinytex-rs`** — reusable outside q2, matching tinytex's
  own role as a standalone package other tools (rmarkdown) depend on rather than embed.
  See the epic's Decision 1 and the design note.
- beamer: shares everything above (`createPdfFormat` with KOMA off, own parallel
  resource tree at `src/resources/formats/beamer/pandoc/`, same compile leg
  (`to ∈ {beamer, pdf}`), same postprocessor; Lua `isLatexOutput()` includes beamer).
  In scope for the same plan or a sibling? (Recommendation: same plan, late phase —
  it's the same machinery with different resources and defaults.)
- `quarto-latexmk` standalone CLI / `quarto-latexmk-metadata.ts` — **resolved: dead
  code**, a vestigial dev entry point not wired into the quarto CLI. Nothing to port.
- PDF *preview* (`src/resources/formats/pdf/pdfjs/`, `src/core/pdfjs.ts`) is viewer
  plumbing for `quarto preview`, unrelated to generation. q2's PDF preview is tracked
  separately (`bd-x8ft1hvi`); out of scope here.
- verapdf validation of produced PDFs against applied `pdf-standard`s
  (`output-tex.ts:91-101`, `src/core/verapdf.ts:139-276`) — Java-based, runs only when
  standards were applied. Recommendation: defer to a follow-on; record as an explicit
  scope-out with a strand if the plan adopts that.
