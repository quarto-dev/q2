---
title: 'Navbar search after the nav links (bd-dvatif67)'
date: 2026-12-16
description: 'Port of quarto-cli#14754: emit the navbar search box after the collapse and the tools, so keyboard focus reaches the nav links first.'
status: done
braid:
  strand: bd-dvatif67
  priority: P2
  labels: [navigation]
---

## Overview

GH issue: <https://github.com/quarto-dev/q2/issues/1601>.

Current behaviour: with a collapsing navbar, `navbar_to_html` in
`crates/quarto-navigation/src/render_html.rs` emits `#quarto-search` before
the `.navbar-toggler`, so Tab reaches the search box before the nav links.
That mirrored Quarto 1's `nav-before-body.ejs` before quarto-cli#14754.

New behaviour: the search box always follows the closing `#navbarCollapse`
div (which holds `.quarto-navbar-tools`), still outside the collapse. The
order of the navbar's children is then toggler, collapse, tools, search, as
in Quarto 1 after the fix.

## Work items

- [x] Flip the unit test `navbar_search_emits_box_before_toggler_when_collapsing`
      so it asserts the box follows the collapse and the tools (fails first).
- [x] Drop the early emission; emit the box after the collapse in all cases.
- [x] `cargo nextest run -p quarto-navigation`, clippy (host and Windows),
      `cargo xtask lint`, strict render of this note.
- [x] End-to-end render of the issue's reproduction site.
