---
title: 'Margin-sidebar list links are block-level (bd-hc65j94b)'
date: 2026-12-16
description: 'Ports quarto-cli#15443: the margin sidebar link rule gains `display: block`, so padded links in the TOC, repo actions and related lists no longer overlap.'
status: done
braid:
  strand: bd-hc65j94b
  priority: P3
  labels: [scss]
---

## Overview

GH issue: <https://github.com/quarto-dev/q2/issues/1615>.

Quarto 1 fixed overlapping links in the margin sidebar's lists by adding
`display: block` to the shared link rule (quarto-cli#15443, for
quarto-cli#15401). q2's copy of that rule, in
`resources/scss/bootstrap/_bootstrap-rules.scss`
(`.sidebar .toc-actions ul li a, ... .sidebar nav[role="doc-toc"] > ul li a`),
had only `line-height`, vertical padding and `color`. The padding on an inline
link doesn't take up line space, so neighbouring links overlapped.

New behaviour: the compiled rule sets `display: block`, as Quarto 1's does.

## Work items

- [x] Test: `test_compiled_css_margin_sidebar_links_are_block` in
      `crates/quarto-sass/tests/integration/compile_all_themes_test.rs`
      (failed before the fix).
- [x] Add `display: block` to the rule.
- [x] Note the port in the `bootstrap-quarto-layer` entry of
      `resources/vendored.toml`.
- [x] Re-capture the `doc_files/styles.css` hash in
      `crates/quarto-core/tests/fixtures/phase5-single-doc-baseline/expected_hashes.txt`.
