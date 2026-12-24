---
title: 'Linux recapture of the replay recordings'
date: 2026-12-23
description: 'Gate 2 evidence for decision 68: the recordings captured again on Linux match the committed ones in every file the replay oracle compares.'
---

## Command

In a `rust:1-bookworm` container on Colima, over `git archive` of q2 `abefb147b`, with pandoc 3.13 from its
`linux-arm64` release tarball and `TINYTEX_DIR=/nonexistent`:

```bash
cargo xtask capture-pandoc-recordings --out-dir /out
```

Platform: Linux 6.8.0 aarch64, glibc 2.36 (Debian bookworm). The container has no Typst binary, so `q2 render`
failed after pandoc succeeded for some Typst targets. The recording is the pandoc run, which was complete.

## Result: no difference in what the oracle compares

- All 89 non-epub files under `reference/` are byte-identical to the committed ones (docx, pptx, typst, latex,
  beamer, gfm and odt).
- All 12 epub references compare equal with `quarto-output-extract compare`.

## Differences outside the oracle

The committed and the Linux recording directories are not byte-identical elsewhere:

- `capture/` docx files name the original run's temporary directory in picture descriptions, and epub files under
  `capture/` and `reference/` differ in bytes. The `manifest.json` hashes follow.
- `fs/__q2_tmp__/pandoc-input.json` of the book recordings differs in numbers under `astContext.p[*].d`
  (27 in `book-typst`, 17 in `book-latex`). Every difference is a `d` field, in the source information.
- The Linux run left `fs/__q2_doc__/_book` in the book recordings, which the committed ones do not have.

Decision 131 makes a nonzero difference in the compared files the new baseline. There is none, so plan 00 stays
closed.
