---
title: 'markdown: diagnostic for a stray closing bracket (Q-2-63)'
date: 2026-12-09
description: 'A stray closing bracket with no opening bracket reports Q-2-63 at the bracket, with an escape hint, instead of the generic parse error.'
status: done
braid:
  strand: bd-d8ch2ewl
  priority: P2
  labels: [markdown]
---

**Issue:** <https://github.com/quarto-dev/q2/issues/1549> ·
**Strand:** bd-d8ch2ewl · **Follow-up:** bd-6j5o6oqw

## Overview

A `]` that no `[` opened made the parser fail on `_close_block` in the
paragraph state (1947) or the block-start state (1). No error-table entry
matched, so the page stopped with a generic "Parse error" and no code.

Now a new error-corpus code, `Q-2-63` (Unmatched Closing Bracket), claims
those states with a `^\]` guard. It points at the `]` and suggests `\]`,
with a hint for the `\[value]` spelling from the issue. The guard keeps the
entry from answering for any other error that reaches the same state on
`_close_block`.

### Scope cut (user-confirmed)

Inside an inline container (`"a]"`, `*a]*`, and the rest), the parser fails
in the container's state on `_close_block`. An unclosed delimiter inside link
text, as in `[_doc](a)`, fails in that same state on that same token, and it
must stay `Q-2-5`. A guard only sees text after the error, so it can't tell
the two apart. `every_corpus_case_reports_its_own_code` caught the collision.
Those cases still report the container's code, such as `Q-2-11`. The docs
page explains this under "Known limitation", and bd-6j5o6oqw tracks a
left-context discriminator. The PR therefore uses "Refs #1549", not
"Closes".

## Work items

- [x] `crates/pampa/resources/error-corpus/Q-2-63.json`, with cases
  `simple`, `start-of-block` and `escaped-open-bracket`
- [x] Catalog entry in `crates/quarto-error-catalog/error_catalog.json`
- [x] Regenerate `_autogen-table.json` and the case files
- [x] Docs page `docs/errors/markdown/Q-2-63.qmd` and its sidebar entry
- [x] File bd-6j5o6oqw for the in-container cases
