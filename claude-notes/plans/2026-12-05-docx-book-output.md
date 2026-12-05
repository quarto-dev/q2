---
title: 'Epic: DOCX book output (single-file merge)'
date: 2026-12-05
description: 'Adds docx as a book output format by reusing the single-file merge that Typst and EPUB books use, with chapter-aware Rust numbering that follows Quarto 1, and absorbs the single-document docx numbering gaps.'
status: draft
---

**Plans:** [index](2026-12-05-docx-book-output-epic/index.md) (15 plans in 6 blocks). **Expected output:** [Quarto 1 oracle](../research/2026-12-05-quarto1-docx-book-oracle.md).
**Parent work:** [`2026-09-21-book-projects-epic.md`](2026-09-21-book-projects-epic.md) (done), design
[`../designs/book-projects-architecture.md`](../designs/book-projects-architecture.md).
**Reverses, for docx only:** the DOCX/PPTX scope-out in the epic (Known Limitations), design §11,
[P3](2026-09-21-book-projects-P3-typst-epub.md), and the "docx stays chapter-only" decisions in
[R7](2026-10-01-pandoc-request-R7-projects-books.md) and
[R9](2026-10-02-pandoc-request-R9-whole-book.md).

## Overview

Q2 renders a book to docx today only as a `Q-5-33` error. The epic, design §11, `project_type.rs`, and
`docs/errors/project/Q-5-33.qmd` say Quarto 1 "produced one disconnected file per chapter" for docx,
so it is "not a real book feature even upstream." That premise is wrong. In Quarto 1:

- `src/format/docx/format-docx.ts:35-39` declares `extensions: { book: { selfContainedOutput: true } }`.
  A format's *book extension* is the `extensions.book` property of its format definition: a hook that
  marks the format as a possible book output and tells the book code how to handle it. It is not a
  user-installed Quarto extension.
- `BookExtension.multiFile` is unset for docx (`book-shared.ts:44-46`, `isMultiFileBookFormat`
  at `:129-135`), so docx takes the same single-file merge as Typst, PDF, and EPUB.
- `book.ts:235-270` has no docx branch: docx gets neither `top-level-division` nor `toc: false`, and
  `book.ts:217` defaults `toc: true` for every format except EPUB, so a docx book has a table of contents.
- pptx has no book extension (`powerpointFormat()` in `src/format/formats.ts` calls `createFormat`
  with no `extensions.book`), so Quarto 1 rejects pptx books.

The Q2 single-file merge core (`project/book/single_file_render.rs::render_book_core`) is
format-agnostic. The hard part is numbering, not the merge:

- docx runs with `crossref-numbering: external` (`pandoc_filters/params.rs:355-367`), so the vendored
  Lua crossref group, including `sections.lua`, never runs. EPUB is not in that list, so EPUB's
  chapter numbers come from Lua. The EPUB precedent does not carry over.
- Rust numbering has no per-chapter counter reset (`crossref_index.rs` keeps one counter per ref
  type), docx headings are never numbered, and `@sec-` references render without their number. These
  are defects in plain single-document docx today. Native HTML has a related gap: in chapters mode it
  shows no chapter prefix.
- The merged document needs chapter, appendix, and unnumbered state, which the merge stamps on every
  heading as `quarto-book-item-*` attributes, and the Lua shim that formats docx floats and
  references needs the numbers Rust computes.

## Decisions

- **D1. Rust owns docx numbering.** docx stays `crossref-numbering: external`. The index becomes
  chapter-aware in the merged document by reading the `quarto-book-item-*` heading attributes the
  merge already stamps. Lua numbering for docx was rejected: it reverses the P4-P6 design (Lua
  overwrites Rust's `.order`, bd-fzqykm0n), lets caption and reference text disagree, and leaves two
  numbering engines.
- **D2. Match Quarto 1 elsewhere; do not exceed it.** Parts and the `Appendices` divider render as
  nothing (`book-cleanup.lua`). A docx book gets Pandoc's title block from the book's `title`,
  `author`, and `date`, and a Word table-of-contents field (`toc: true` by default, as `book.ts:217`
  sets for every format except EPUB); a user's `toc: false` wins. There are no chapter page breaks
  beyond what the reference document does. Page breaks need a modified reference document and live in
  bd-8l0xpx2j under the reference-document epic bd-kbjn3uuf. (Revised 2026-12-05: the first draft said
  "no title page, no table of contents"; the oracle shows Quarto 1 produces both.)
- **D3. Heading and appendix text comes from a Rust transform** that emits the text `sections.lua`
  produces for non-HTML output (`1. Intro`, `1.1 Sub`, `Appendix A — Title`, `A.1 Sub`).
  `number-sections` stays out of the Pandoc defaults, because Pandoc cannot produce appendix letters
  or skip parts, and Quarto 1 itself deletes it from the Pandoc defaults (`pandoc.ts:1063-1071`).
- **D4. Single-document docx numbering is absorbed:** counter reset, heading numbers, and `@sec-`
  reference text are fixed for any docx, then used by books.
- **D5. The whole-book default is the explicit request.** The hub menu and `book.downloads` offer the
  whole book for docx: a chapter page gets `Download book as Word` (an explicit `book-scope: book`)
  plus `This chapter only`, with `book-scope: chapter` as the override. A request with no scope still
  gets the chapter, as for typst and EPUB (`format_resolution.rs`), because only a full render defaults
  to the book. User docs state that docx is a whole-book format and do not narrate the reversal.
  (Revised 2026-12-05: the first draft said a plain docx request defaults to the whole book; the
  resolver does not do that for any format, and R7, R9, and existing tests pin it.)
- **D6. Browser-versus-native equality compares `word/document.xml` and the media list**, not zip
  bytes. CI installs Pandoc 3.13 on Linux and macOS for push and PR runs (the Windows install step runs only on a manual dispatch with `runners` set; `test-suite.yml:46`), pinned by the `pandoc-pin` lint.
- **D7. Each user-visible change to single-document output gets its own changelog line** in
  `hub-client/changelog.md`, the only changelog in the repository.
- **D8. pptx and odt stay out.** pptx keeps `Q-5-33`.
- **D9. The EPUB question is in scope:** was Lua numbering for EPUB deliberate? Plan 5.1 investigates
  and reports; flipping EPUB is the owner's call. Strand bd-qyia289i is subsumed by plan 5.1.
- **D10. The gate flips last.** docx is admitted to the book gate only after numbering is correct
  (block 3 follows blocks 1 and 2).
- **D11. Numbering follows Quarto 1: every numbered level-1 heading is a chapter.** It advances the
  chapter count and resets the per-type counters, whichever file it came from, so a second body H1
  becomes the next chapter and later chapters shift (oracle: `Extra top-level` is 2, `Two` is 3). The
  appendix letter is the sequential chapter count minus the first appendix chapter's count plus one.
  The stamped `quarto-book-item-number` says whether a chapter is numbered and is never used to count.
- **D12. Unnumbered rule.** Every heading, at any level, in a chapter whose stamp has no
  `quarto-book-item-number` is unnumbered, as are `part` headings and the `appendix` divider; floats in
  an unnumbered chapter continue the previous chapter's prefix and counter.
- **D13. Rust carries the numbers to the shim.** For `sec` references, `resolved_number` is composed
  without a chapter seed and with appendix letters, and the shim prints it. For floats, theorems,
  equations, and callouts, Rust carries only the chapter component (the chapter number, or the appendix
  letter) inside the `order` table, and the vendored Lua composes `chapter.styled(order)`, so the
  `fig-labels`, `labels`, and `chapters-alpha` styles that docx honors today keep working and equations
  (which reach `numberOption` without `assign_order`) get the chapter too. The Lua change is a
  `QUARTO2-PATCH` to `crossref/format.lua`. (Revised 2026-12-05: the first wording replaced the whole
  number with a Rust string, which drops label styles; new evidence from the third review.)
- **D14. The appendix wording is configurable, in docx and HTML.** Title: `crossref.appendix-title`
  (its inlines, so markup survives as in Quarto 1), else the localized `apx` language term, else
  `Appendix`. Delimiter: `crossref.appendix-delim`, else ` —`. One helper builds the prefix for docx
  headings, HTML headings, and the HTML book chapter title. Quarto 1 never localizes the heading word;
  keeping the language term preserves q2's HTML behavior.
- **D15. Native HTML displays the live chapter number.** In chapters mode the prefix comes from
  `order.section[0]` (a letter in an appendix), with the chapter seed as the fallback, so single
  documents gain a chapter prefix and a second H1 in a seeded chapter agrees with Quarto 1.
- **D16. Real-Pandoc tests hard-fail when Pandoc is missing**, as `editorial_marks_ooxml.rs` and
  `pandoc_request_books.rs` do; CI installs Pandoc on Linux and macOS (see D6).

## Known differences from Quarto 1

Decided with the owner on 2026-12-05 and 2026-12-06 and recorded so no plan treats them as defects.

- **Appendix heading letters.** One sequential letter for headings, floats, and references. Quarto 1
  repeats the letter on the heading of a second H1 in an appendix file; see plan 2.1 and
  [quarto-dev/quarto-cli#15473](https://github.com/quarto-dev/quarto-cli/issues/15473).
- **Chapter title block.** In single-file books Quarto 1 prints a chapter's `subtitle` and `abstract`
  under its heading (docx, typst, and EPUB, run 2026-12-06); q2's merge drops both
  (`merge.rs:251-271`, `add_chapter_heading`). Quarto 1's template also intends the chapter's authors,
  affiliations, and date, but drops them when the chapter uses `author:`
  ([quarto-dev/quarto-cli#15475](https://github.com/quarto-dev/quarto-cli/issues/15475)). Not
  implemented here; strand bd-ock6cyiy holds the findings and the groundwork.
- **Bibliography placement.** Quarto 1 keeps the bibliography at the user's `::: {#refs}` div. In q2's
  single-file books (EPUB and typst confirmed on 2026-12-06; docx not run) the bibliography goes after
  the final chapter, after any appendix, under an extra `References` heading; when the references
  chapter is last the entries stay in it, but the extra heading remains. The docx book ships with this; strand bd-z2anhtdb holds the repro and the fix.
- **`{.unnumbered}` in a chapter's front-matter `title`.** Not supported: docx and EPUB fail with
  `Q-3-32` and HTML drops the class. Quarto 1 numbers the chapter's subsections inconsistently
  ([quarto-dev/quarto-cli#15474](https://github.com/quarto-dev/quarto-cli/issues/15474)); strand
  bd-lpevxh2b asks what q2 should do, and this epic does not wait for the answer. Plan 2.1's
  unnumbered rule covers the body form (`# Title {.unnumbered}`).
- **Seeded multi-file HTML with `crossref.chapters: false`.** Quarto 1 shows bare per-file numbers; q2
  keeps the chapter prefix, because a chapter seed implies chapters mode (plan 1.1). Strand
  bd-wqdi1pd2.
- **Comment and tracked-change authors** in a whole-book download carry the default author
  (strand bd-jdnmy89e, below).

## Out of scope, filed separately

- bd-kbjn3uuf: generate or modify the docx reference document (epic).
  - bd-8l0xpx2j: chapter page breaks for docx books.
  - bd-4hn6ri27: apply `_brand.yml` to docx (Quarto 1 issue quarto-dev/quarto-cli#15381).
- Related strands reconciled by plan 6.2: bd-wqdi1pd2 (the HTML crossref renderer ignores
  `crossref.chapters` and the other presentation options) and bd-5aklrxgi (`number-sections` and
  `@sec-` for every format).
- bd-ock6cyiy: the chapter title block (subtitle, authors, date, abstract) in single-file books.
- bd-z2anhtdb: bibliography placement in single-file books (EPUB, typst, and docx).
- bd-lpevxh2b: whether `{.unnumbered}` in a front-matter title should unnumber the chapter.
- Documenting `appendix-title` and `appendix-delim` for users.
- bd-jdnmy89e: per-chapter attribution data, so a whole-book Word download credits each comment and tracked change to its author. A whole-book request ignores the active file's attribution today (`pandoc_request/render.rs:454`), so those marks carry the default author.

## Review record

A design review on 2026-12-05 with two read-only sub-agents and direct checks established the
Quarto 1 premise, the external-numbering list, the HTML-only `number` stamp, unnumbered docx headings,
the empty `Section ` reference in a single document, and the real-Pandoc CI setup. A second review the
same day read every plan against the code and changed the plans as follows; each point was read from
the code or a binary, and anything not run is marked in the plan that carries it.

- Plan 1.1 gained the HTML display change and the cross-chapter registry, because the reset alone would
  make single-document HTML read `Figure 1, 2, 1`.
- Plan 1.2's EPUB oracle was invalid (EPUB headings are never numbered today); its pipeline registration
  now follows `EditorialMarksOoxmlTransform`.
- Plan 1.3 no longer depends on 1.2: the cause is the shim running before `flags` sets `maxHeading`.
- Plan 2.1 gained the shim and schema work for appendix letters, the sequential counting rule, and the
  unnumbered rule; it now depends on 1.3. (The fourth review split the shim and schema work into plan 2.2.)
- Plan 3.0 is new: it retargets the tests that pin docx as unsupported, which the gate flip would turn
  red, and plan 3.1 gained the table-of-contents default (now plan 3.3).
- D2 and D5 were corrected as noted above.

A Quarto 1 run of a docx book (dev build 99.9.9, Pandoc 3.13) then replaced the remaining inferences:
see the [oracle note](../research/2026-12-05-quarto1-docx-book-oracle.md). Not compared: Quarto 1's
bundled docx reference document, and Typst, PDF, EPUB, and HTML books.

A third review on 2026-12-05 (two read-only sub-agents, with Quarto 1 re-runs of the oracle fixture and its variations) corrected the plans' test lists and touch points: plan 1.1 gained the `section[0] == 0` rule, the seed-implies-chapters rule, and two more callers; plan 1.2 gained the four pinned pipeline lists; plan 1.3 gained the four assertions it breaks and lost a wrong lint claim; plan 3.0 gained two missed tests; plan 3.1 gained a corrected mixed-format test and, with the toc layers, was split (the toc work is plan 3.3); plans 3.2 and 4.2 lost the claim that Windows CI runs the suite; plan 4.3 gained the e2e spec; plan 5.1 lost a wrong snapshot claim. Open questions that need the owner (appendix heading letters, the shape of D13, TOC heading text, chapter abstracts, bibliography placement, comment authorship, the hub's plain Word entry) were decided with the owner the same day: D13 changed as above, the TOC heading follows Quarto 1 (plan 3.3), the abstract and bibliography differences are recorded under Known differences, and the hub's plain Word entry sends `book-scope: chapter` only inside a book (plan 4.3).

A fourth review on 2026-12-06 settled the follow-ups with the owner. Appendix wording is read as inlines (D14), so no markup difference remains, and plan 1.2 also covers the HTML book chapter title, which hardcoded `Appendix` and `—` (a docx render never reaches it: `BookChapterTitleTransform` runs for the HTML render profile only). Plan 2.1 was split: the index stays in 2.1, and the shim, vendored Lua patch, schema, TypeScript, recordings, and the merged docx render test are plan 2.2, which plan 3.1 now depends on. Quarto 1 runs showed that a chapter's `subtitle` and `abstract` appear in single-file docx, typst, and EPUB, and that `author` and `date` do not, because the title-block filter reads only `authors`; the chapter title block stays out of scope (strand bd-ock6cyiy). The bibliography lands after the final chapter in EPUB and typst when an appendix follows the references chapter, which contradicts the book-projects P2 intent; the docx book ships with it and strand bd-z2anhtdb holds the fix. A front-matter `{.unnumbered}` title is not supported and the epic does not wait for strand bd-lpevxh2b. Seeded `crossref.chapters: false` stays with strand bd-wqdi1pd2. Two Quarto 1 issues were filed (#15474 and #15475) beside #15473.
