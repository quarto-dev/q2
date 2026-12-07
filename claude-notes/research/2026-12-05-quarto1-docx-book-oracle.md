---
title: 'Quarto 1 docx book: observed output (oracle for the docx book epic)'
date: 2026-12-05
description: 'What Quarto 1 actually produces for a docx book and for single docx documents, captured to settle the numbering, title block, and table of contents decisions of the docx book epic.'
---

Feeds the [DOCX book output epic](../plans/2026-12-05-docx-book-output.md). Every expected string in plans 1.1 to 3.2 comes from the runs below.

## Method

Quarto 1 dev build `99.9.9` (quarto-cli commit `356c17c1b`, 2026-12-03, bundled Pandoc 3.13), run as `package/dist/bin/quarto render --to docx`. The fixture is a book with a part, an unnumbered home page, a chapter with a second body H1, a chapter with a front-matter title and a body H1, an unnumbered chapter, and two appendix chapters. Output read by joining the `w:t` runs of each `w:p` in `word/document.xml`. The fixture and the reader script lived in a scratch directory and were not committed; the fixture is reproduced below.

```text
_quarto.yml:  project: {type: book}; book: {title: "Spike Book", author: "A. Author",
              date: "2026-01-01", chapters: [index.qmd, {part: "Part One",
              chapters: [ch1.qmd, ch2.qmd]}, ch3.qmd], appendices: [app1.qmd, app2.qmd]};
              format: {docx: default}
index.qmd:    # Preface {.unnumbered}      (refs @sec-one, @fig-a)
ch1.qmd:      # One {#sec-one}; figure fig-a; ## Sub one {#sec-sub};
              # Extra top-level {#sec-extra}; figure fig-b
ch2.qmd:      front matter title: "Two"; text refs to every label; ## Two sub {#sec-two2};
              figure fig-c; # Body H1 in titled chapter {#sec-bodyh1}; figure fig-d
ch3.qmd:      # Three unnumbered {.unnumbered}; figure fig-e; ## Sub in unnumbered
app1.qmd:     # App One {#sec-app}; figure fig-f; refs; ## App sub {#sec-appsub}
app2.qmd:     # App Two {#sec-app2}; figure fig-g; refs
```

## Observed paragraphs (paragraph style in brackets)

```text
[Title] Spike Book
[Author] A. Author
[Date] 2026-01-01
[TOCHeading] Table of contents
[-] (field instruction: TOC \o "1-3" \h \z \u)
[Heading1] Preface
[FirstParagraph] Welcome. See Chapter 1 and Figure 1.1.
[Heading1] 1. One
[BodyText] Figure 1.1: Fig A
[Heading2] 1.1 Sub one
[Heading1] 2. Extra top-level
[BodyText] Figure 2.1: Fig B
[Heading1] 3. Two
[FirstParagraph] See Figure 1.1, Figure 2.1, Figure 3.1, Chapter 1, Section 1.1, Chapter 2, Appendix A, Section 3.1.
[Heading2] 3.1 Two sub
[BodyText] Figure 3.1: Fig C
[Heading1] 4. Body H1 in titled chapter
[BodyText] Figure 4.1: Fig D
[Heading1] Three unnumbered
[BodyText] Figure 4.2: Fig E
[Heading2] Sub in unnumbered
[Heading1] Appendix A — App One
[BodyText] Figure A.1: Fig F
[FirstParagraph] See Figure A.1, Appendix A, Section A.1, Figure 1.1.
[Heading2] A.1 App sub
[Heading1] Appendix B — App Two
[BodyText] Figure B.1: Fig G
[FirstParagraph] See Figure B.1 and Appendix B.
```

## What it shows

1. **Every numbered level-1 heading is a chapter.** The body H1 `Extra top-level` is chapter 2, and `Two` becomes 3. Float counters reset at each one. This is `sections.lua` calling `indexNextChapter` for every numbered H1, with no check on file boundaries.
2. **An unnumbered chapter takes no number at any level.** `Three unnumbered` and its H2 carry none. Its figure continues the previous chapter: `Figure 4.2`, no reset, prefix 4.
3. **Appendix letters are sequential from the first appendix chapter.** `Appendix A`, `Appendix B`; floats `A.1`, `B.1`; an H2 reads `A.1`; a reference to a chapter float from an appendix reads `Figure 1.1`.
4. **Heading text shapes:** `1. One` (level 1), `1.1 Sub one` (below), `Appendix A — App One`. The part title and the `Appendices` divider produce no paragraph.
5. **Title block and table of contents are present.** `book.ts:217` defaults `toc: !isEpubOutput(format.pandoc)`, so a docx book carries Pandoc's title, author, and date paragraphs and an empty Word table-of-contents field (Word fills it on open). A user's `toc: false` and `number-sections: false` both win; with `number-sections: false` the headings are bare but the float prefixes (`Figure 2.1`) and references are unchanged.
6. **No page breaks:** zero `pageBreakBefore`, zero `w:br w:type="page"`, one `w:sectPr`.
7. **A chapter's own front matter:** its `abstract` appears as the chapter's first paragraph; its `author` and `date` do not appear.
8. **Single docx, `@sec-` references (no chapters mode):** with `number-sections` either `true` or `false`, headings read `One`/`Two` (false) or `1. One`, `1.1 Sub`, `2. Two`, `2.1 Two sub` (true), and the references read `Section 1`, `Section 1.1`, `Section 2`, `Section 2.1` in both cases.

## Not covered

Quarto 1's bundled docx reference document was not compared. Typst, PDF, EPUB, and HTML books were not run.
