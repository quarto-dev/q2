---
title: 'html: heading anchor links have no icon (bd-l1bar4ad)'
date: 2026-11-30
description: 'The AnchorJS init passed an empty icon because the invisible U+E9CB glyph in the Q1 template was lost in the port; it now passes the glyph as a JS escape.'
status: implemented
braid:
  strand: bd-l1bar4ad
---

Strand: bd-l1bar4ad. Issue: <https://github.com/quarto-dev/q2/issues/1419>.

## Overview

**Current behaviour.** `INIT_SCRIPT` in
`crates/quarto-core/src/transforms/anchor_sections.rs` initialises AnchorJS
with `icon: ''`. AnchorJS draws `content: attr(data-anchorjs-icon)`, which is
empty, so the hover link next to each heading is invisible.

**Cause.** Q1's `quarto-html-after-body.ejs` (line 75) reads
`anchors === true ? '…' : anchors`, where the quotes hold U+E9CB, a
private-use character that renders as nothing in editors and terminals. The
port copied what looked like an empty string.

**New behaviour.** The init passes `icon: '\ue9cb'` (a JS escape, so the value
stays visible in the source). The browser sees the same one-character string
Q1 emits. AnchorJS compares `icon` against U+E9CB and, on a match, sets
`font: 1em/1 anchorjs-icons`, so its built-in link glyph is drawn, as in Q1.
A comment on `INIT_SCRIPT` explains the hidden character.

## Work items

- [x] Unit test `init_uses_anchorjs_link_glyph` (fails before the fix).
- [x] Fix `INIT_SCRIPT` and document the hidden character.
- [x] Update golden outputs: the attribution-off insta snapshot, and the
      `doc.html` hash in `phase5-single-doc-baseline/expected_hashes.txt`
      (verified that the icon line is the only delta).
