---
title: "A folder entry in project.render selects .qmd only (#1545)"
status: in-progress
---

## Overview

Quarto 2 auto-discovers `**/*.qmd` and nothing else; every other input type
needs a pattern that names it (`ee72a87b3`, superseding D1 of
`2026-08-13-ts-engine-extensions-merge-main.md`). A bare directory in
`project.render` was a loophole: the directory rule (D4 of
`2026-08-06-glob-consumer-migration.md`, #461) expanded `apps` to `apps/**`, and
gate 1 admits every engine-claimed extension. So `apps` pulled in every `.py`
(each failing with "Can't determine execution engine") and every `.ipynb`
(each rendering silently), the Quarto 1 behavior the policy removed.

D2 of `2026-08-07-md-render-support.md` ("any positive pattern opts `.md` in")
was accepted on the condition that the default is a render list a user could
have written. A folder entry broke that condition.

## Decision (Gordon, 2026-12-21)

A bare directory means `dir/**/*.qmd`. Other types need a pattern that names
them (`apps/**/*.py`, `chapters/**/*.md`) or a literal path. The guide stops
using `chapters/*` as an example; `*` semantics are unchanged. A negated bare
directory still excludes every type beneath it.

## Checklist

- [x] Failing tests: `bare_directory_entry_selects_qmd_only`,
  `bare_directory_with_only_scripts_is_diagnosed`
- [x] `GlobOptions::directory_rule_extension`, set to `Some("qmd")` for
  `RENDER`; positive entries only
- [x] Update the two tests that encoded the old behavior
- [x] Guide (`render-list.qmd`) and contract (`glob-semantics.md`)
- [x] End-to-end check with `q2 render` on the issue's repro (below)
- [x] Clippy, fmt, nextest for `quarto-core` (9758 passed)
- [ ] Optionally `nextest -p` on direct dependents (see PR summary)

## End-to-end verification

`cargo run --bin q2 -- render <repro>` on the issue's project (`render:` lists
`index.qmd` and `apps`; `apps/` holds `demo/index.qmd`, `conftest.py`,
`demo/app.py`, `nb.ipynb`, `demo/other.ipynb`). Before: `Rendered 4 of 6 files
… 2 errors, 1 warning` (both `.py` fail, both notebooks render). After:

```
Rendered 2 of 2 files to …/_site — 1 warning
```

(the warning is the unrelated Q-5-53 about `quarto-required`). The output
directory holds only `index.html` and `apps/demo/index.html`; I inspected it.
