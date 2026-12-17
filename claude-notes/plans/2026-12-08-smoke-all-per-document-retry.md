---
title: "smoke_all: per-document retry instead of whole-test retry"
---

## Overview

`smoke_all` is one nextest test that renders every fixture in a loop. Nextest's
`retries = 2` on it (`.config/nextest.toml`) therefore reruns the whole corpus
(18-24 minutes per try since the TeX output work) when any one fixture fails. A
deterministic failure costs about 60-72 minutes instead of about 20.

This note records the flake history, the retry rule, the correctness checks, and
the patch that moves the retry into the harness. Branch
`ci/smoke-all-doc-retry`, from `main` at `febe34808`. Not pushed.

## Checklist

- [x] Mine CI history for `smoke_all` and Jupyter flakes
- [x] Write the retry-rule tests first and watch them fail
- [x] Implement `quarto_test::retry` and wire it into `smoke_all`
- [x] Evict the project cache between tries
- [x] Set `retries` for `smoke_all::smoke_all` to 0 (`.config/nextest.toml`)
- [x] Push and open the PR

## Flake history

Source: the last 400 `Test Suite` runs on `quarto-dev/q2` (2026-11-23 to
2026-12-08), 334 of them finished with success or failure. For each, the `Run test
suite` job logs were searched for nextest `TRY n`, `FLAKY`, and `FAIL` lines.

`smoke_all::smoke_all`: 24 job attempts (20 runs) had a failed first try.

| Outcome | Job attempts | Notes |
|---|---|---|
| FLAKY (passed on a retry) | 6 | all TeX fixtures, listed below |
| Failed all 3 tries | 9 | deterministic: Windows typst brand fixtures (5), `typst-citeproc` (2), `code-annote-latex` (2) |
| Run ended after the first failure | 9 | cancelled or superseded runs |

The six flakes:

| Date | Run | Fixture | Failure |
|---|---|---|---|
| 2026-12-02 | 46798416876 (macOS) | `tex/new/pdf-tagged-positions-latex` | `Q-28-6` "The TeX engine failed" (no detail in the message) |
| 2026-12-08 | 48095988461 | `tex/new/pdf-callout-order-latex` | `Q-28-11`: `tlmgr` download of `environ.tar.xz` failed |
| 2026-12-08 | 48097645273 | `tex/new/pdf-callout-order-latex` | `Q-28-11`, same |
| 2026-12-08 | 48098329636 | `tex/new/pdf-callout-order-latex` | `Q-28-11`, same |
| 2026-12-08 | 48100069986 | `tex/new/pdf-landscape-latex` | `Q-28-11`: `pdflscape.tar.xz` download failed |
| 2026-12-08 | 48102579070 | `tex/new/pdf-column-screen-latex` | `Q-28-6`: "Could not undump" |

**No Jupyter or knitr fixture flaked in `smoke_all`.** Every flake is TeX
infrastructure: a CTAN mirror failing, or a format file read mid-write. The
mirror failures are what the TeX package-cache PR (#1502) targets, and that PR
should lower their rate. This work does not depend on it.

Jupyter-named tests: 21 FLAKY events across 13 distinct tests between 2026-12-01
and 2026-12-08. Nine are `jupyter_kernel_cleanup_e2e::a_kernel_start_retried_after_a_port_conflict_leaves_no_kernel_behind`,
which exercises the port-conflict path on purpose. The rest are spread over
`engine_visibility`, `jupyter_inline_expressions`, and the goldens.

Does the daemon fix make the retries unnecessary? No. `KERNEL_CONNECT_BUDGET`
landed on 2026-11-30 (`cff771e8b`, #1426), and the Jupyter flakes continue on
every day from 2026-12-01 to 2026-12-08. The jupyter-named tests keep
`retries = 2`.

## Retry rule

The rule suggested in the brief ("retry jupyter or knitr documents") covers 0 of
the 6 observed `smoke_all` flakes, so it is not used. The implemented rule
retries a failed document once, only when a **render-stage failure** (never an
assertion failure) carries:

- `[Q-28-11]` (TeX package repository unreachable or corrupt; its catalog entry is
  about exactly this), or
- `[Q-28-6]` together with "Could not undump" (a missing or half-written format
  file).

That covers 5 of the 6 flakes. The sixth (`pdf-tagged-positions-latex`) has no
signature in its message, so it still fails the leg. Retrying every `Q-28-6`
would cover it, but a plain LaTeX compile error is the usual real bug, and a
retry would only double its cost. If a Jupyter kernel flake shows up in
`smoke_all`, adding a signature is one more branch in
`crates/quarto-test/src/retry.rs::retry_reason`.

A deterministic bug fails both tries, so the document still fails. A retry costs
seconds, not a corpus run.

## Correctness checks

- **`ProjectRenderCache`.** A `render-project: true` document is served from a
  cache that stores failures too, so a bare rerun would replay the failure. The
  patch adds `ProjectRenderCache::evict`, called between tries; it removes the
  project's outputs and re-renders on the second try. Covered by
  `evict_removes_a_cached_project_render_and_its_outputs`. Siblings already judged
  keep their verdicts; a later sibling sees the fresh render.
- **Standalone documents.** `run_format_tests` deletes the render output and the TeX
  leftovers after every try, success or failure, so the second try renders from
  scratch and cannot pass on stale output.
- **`QUARTO_TEST_FAILED_OUTPUT_DIR`.** The first try's failed output is copied to
  `<dest>/<fixture> [<format>]/` before deletion. A second failure overwrites
  those files. If the second try passes, the first try's files stay in the
  directory, which is wanted for a post-mortem of the flake. The CI step that
  uploads the directory runs on failure only, so a passed-on-retry artifact is
  uploaded only if another document fails.
- **`QUARTO_SKIP_LEDGER`.** `runner.rs` never references the ledger; only the
  `skip_ledger` helpers write it, and the harness's TeX gate does not call them. A duplicate ledger line would be
  harmless anyway, since the allowlist matches on the `gate=` token.
- **Kernel daemons.** Not exercised by the retry rule today, so not checked.
  If Jupyter signatures are added, check that a failed first try leaves no
  daemon holding the document's session.
- **Tests that did not run.** The TeX sandbox (`tex_sandbox`) is shared by
  documents; whether a half-written format file left by a failed try is rebuilt
  before the second try was not verified.

## Reporting

`smoke_all` prints, at the point of the retry:

```
  ↻ tex/new/pdf-landscape-latex.qmd: passed on retry after TeX package repository unreachable (Q-28-11)
  <the first try's failure>
```

and the summary becomes `Results: N passed, ..., 0 failed, 1 flaky (passed on
retry)`, followed by a `FLAKY <path>: <reason>` line per document. A document
that fails again is reported as a normal failure, with the `↻ ... failed again
on retry` line above it.

## Changes

- `crates/quarto-test/src/retry.rs` (new): `retry_reason`, `run_with_retry`, `Retried`, with 8 unit tests.
- `crates/quarto-test/src/runner.rs`: `ProjectRenderCache::evict`, `run_test_file_with_project_cache_retrying`, one eviction test.
- `crates/quarto/tests/integration/smoke_all.rs`: uses the retrying entry point and reports flakes.
- `.config/nextest.toml` (shared by every crate): the override for `smoke_all::smoke_all` is removed, so it has `retries = 0`. The override for jupyter-named tests is unchanged except that its filter no longer names `smoke_all`. `cargo nextest list` with the new filter matches no `smoke_all` test.

## What was run

- TDD: the three retry tests failed with the rule stubbed out (5 passed, 3 failed), then passed with it restored.
- `cargo nextest run -p quarto-test`: 201 passed.
- `cargo clippy -p quarto-test -p quarto --all-targets -- -D warnings`: clean.
- End to end: `SMOKE_FILTER=callouts/ cargo nextest run -p quarto --test integration smoke_all::smoke_all --no-capture` printed `Results: 3 passed, ... 0 failed, 0 flaky (passed on retry)`.

## What was not run

- A real transient failure through the full corpus: none could be forced, so the
  retry path in `smoke_all` itself is covered by unit tests of `run_with_retry`
  and by the eviction test, not by a live flake.
- The full `smoke_all` corpus and the workspace suite.
- The Windows cross-check
  (`cargo clippy -p quarto --all-targets --target x86_64-pc-windows-msvc`): the
  `aws-lc-sys` C build fails when cross-compiling from macOS, the caveat in
  `.claude/rules/cross-platform.md`. The new code uses no platform-specific API;
  a Windows user can run the native clippy command.
- CI-log mining covers one two-week window and the `Run test suite` jobs only.
