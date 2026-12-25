---
title: 'Gate 5 inputs'
description: 'The q2 and shared-repo commits that plan 09 verifies with the WASM leg.'
---

## End state of plan 08c

| Name | Value |
|---|---|
| q2 `git rev-parse HEAD` | `d9514c9e9a0a6ca86fd082e990d8e522f3cea258` |
| Shared repo tip (`main`) | `5f414e9c00c81d60885de06829fe76470ee33cf1` |
| `git rev-parse HEAD:resources/pandoc-resources` | `e51b4ab65ef6f8dcb449051c01ee7770b04a6bb9` |

## Gate 5 run (plan 9)

| Name | Value |
|---|---|
| q2 `git rev-parse HEAD` | `b0ba41be3f2745babf2fa365e1996dfc9d221d54` |
| Shared repo tip (`main`) | `7815b4dcbab7b22e3b30bd2c63ca456390162304` |
| `git rev-parse HEAD:resources/pandoc-resources` | `dd245753c1297780400ac53f5d78f76d7eb18079` |
| `git rev-parse '<tip>^{tree}'` in the shared repo | `dd245753c1297780400ac53f5d78f76d7eb18079` |

- **Carry gone.** `git -C ~/src/quarto-pandoc-resources diff main q2-carry` prints nothing.
- **Format.** `cargo fmt --all -- --check` passed (step 2 of `verify`).
- **Verify, with the WASM leg.** `cargo xtask verify --skip-rust-tests` at `b0ba41be3`: "All verification steps passed".
  The Rust tests ran in the full `cargo xtask verify` at `d8fe14cf8`: 22635 passed, 202 skipped. The only change
  between the two commits is `ts-packages/typst-host/src/parity.test.ts`. The end-to-end browser legs (`--e2e`) did not run.
- **Notices.** `python3 -m unittest discover -s scripts/tests` in the shared repo at the tip: 144 tests, OK.
- **Line endings.** `git ls-files --eol` lists no CRLF or mixed file in the shared repo or under `resources/pandoc-resources`.
- **Documents left behind.** The planning-reference grep over `CONTRACT.md`, `RELEASING.md` and `README.md` in the
  shared repo prints nothing. Over the lines q2 adds since `868062175` in `crates/**/*.rs`, `crates/**/*.lua`,
  `resources/pandoc-resources` and `dev-docs`, the only hits are six in the frozen fixtures under
  `recordings/share/266a70096c3b7ca1/`. Editing them would change the recording ids.

### Three tests that were stale

The first `verify` runs stopped on three tests that the branch had made stale. No product code changed.

| Test | Cause | Fix |
|---|---|---|
| `smoke-all/tex/new/footnotes-latex.qmd` | The v1.12.4 templates no longer load `footnotehyper`, because pandoc 3.13 writes a table note as a mark and a later text | Assert the mark and the text. A PDF render showed body, inline, header-cell and body-cell notes |
| `pandocLoader.wasm.test.ts`, render with no profile | Without the carried patch, the default filter list has no shim | Expect equal bytes only for a document with no q2 nodes, and different bytes for q2's callouts |
| `typst-host` `parity.test.ts`, fixture list | The grown corpus added twelve typst recordings | Compare all eighteen; each matches native typst 0.14.2 |

## Checks of the test specification

The comparison of the Gate 2 `headSha`, the Gate 4 re-run commit and the shared repo's `git rev-parse HEAD` printed
`MATCH` (all `7815b4dc`). In a throwaway clone with one added empty commit, the same comparison printed `MISMATCH`.
