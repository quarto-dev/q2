---
title: 'Keep the Reveal.js deck when template-partials is set'
date: 2026-12-28
description: 'A revealjs document that lists `template-partials` renders as a deck and warns that the partials are not applied.'
status: done
braid:
  strand: bd-p7q28nbd
---

## Overview

Issue: <https://github.com/quarto-dev/q2/issues/1717>

`ApplyTemplateStage` (`crates/quarto-core/src/stage/stages/apply_template.rs`)
tested for `template-partials` before it tested for Reveal.js. Any listed
partial therefore selected the built-in HTML page template, and the deck was
lost without a warning.

New behaviour: a `revealjs` document without a custom `template:` always gets
the deck scaffold. If it lists `template-partials`, one Q-10-8 warning names
them. The partials are not read. A custom `template:` still replaces the
scaffold and can call the listed partials, so it doesn't warn.

The code is in the template subsystem rather than beside Q-16-18, because
partials can come from front matter or `_quarto.yml` and not only from an
extension.

Applying the partials to the deck and issue #1713 are out of scope.

## Work items

- [x] Tests in `crates/quarto-core/tests/integration/revealjs_format.rs`
- [x] Reveal.js arm before the partials arm, and the warning
- [x] Q-10-8 catalog entry, docs page, sidebar entry
- [x] Render the issue's example with `q2`
