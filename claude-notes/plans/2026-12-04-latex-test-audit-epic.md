---
title: 'Epic: LaTeX test audit'
date: 2026-12-04
description: 'Evaluate how well q2 tests its LaTeX output, close the gaps with ported and new smoke tests (including PDF-level ones), confirm them on Quarto 1, run them on q2, and write fix plans.'
status: done  # all plans done on latex-test-audit; the fix plans are in 2026-12-05-latex-fix-plans-overview.md
---

## Overview

q2 gained LaTeX output on `feature/tex-output` (`latex`, `pdf`, `beamer`; the TeX epic of 2026-09-23). How good are its tests? This epic lists the Quarto 1 features implemented for LaTeX (a DeepWiki outline of 2026-03-02), finds the q2 tests for each, judges whether each test exercises and measures its feature, ports or writes tests for the gaps (including tests on the produced PDF, with the harness's text, position and metadata predicates), confirms the new tests on Quarto 1, runs them on the q2 build, and turns the failures into fix plans. It makes no fixes and opens no braid strands.

It runs on its own tree, `latex-test-audit`, cut from `feature/tex-output`, because Gordon expects to land LaTeX improvements before the FFRM epic (the feature-by-format chart) is complete. FFRM later ingests the results (its plan 5.6). The audit material lives in `claude-notes/research/2026-12-04-latex-test-audit/`: the report (`report.md`), the data (run results, review verdicts, briefs, prompts) and the scripts that reproduce them.

## What Gordon asked for, and where it is planned

| Ask | Plan |
|---|---|
| See which features have q2 tests and whether they exercise and measure properly | [1.4](2026-12-04-latex-test-audit-epic/01.4-latex-test-audit.md) (done); checked by [3.1](2026-12-04-latex-test-audit-epic/03.1-verify-audit-verdicts.md) |
| Port Quarto 1 smoke-all tests for untested features | [3.3](2026-12-04-latex-test-audit-epic/03.3-port-q1-gap-tests.md) |
| Write new smoke-all tests where none exist (all untested and weak features) | [3.4](2026-12-04-latex-test-audit-epic/03.4-new-smoke-tests.md) |
| Test what is better tested on the produced PDF, with the PDF text and position predicates | [3.7](2026-12-04-latex-test-audit-epic/03.7-pdf-level-tests.md) |
| Confirm on Quarto 1, then run on q2 | [3.5](2026-12-04-latex-test-audit-epic/03.5-confirm-and-run.md) |
| Fix plans, not fixes, no strands | [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) |
| A reproducible audit report | [1.4](2026-12-04-latex-test-audit-epic/01.4-latex-test-audit.md) (done) |

## Checklist

- [x] [1.4](2026-12-04-latex-test-audit-epic/01.4-latex-test-audit.md) LaTeX test audit (reproducible)
- [x] [3.1](2026-12-04-latex-test-audit-epic/03.1-verify-audit-verdicts.md) Verify the audit verdicts
- [x] [3.2](2026-12-04-latex-test-audit-epic/03.2-split-bundled-expect-fail-documents.md) Split bundled expected-failure documents
- [x] [3.3](2026-12-04-latex-test-audit-epic/03.3-port-q1-gap-tests.md) Port Quarto 1 tests for the gaps
- [x] [3.4](2026-12-04-latex-test-audit-epic/03.4-new-smoke-tests.md) New smoke tests for untested features
- [x] [3.5](2026-12-04-latex-test-audit-epic/03.5-confirm-and-run.md) Confirm on Quarto 1 and run on q2
- [x] [3.6](2026-12-04-latex-test-audit-epic/03.6-fix-plans.md) Fix plans for the defects the tests expose
- [x] [3.7](2026-12-04-latex-test-audit-epic/03.7-pdf-level-tests.md) PDF-level tests for features judged on the produced PDF
- [x] [3.8](2026-12-04-latex-test-audit-epic/03.8-book-projects.md) Book projects with a TeX-family format (expected failures; bd-lpqbea8c)

## Decisions so far

- **Own tree.** Branch `latex-test-audit` cut from `feature/tex-output`; tests added here carry `expect-fail` tags until the fixes land.
- **All features in the first round.** Every untested and weak feature, not a subset (Gordon, 2026-12-04).
- **PDF predicates.** Use the existing smoke-all PDF predicates (`ensurePdfRegexMatches`, `ensurePdfTextPositions`, `ensurePdfMetadata`) for features better judged on the produced PDF; `.tex` regexes stay for the rest (Gordon, 2026-12-04; Andrew's rule: measure the output, not the generated source).
- **Models.** Sonnet for the review agents.
- **No fixes, no strands, no push.** This epic writes plans only; Gordon pushes.

## State at the start of this epic (2026-12-04)

- Tier run on `feature/tex-output` at `9e7e711c7`, TinyTeX (TeX Live 2026 as measured later): 97 documents, 56 pass, 36 expected failures, 5 skipped, 0 unexpected failures (about 194 seconds once built).
- Coverage of 51 features: 3 strong, 22 adequate, 17 weak, 9 none. The nine with no test: theorems, `fig-align`, caption footnotes, wide columns, panel tabsets, Brand YAML for LaTeX, ANSI colors, executable cell output, `fig-pos` and `fig-env`.
- Seven tracked files under `crates/quarto-core/tests/fixtures/tex/` showed as modified in workspace-3 after the test run (a one-byte CRLF difference; the files are marked `eol=lf`). They are not part of any commit here.

## Questions answered (Gordon, 2026-12-04)

1. **Quarto 1 reference:** the `v1.11.6` quarto-cli checkout. Record the version with every result.
2. **Where the new tests land:** no pull requests. Work stays on the local integration branch `latex-test-audit`, merged from `plan/latex-audit-<id>` branches with `git merge --no-ff`.
3. **TeX distribution:** TinyTeX. Gordon recalled it as 2027; measured on this machine it is TeX Live 2026 (pdfTeX 1.40.29, tlmgr revision 80687, 2026-10-18). The 2025 recorded in the audit data and the first plan results was copied from the earlier survey, not measured; the plan 1.4 run is presumed to have used this install (same machine) but that is not verified, so treat its engine as unconfirmed; the 3.2 run and later were measured as 2026. Record `tlmgr --version` with every run.

## Details

The plans are in [2026-12-04-latex-test-audit-epic/](2026-12-04-latex-test-audit-epic/index.md).
