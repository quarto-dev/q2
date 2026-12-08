---
title: 'DOCX book output: plans'
date: 2026-12-05
description: 'The individual plans of the DOCX book output epic, by block, with their dependencies.'
status: draft
---

The plans of the [DOCX book output epic](../2026-12-05-docx-book-output.md). The epic holds the decisions and the architecture; each plan below holds its own checklist (tests first), scope, details and acceptance. The expected output of a docx book is the [Quarto 1 oracle](../../research/2026-12-05-quarto1-docx-book-oracle.md). Every dependency is a whole completed plan.

Plans 1.1, 1.2, 1.3, and 2.1 all edit `crossref_index.rs`; 1.1 also edits `crossref_render.rs`, `callout_resolve.rs`, and (with 1.3 and 2.1) `crossref_resolve.rs`: land 1.1, 1.2, and 1.3 first (in any order, one at a time), then 2.1, which also edits `crossref_resolve.rs` after 1.3, and then 2.2, which depends on 2.1 and edits `crossref_index.rs` (the producer of the `order` data), `crossref_resolve.rs`, `cross_chapter_crossref_resolve.rs`, and `quarto2-shim.lua`. Plan 2.1 also edits `crossref/section_number.rs`, and plan 1.1 also edits `lightbox.rs`; plan 1.2 also edits `config_markdown.rs`. Plans 1.2 and 2.1 both edit `crossref_render.rs` and `transforms/docx_heading_numbers.rs`: land 1.2 first (2.1 depends on it). Plans 1.3 and 2.2 edit the custom-node schema and the shim, which belong to the pandoc share tree, so each lands with a review of the pandoc recordings. Plans 3.1, 3.3, and 3.2 share `book_docx.rs`; 3.3 also edits `single_file_render.rs`, which 3.2's fixes may touch; plans 1.1, 1.2, 1.3, 3.3, and 4.3 each add a line to `hub-client/changelog.md`: land them one at a time. Plans 3.2, 3.3, and 4.2 can each edit `single_file_render.rs` (3.3 and 4.2 list it; 3.2's fixes may touch it). 3.2 and 3.3 are ordered; 4.2 is not ordered against either, so land 4.2 and the other one at a time. Plan 3.0 retargets tests in `quarto-core`, `quarto`, `quarto-preview`, and `hub-client` and can start at once; plan 3.1 then edits only positive docx cases. Plans 4.1, 4.2, and 4.3 touch disjoint source files; 4.1 and 4.2 add cases to files that 3.0 and 3.1 edit first.

## Block 1: Single-document numbering

| Plan | Title | Depends on |
|---|---|---|
| [1.1](01.1-counter-reset-per-chapter.md) | Per-chapter counter reset in chapters mode | nothing. |
| [1.2](01.2-docx-heading-numbers.md) | Heading numbers and appendix text for docx | nothing. |
| [1.3](01.3-sec-reference-text.md) | `@sec-` reference text for docx | nothing. |

## Block 2: Merged-document numbering

| Plan | Title | Depends on |
|---|---|---|
| [2.1](02.1-merged-chapter-aware-index.md) | Chapter-aware numbering index for the merged document | [1.1](01.1-counter-reset-per-chapter.md), [1.2](01.2-docx-heading-numbers.md), [1.3](01.3-sec-reference-text.md). |
| [2.2](02.2-chapter-numbers-to-shim.md) | Chapter numbers reach the Lua shim | [2.1](02.1-merged-chapter-aware-index.md). |

## Block 3: Book gate and end-to-end suite

| Plan | Title | Depends on |
|---|---|---|
| [3.0](03.0-retarget-unsupported-tests.md) | Retarget the unsupported-format tests to pptx | nothing. |
| [3.1](03.1-admit-docx-to-gate.md) | Admit docx to the book gate | [2.2](02.2-chapter-numbers-to-shim.md), [3.0](03.0-retarget-unsupported-tests.md). |
| [3.3](03.3-docx-book-toc-defaults.md) | Word table of contents defaults for docx | [3.1](03.1-admit-docx-to-gate.md). |
| [3.2](03.2-docx-book-suite.md) | docx book end-to-end suite | [3.1](03.1-admit-docx-to-gate.md), [3.3](03.3-docx-book-toc-defaults.md). |

## Block 4: Preview, downloads, and hub

| Plan | Title | Depends on |
|---|---|---|
| [4.1](04.1-native-preview-downloads.md) | Native preview and downloads for docx books | [3.1](03.1-admit-docx-to-gate.md). |
| [4.2](04.2-browser-whole-book-docx.md) | Browser whole-book docx request | [3.1](03.1-admit-docx-to-gate.md). |
| [4.3](04.3-hub-download-menu.md) | Hub download menu: docx as a book format | [4.1](04.1-native-preview-downloads.md), [4.2](04.2-browser-whole-book-docx.md). |

## Block 5: EPUB alignment

| Plan | Title | Depends on |
|---|---|---|
| [5.1](05.1-epub-numbering-external.md) | EPUB numbering: external or Lua | [3.2](03.2-docx-book-suite.md). |

## Block 6: Docs and closeout

| Plan | Title | Depends on |
|---|---|---|
| [6.1](06.1-user-docs.md) | User docs for docx books | [3.1](03.1-admit-docx-to-gate.md), [3.3](03.3-docx-book-toc-defaults.md), [4.3](04.3-hub-download-menu.md). |
| [6.2](06.2-closeout.md) | Closeout: reconcile notes, design docs, strands, and checklists | all plans. |
