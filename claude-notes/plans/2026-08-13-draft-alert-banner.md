---
title: 'Draft pages render without Q1''s draft alert banner (bd-draft-banner-missing-hgx1gkqm)'
date: 2026-08-13
description: 'Investigates the missing Draft alert banner that Quarto 1 shows on `draft: true` pages, finding that the styles and localized term already ship, so only a small template change is needed.'
status: done  # verified 2026-12-15 against main 8a1eeafc2: render-side banner merged in PR #525 (1ce09c883, DraftAlertTransform + smoke-all fixtures); preview split to bd-3cpv7dah, revealjs to bd-4c7n9o1h
braid:
  strand: bd-draft-banner-missing-hgx1gkqm
  priority: P3
  labels: [navigation, parity]
---

**Branch:** `main` \@ `0dcd7e83` (investigated in place; no worktree created)

## Triage verdict

**Ready to design, and considerably smaller than the strand describes** — the CSS
rule, the icon font, and the localization term all already ship; the `$if(draft)$`
template plumbing was empirically verified to work with no new wiring. The only
missing piece is emitting \~1 line of HTML, plus deciding where the localized
"Draft" string gets computed.

Four claims in the strand description are wrong or incomplete; see
**Corrections to the strand** below. They shrink the work rather than growing it,
but one of them (localization) *adds* a requirement the strand never mentions.

## Issue context

A page with `draft: true` in its front matter renders in q2 with no visual
indication that it is a draft. Quarto 1 emits, as the first child of the page
header:

```html
<div id="quarto-draft-alert" class="alert alert-warning"><i class="bi bi-pencil-square"></i>Draft</div>
```

Filed 2026-08-13 by Carlos Scheidegger; re-verified the same day against HEAD
`0dcd7e83`. Fresh, not stale — the one comment on the strand is itself a
line-number re-check against current HEAD.

Real-world impact: the Posit Connect docs port has four draft pages
(`admin/llm-gateway/index.qmd`, `admin/opentelemetry/llm-gateway.qmd`,
`admin/opentelemetry/content-telemetry.qmd`, `user/content-telemetry/index.qmd`).
All four carry the banner in the Q1 site and lose it under q2, so the ported site
publishes four unmarked draft pages.

## Dependency graph

Nearly empty — one outgoing `related` edge:

- **related → `bd-w0o9`** ("\[websites\] draft-mode include/visible/exclude
  option", open, p3, itself `discovered-from` `bd-9svl`). Q1 supports
  `draft-mode: visible|unlinked|none`; q2 has none of it and always excludes
  drafts from auto sidebars. **This is a sibling, not a blocker** — see the
  `draft-mode` analysis below, which argues the banner can land independently.

No `discovered-from` parent in this skein and no incoming `blocks`. The
originating context lives in a *different* skein (the connect-docs porting
skein, strand `br-draft-banner-missing-mo42fmdn`), which is why the graph here
looks bare. The strand description carries that context inline instead, so
nothing is lost — but note there is no incoming pressure from other q2 work; the
urgency is entirely from the Connect-docs port.

## What the code looks like today

All line references re-verified at `0dcd7e83`.

### Confirmed still accurate

- `DocumentProfile.draft` — field at `crates/quarto-core/src/document_profile.rs:407`,
  read from meta at `:746`.
- Its only two consumers: `transforms/sidebar_auto.rs` (:195/:204/:213, filtering
  drafts out of auto sidebars) and `project/aliases.rs:340` (skipping alias
  redirect stubs for drafts). Nothing in the HTML chrome reads it.
- `FULL_HTML_TEMPLATE` in `crates/quarto-core/src/template.rs` — body opens at
  `:194`, navbar slot at `:195`. The string `draft` does not appear in
  `template.rs` at all.
- `transforms/title_banner.rs:39` — documents that q2's navbar emits no
  `#quarto-header` wrapper, so Q1's exact DOM position is unavailable.
- **Symptom reproduces at HEAD.** `q2 render` in the repro →
  `_site/drafty.html` has no `quarto-draft-alert`; the committed
  `_site-q1/drafty.html` has it.

### Corrections to the strand

1. **The CSS already exists and already ships.** The strand says "there is no
   `#quarto-draft-alert` rule anywhere in the sass bundle (`crates/quarto-sass`)."
   It looked in the wrong place. The rule is at
   `resources/scss/bootstrap/_bootstrap-rules.scss:2604` — with both the
   `#quarto-draft-alert` block *and* the nested `i { margin-right: 0.3em }` —
   and `_bootstrap-rules.scss` is read into the bundle at
   `crates/quarto-sass/src/bundle.rs:136`. Verified end-to-end: after `q2 render`
   on the repro, `_site/site_libs/quarto/quarto-theme-701063255f83fe84.css`
   contains the rule. **No SCSS work is needed.**

2. **Bootstrap Icons already ships**, so `<i class="bi bi-pencil-square">` will
   render. `resources/bootstrap-icons/{bootstrap-icons.css,bootstrap-icons.woff}`
   exists and lands in `_site/site_libs/bootstrap/` on render. (Note q2 is
   inconsistent here — `template.rs:490` deliberately inlines an SVG *instead of*
   the `bi` font class for the author-email envelope, while
   `quarto-navigation/src/render_html.rs:293,303` uses `<i class="bi bi-arrow-*-short">`.
   Both patterns are live; this is design question 2.)

3. **The banner text is localized in Q1, and q2 already has the term.**
   The strand never mentions localization. Q1 uses
   `format.language.draft || "Draft"` (`format-html.ts:911`). q2 already has
   `draft: "Draft"` at `resources/language/_language.yml:130`, **fully translated**
   across the `_language-*.yml` set (`Borrador` es, `Brouillon` fr, `Rascunho` pt,
   …). Hardcoding "Draft" would ship a regression against a term file that already
   has the answer — the exact mistake the appendix-headings work (`60d42f0e`,
   bd-v9zs83zj) had to go back and fix for `section-title-*`.

4. **The `$if(draft)$` plumbing already works — verified, not assumed.** The
   strand asks to "verify that" front-matter keys reach the template context.
   They do. I temporarily inserted `$if(draft)$<div id="XXPROBE-DRAFTXX"></div>$endif$`
   at the top of `<body>` in `FULL_HTML_TEMPLATE`, rebuilt, and rendered the repro:
   the probe appeared in `drafty.html` (draft: true) and **not** in `index.html`.
   The probe has been reverted; the tree is clean. Mechanism:
   `add_metadata_to_context` (`template.rs:898`) → `metadata_entry_to_template_value`
   → `TemplateValue::Bool(true)` (`:1019`). **No new plumbing is required for the
   guard.** The localized *text* is a separate matter (design question 1).

### How Q1 actually gates the banner

Worth recording because it is not what the strand implies. Q1 does *not* read
`draft` at the HTML stage. `normalize/draft.lua` reads `draft` (and a `drafts`
param) plus `draft-mode`, and emits `<meta name="quarto:status" content="...">`:

| `draft` | `draft-mode` | `quarto:status` | Result |
| --- | --- | --- | --- |
| true | `gone` | `draft-remove` | blocks emptied, **no banner** |
| true | anything else (default `loose`) | `draft` | **banner** |
| false | — | absent | no banner |

`format-html.ts:902` then keys the banner off `quarto:status == "draft"`, and
inserts it as first child of `#quarto-header` (falling back to `document.body`
when there is no header — which is precisely q2's situation).

**Implication for `bd-w0o9`:** since q2 has no `draft-mode` at all, every q2 draft
is in the "anything else" row, so "banner whenever `draft: true`" is exactly
Q1-correct today. `bd-w0o9` does not block this; when `draft-mode: gone` lands it
will need to suppress the banner, which is a one-line condition wherever the guard
ends up. Worth a note in the code so `bd-w0o9`\'s implementer finds it.

### Architectural note

Q1 does this in a **DOM postprocessor**. Per `CLAUDE.md` ("No DOM postprocessor —
port Quarto 1 DOM postprocessors as AST transforms"), q2 must not. And the banner
sits *outside* `#quarto-content`, where document AST blocks land — so an AST
transform cannot place it either. The template slot the strand suggests is the
right seam, and the probe confirms it reaches the right position:

```
<body class="nav-sidebar floating quarto-light">
<div id="XXPROBE-DRAFTXX"></div>      <-- probe landed here
<div id="quarto-content" ...>
```

This is the closest available equivalent to Q1's position (Q1: inside
`#quarto-header`, above the secondary nav).

### Precedent to follow

`toc_generate.rs:125-148` is the established shape for "localized string computed
from meta, consumed by chrome": read user override → localized term via
`LanguageTerms::from_meta(&ast.meta)` → English literal fallback (the literal
covering stage-less unit tests where `from_meta` returns `None`), then
`insert_path` the result into meta for the template. `appendix.rs:239-266`
(landed yesterday) follows the same chain. Either is a good model.

### Repro

Copied into `claude-notes/plans/draft-alert-banner-investigation/repro/`
(`_quarto.yml`, `index.qmd`, `drafty.qmd`) so it survives independently of the
external connect-docs checkout. `drafty.qmd` is `title: "Drafty"` + `draft: true`;
`_quarto.yml` is a website with `draft-mode: unlinked` (needed so Q1 renders the
page at all — q2 ignores the key). The Q1 reference output lives in the original
at `/Users/cscheid/repos/github/cscheid/q2-connect-docs/llms-info/repros/draft-banner-missing/_site-q1/`.

## Work items

Design settled 2026-08-13; implementation approved and underway. Revealjs split
out to **bd-4c7n9o1h**.

### Phase 0 — Tests (TDD: written and confirmed failing first)

- [x] Unit tests in the new `transforms/draft_alert.rs`:
  - [x] `draft: true` + HTML → localized text inserted, `quarto:status` meta appended
  - [x] no `draft` key → no-op
  - [x] `draft: false` → no-op
  - [x] localized (`lang: es`) → `Borrador`
  - [x] stage-less fallback (no `LanguageTerms`) → English `Draft`
  - [x] revealjs target → no-op (reserved for bd-4c7n9o1h)
  - [x] idempotent on re-run (no duplicate meta tag)
- [x] smoke-all fixture: draft page asserts banner present + `quarto:status`
- [x] smoke-all fixture: non-draft page asserts banner absent
- [x] smoke-all fixture: `localization/lang-es-draft-banner.qmd` asserts `Borrador`
- [x] Confirm every new test fails for the right reason before implementing

### Phase 1 — Implementation

- [x] `transforms/draft_alert.rs`: new `DraftAlertTransform` (phase `Normalization`)
- [ ] Register in `build_transform_pipeline`; confirm `test_build_transform_pipeline_phase_ordering` stays green
- [x] Template slot in `FULL_HTML_TEMPLATE`, above the navbar slot (Q1 puts the banner first inside `#quarto-header`, i.e. above the secondary nav)
- [x] `<meta name="quarto:status" content="draft">` via `append_to_rendered_header`
- [x] Comments: `bd-w0o9` (future `draft-mode: gone` suppression), `bd-4c7n9o1h` (revealjs), and why the meta tag exists with no consumer yet
- [ ] All Phase 0 tests green

### Phase 2 — End-to-end verification

- [x] `q2 render` on the committed repro; banner markup diffed against `_site-q1/drafty.html`
- [x] Confirm the shipped CSS actually applies (read back computed styles in a browser)
- [x] `q2 preview` on the repro via the full WASM rebuild chain — **trace was wrong; follow-up filed (bd-3cpv7dah)**
- [x] Record invocation + observed output in this plan

#### Results

**`q2 render` — byte-identical to Q1.**

```
$ cd claude-notes/plans/draft-alert-banner-investigation/repro
$ q2 render
Rendered 2 of 2 files to .../repro/_site
```

`_site/drafty.html` lines 15–16:

```html
<body class="nav-sidebar floating quarto-light">
<div id="quarto-draft-alert" class="alert alert-warning"><i class="bi bi-pencil-square"></i>Draft</div>
```

Character-for-character identical to the Q1 reference in
`_site-q1/drafty.html`. Also confirmed by inspection:
`<meta name="quarto:status" content="draft">` present in the draft page's
head; `_site/index.html` (the non-draft control) contains **zero**
occurrences of either `quarto-draft-alert` or `quarto:status`.

**Computed styles read back in Chrome** (served over `http.server`, since
`file://` would not exercise the real stylesheet URLs):

| property | computed | source |
| --- | --- | --- |
| `margin-top` / `margin-bottom` | `0px` / `0px` | `#quarto-draft-alert` |
| `padding` | `4.59px` (= `.3em`) | `#quarto-draft-alert` |
| `text-align` / `font-size` | `center` / `15.3px` (= `.9em`) | `#quarto-draft-alert` |
| `background-color` / `color` | `rgb(255,243,205)` / `rgb(102,77,3)` | Bootstrap `.alert-warning` |
| icon `margin-right` | `4.59px` (= `.3em`) | `#quarto-draft-alert i` |
| icon `::before` font / glyph | `bootstrap-icons` / `U+F4CA` | `.bi-pencil-square` |

`document.body.firstElementChild === el` → **true** (correct position), and
the banner spans the full viewport width at `y=0`. Screenshot inspected:
full-width pale-yellow strip, pencil icon, centered "Draft". So the
shipped-CSS claim is confirmed at the pixel level, not just by grep.

**`q2 preview` — banner ABSENT. The Phase-2 trace was wrong.**

Built through the full chain (`npm run build:wasm` →
`cargo xtask build-q2-preview-spa` → `cargo build --bin q2`), then
`q2 preview drafty.qmd --port 8877`. The preview iframe reports
`hasBanner: false` — while `statusMeta: true`.

Every step of the earlier reasoning was individually correct (the preview
*does* call `render_qmd_to_html`, *does* reach the no-custom-template arm,
`is_minimal_html` *is* false) and the conclusion was still wrong, because
**the preview never uses the resulting HTML page**. It is a React SPA that
mounts into `<div id="root">` and *reconstructs* the chrome from metadata,
slot by slot, in `ts-packages/preview-renderer/src/q2-preview/`
(`PreviewDocument.tsx`, `chromeSlots.tsx`) — whose comments cite
`template.rs` line numbers explicitly. A new slot in `FULL_HTML_TEMPLATE`
therefore reaches `q2 render` only. The `quarto:status` meta *does* appear
because `HeaderIncludesEffect` applies `rendered.includes.header`
imperatively to `document.head` — which is exactly why the partial success
was misleading.

Split to **bd-3cpv7dah** per the agreed rule. The fix looks like \~20 lines
(a `DraftAlertSlot` before `NavbarSlot`), since the transform already
publishes the localized label the slot would consume.

**Lesson worth keeping:** "same entry point, same stage, same branch" is
not evidence that two pipelines produce the same DOM. The preview's shape
contract is a separate surface, and only a real preview run tests it.

### Phase 3 — Docs & close

- [x] Check whether `docs/` documents drafts at all; add/adjust if so — **it does not; filed bd-98lngao9 rather than write a page for a half-shipped feature**
- [x] Full `cargo xtask verify` (with the WASM leg — not `--skip-hub-build`) — 14/14 green
- [x] Report snapshot churn explicitly — **zero**
- [ ] Commit, ask before pushing

#### Docs

There is no drafts page to extend. `draft: true` appears only in passing
(`docs/guides/projects/aliases.qmd:93`, plus incidental front matter in
`docs/errors/markdown/Q-2-42.qmd:75`); nothing tells a user what marking a
page a draft does. Writing that page now would document a half-shipped
feature — `draft-mode` (bd-w0o9) is the option users will actually reach
for, and a page written before it lands would need rewriting immediately.
Filed as **bd-98lngao9** with the three behaviours to cover (sidebar
exclusion, alias-stub suppression, the banner) and the note that it should
be written together with bd-w0o9.

#### Snapshot churn: zero

No `.snap` file changed. The prediction held — but not for free: the first
template edit put the `$if(...)$` and its markup on one line, which added a
stray blank line to the body of **every non-draft page** and broke two
byte-identity tests (`artifact_scoping_pipeline::single_doc_render_unchanged_under_scope_refactor`,
`attribution_baseline_snapshot::attribution_off_html_baseline`). Rewriting
the slot in the own-line directive idiom the navbar slot already uses
restored byte-identity. Those two tests are a genuinely valuable guard —
worth knowing they exist before touching the template.

#### Verification summary

- `cargo nextest run --workspace`: **11,846 passed**, 197 skipped
- `cargo xtask verify` (full, incl. WASM + hub-client): **14/14 steps green**
- New tests: 14 unit tests in `draft_alert.rs`, 4 smoke-all fixtures
  (`drafts/draft-banner.qmd`, `drafts/not-a-draft.qmd`,
  `drafts/draft-false.qmd`, `localization/lang-es-draft-banner.qmd`)

Note on the session-start failures: the 3 hub-client WASM smoke tests that
failed under `--skip-hub-build` at `0dcd7e83` were, as diagnosed, stale
artifacts from `60d42f0e` — the full verify with the WASM leg passes them.

## Proposed phases (draft — superseded by the checklist above)

- **Phase 0 — Test plan (TDD, failing first).**
  - `crates/quarto/tests/smoke-all/` fixture: `draft: true` page asserting
    `ensureHtmlElements: ["div#quarto-draft-alert.alert.alert-warning i.bi.bi-pencil-square"]`
    and `ensureFileRegexMatches` for the text.
  - Companion fixture: non-draft page asserting the banner is **absent**.
  - `smoke-all/localization/lang-es-draft-banner.qmd` asserting `Borrador`
    (mirrors `lang-es-appendix-headings.qmd` from `60d42f0e`).
  - Unit test wherever the localized-text precedence lands.
- **Phase 1 — Emit the banner.** A transform (per decision 1) that reads `draft`
  from meta, resolves the localized term via `LanguageTerms::from_meta` with the
  `toc_generate.rs` precedence chain, and `insert_path`s the result for the
  template; plus a slot at top of `<body>` in `FULL_HTML_TEMPLATE` guarded on
  `draft`, and the `<meta name="quarto:status" content="draft">` header emission
  (decision 3). Icon is `<i class="bi bi-pencil-square">` (decision 2). Comment
  pointing at `bd-w0o9` for the future `draft-mode: gone` suppression, and at the
  `llms.txt` rationale for the otherwise-unconsumed meta tag.
  - Phase-ordering note: per `.claude/rules` / the transform-pipeline contract,
    pick the phase deliberately. This transform consumes no crossref/float
    structure, so it is not forced into `Finalization`; `Normalization` is the
    natural home alongside the other metadata producers. Confirm against
    `test_build_transform_pipeline_phase_ordering`.
- **Phase 2 — End-to-end verification.** `q2 render` on the committed repro; diff
  the banner markup against `_site-q1/drafty.html`; confirm the CSS rule applies
  (read back computed styles in a browser, as `60d42f0e` did). Check `q2 preview`
  separately (design question 4).
- **Phase 3 — Docs**, if drafts are documented at all in `docs/`. Likely a
  one-liner; may be nothing.

No SCSS phase, no plumbing phase — both turned out to already exist.

## Design decisions (settled 2026-08-13 with user)

1. **Localized string is computed in a transform**, following the
   `toc_generate.rs` / `appendix.rs` precedent — not inline in `template.rs`.
   Rationale (user): "we're not being fussy about the number of transforms there
   currently, and the consistency is helpful for future refactorings."
2. **Icon uses the `bi bi-pencil-square` font class**, Q1-identical.
3. **Also emit `<meta name="quarto:status" content="draft">`.** Rationale (user):
   q2 will need `llms.txt` support soon anyway, and this is one fewer thing to go
   back and patch. Note this makes q2's structure match Q1's *mechanism*, not just
   its output — worth a comment that the meta tag is the forward-compatibility
   hook for `llms.txt` / `website-draft`, since nothing consumes it yet.
4. **Preview: expected free, verify in Phase 2** (analysis below).
5. **Revealjs: open** — see below; the answer changed once the cost was known.

### Q1's revealjs exclusion is incidental, but q2's cost is not

**Is there a stated reason in Q1?** No. The guard
`isHtmlOutput() and not isHtmlSlideOutput()` predates the banner: it arrives in
`99e47b461` ("Website Drafts - empty draft docs", Charles Teague, 2024-01-30),
whose purpose was *emptying* draft documents. Emptying a reveal deck's blocks
would produce a broken presentation — a plausible reason for the guard **there**.
The banner lands three commits later (`5b06ea3af`, "Display a draft notice for
visible drafts") and inherits the exclusion **for free**, because the banner keys
off `meta[quarto:status]`, which only the already-guarded filter emits. Nobody
appears to have decided that slides shouldn't show a draft notice. So the
inclination to be consistent is well-founded on principle.

**But in q2 revealjs is a genuinely separate path, and the cost is real:**

- **Different template.** `apply_template.rs:306` routes revealjs to
  `revealjs::render_revealjs_document` (`revealjs/assemble.rs:369`) — a
  hand-built `format!` scaffold that **bypasses doctemplate entirely**. It shares
  nothing with `FULL_HTML_TEMPLATE`, so the `$if(draft)$` slot buys nothing here.
- **Different CSS bundle, without Bootstrap.** Reveal gets
  `quarto-revealjs.scss` (`bundle.rs:369`), not `_bootstrap-rules.scss`. Neither
  `#quarto-draft-alert` **nor** `.alert.alert-warning` exists there. Correction 1
  above ("the CSS already ships") is **true for HTML only** — reveal would need
  both rules authored, and `alert-warning` is a Bootstrap component with a theme
  color, not a one-liner.
- **No natural anchor, and the tree already said so.** `assemble.rs:424-426`
  documents exactly this problem for the `before-body` include slot: *"`before-body`
  has no natural anchor in the deck scaffold — reveal.js owns everything inside
  `.reveal` — and is deferred until a concrete consumer appears."* The draft banner
  is a `before-body`-shaped element. Supporting it means solving a placement
  question the codebase has explicitly deferred, with **no Q1 reference output to
  port from** (Q1 never renders this case). That is design work, not a port.

**Recommendation:** ship HTML in this strand; file revealjs as a follow-up. The
follow-up is then the "concrete consumer" that motivates resolving the deferred
`before-body` anchor question — a cleaner framing than smuggling that decision in
here. If you'd rather do both at once, the plan grows a phase for the reveal
scaffold plus new SCSS, and Phase 2 needs a design call on where a banner sits
over a deck.

### Preview: free, pending confirmation

Traced, not assumed — but not yet end-to-end verified (that needs the feature to
exist first):

- `wasm-quarto-hub-client/src/lib.rs:1521` calls `render_qmd_to_html` — the same
  `quarto-core` entry point the CLI uses, not a preview-specific renderer.
- That runs the same pipeline, reaching `ApplyTemplateStage`. Its `_template_bundle`
  parameter is documented "currently unused" (`lib.rs:1084`), so the preview lands
  in the `None` (no-custom-template) arm at `apply_template.rs:314`.
- That arm calls `select_template(is_minimal_html(&metadata))`. `is_minimal_html`
  (`format.rs:489`) is true only for `minimal: true` or `theme: none|pandoc`, so a
  normal preview document gets `FULL_HTML_TEMPLATE` — and the banner with it.

**Caveat:** minimal-mode documents (`theme: none`/`pandoc`) will not get the
banner, in preview or render. That is correct — Bootstrap's `alert-warning` isn't
loaded there either, so the markup would be unstyled.

Confirm in Phase 2 by previewing the committed repro (remembering the WASM rebuild
chain in `CLAUDE.md` — `npm run build:wasm` → `cargo xtask build-q2-preview-spa` →
`cargo build --bin q2`, or the preview silently serves pre-change code). If it
turns out not to be free, file a follow-up strand rather than growing this one.

## Open design questions for the user

**All resolved except revealjs (question 5), which is re-opened in the decisions
section above now that the cost is known.** The original list is kept below for
the record — it documents what was asked and what the recommendations were.

1. **Where does the localized "Draft" string get computed?** Two candidates:
   - **(a) In `template.rs` where the context is built.** `add_metadata_to_context`
     (`:898`) is called from `:579` with `meta` in hand, and
     `LanguageTerms::from_meta(meta)` needs only `meta` — so the whole banner
     could be assembled right there with no new transform. Fewest moving parts.
   - **(b) A small transform inserting `draft-alert-text` (or the full rendered
     banner) into meta**, following `toc_generate.rs` / `appendix.rs`. Consistent
     with how every other localized chrome string is produced, and testable at the
     transform level, but adds a pipeline member for one string.

   I lean **(b)** for consistency with the two existing precedents, but (a) is
   genuinely simpler and the template already has everything it needs. Your call.

2. **Icon: `<i class="bi bi-pencil-square">` (Q1-identical) or an inlined SVG?**
   Both patterns exist in q2 (see correction 2). The `bi` font class is byte-identical
   to Q1 and the font ships; the inline-SVG precedent at `template.rs:490` was chosen
   deliberately for the author email. Default recommendation: **use `bi bi-pencil-square`**
   for exact Q1 parity, since this is a parity strand and the CSS rule
   (`#quarto-draft-alert i { margin-right: .3em }`) is written against an `<i>`.

3. **Should q2 also emit `<meta name="quarto:status" content="draft">`?** Q1 does,
   and it has two other consumers there (`website-llms.ts:71` excludes drafts from
   `llms.txt`; `website-draft.ts:15`). q2 has neither feature yet. Emitting the
   meta tag now is cheap and buys forward compatibility; skipping it keeps the
   change minimal. Recommendation: **skip it**, and let whoever ports `llms.txt`
   decide — but flag if you'd rather have it.

4. **Does this need to work in `q2 preview` too?** The preview path goes through
   the WASM build (`wasm-quarto-hub-client`). If it shares `FULL_HTML_TEMPLATE`,
   this is free; if the preview uses a different template, the banner would be
   missing exactly where it matters most (an author previewing a site is the
   banner's whole audience). **I did not verify this** — worth checking in Phase 2,
   and it may argue for option (a) or (b) in question 1 depending on which path
   the preview takes.

5. **Non-HTML formats?** Q1 gates on `isHtmlOutput() && !isHtmlSlideOutput()` — no
   banner in PDF, no banner in revealjs. Assume q2 matches (HTML only, not slides)
   unless you want otherwise.

## Risks / tradeoffs (draft)

- **Low risk overall.** Additive markup on a page class (`draft: true`) that today
  emits nothing distinguishing. No existing behavior changes.
- **Snapshot churn: likely zero**, since no fixture in the tree sets `draft: true`
  in an HTML-rendering context (the flag's only current consumers are sidebar
  filtering and alias stubs). Should be confirmed rather than assumed — the
  `60d42f0e` plan predicted churn and was wrong in the other direction.
- **The `bd-w0o9` seam.** Whichever site the guard lands in becomes the place
  `draft-mode: gone` must later suppress. Leave a comment naming the strand so it
  is not rediscovered from scratch.
- **Pre-flight note.** `cargo xtask verify --skip-hub-build` at `0dcd7e83` shows
  3 failing hub-client WASM smoke tests (`appendix/footnotes-heading.qmd` ×2,
  `localization/lang-es-appendix-headings.qmd`). These are the fixtures added by
  `60d42f0e` running against a **stale WASM image** — `--skip-hub-build` skips the
  rebuild. Not a regression and unrelated to this work, but it means a full
  `cargo xtask verify` (with the WASM leg) is the right gate for this strand's
  commit, not the `--skip-hub-build` shortcut.
