---
title: "Scope-based diagnostic suppression (GH #1436)"
---

Strand: bd-i72u0l3v. Issue: <https://github.com/quarto-dev/q2/issues/1436>.

## Overview

`diagnostics:` silences a warning only if the warning passes one of two
application points: `finish_pipeline_result` (a document's merged policy)
or `finish_project_diagnostics` (the project policy, applied to
`project_diagnostics` only). A warning appended to a document's
diagnostics *after* its pipeline returns passes neither. `Q-5-6` does
exactly that (`enqueue_resource_copies`, called from
`render_to_file.rs` and `pass2_renderer.rs`), so it cannot be silenced
from anywhere.

Measured on 0.48.0 with the issue's repro:

| Configuration                              | Q-2-49 | Q-5-6 | Q-12-13 |
|--------------------------------------------|--------|-------|---------|
| A. no `diagnostics:`                       | 1      | 2     | 1       |
| B. all three off in `_quarto.yml`          | 0      | 2     | 0       |
| C. Q-5-6 / Q-12-13 off in front matter     | 1      | 2     | 1       |

### The rule

A warning is silenced when **any** of these scopes turns its code off:

1. the **project** (`_quarto.yml`, profiles included), always;
2. the **document being rendered** when the warning was collected, if
   there is one (project, then the `_metadata.yml` chain, then the
   document's front matter);
3. the **file the warning's location points into**, if it resolves to a
   file in the project (project, then the `_metadata.yml` chain of that
   file's directory, then the file's own front matter when it is a
   document).

Scope 3 is the algorithm from the issue comment. Scopes 1 and 2 are the
fallback that makes every coded warning suppressible: many warnings carry
no location (a scan of the warning construction sites found up to 117 of
about 250 without a location call, and five more with a
`By::unknown()` placeholder, `Q-12-13` among them). The rule is a strict
superset of today's behaviour, so nothing that is silenced today
reappears.

Priority, from the discussion on 2026-12-01: first make every warning
suppressible; fine control over *which* scope silences it is second
order. Over-suppression is the lesser problem.

### Where it is applied

At the end-of-render seam, `finish_project_diagnostics`, which every
project render passes exactly once (`ProjectPipeline::run` and
`run_with_book_support`). It walks the same five sources as
`promote_warnings_to_errors`: `outputs`, `pass1_failures`,
`pass2_failures`, `pass1_diagnostics` and `project_diagnostics`. The
in-pipeline application in `finish_pipeline_result` stays: it serves
callers that run a pipeline without the orchestrator (the WASM
single-document render, `get-config`, Pass 1).

Scope policies are computed from the metadata layers
(`collect_metadata_layers`), reduced to the `diagnostics` key and merged
with `MergedConfig`, lazily and cached per file. Nothing is read unless a
coded warning survives the project policy.

## Checklist

### Phase 1: tests first

- [x] CLI test: the issue's repro, configuration B. `Q-5-6` off in
      `_quarto.yml` leaves no `Q-5-6`.
- [x] CLI test: configuration C. `Q-5-6` off in the front matter of the
      document that references the missing image silences the located
      `Q-5-6`.
- [x] CLI test: `Q-5-6` off in a `_metadata.yml` silences a `Q-5-6`
      located in an included file in that directory, though the
      including document is elsewhere (scope 3).
- [x] CLI test: the including document's front matter still silences a
      `Q-2-49` located in the included file (scope 2, no regression).
- [x] CLI tests: an unrelated `_metadata.yml` does not silence; a lone
      document's front matter silences; the project policy silences a
      config diagnostic (`Q-5-11`).
- [x] Unit tests for the resolver's file lookup (`location_file`,
      `is_document`). The scope rule itself is covered by the CLI tests.
- [x] Run them and record the failures: six of the eight CLI tests
      failed before the change; the two controls passed.

### Phase 2: implementation

- [x] `ScopedPolicies` resolver in `diagnostic_policy.rs`.
- [x] `OutputDiagnostics::diagnostic_scope` so the seam can reach each
      output's input path, diagnostics and source context.
- [x] `finish_project_diagnostics` applies the rule to all five sources.
- [x] The config-diagnostic print path in `q2 render` and `q2 preview`
      (`config_diagnostics`, `Q-5-11`, `Q-5-18`) honours the project
      policy.

### Phase 3: verification and docs

- [x] End-to-end run of the issue's repro through `q2 render`; output
      inspected.
- [x] `docs/guides/publishing/index.qmd`: describe the scopes.
- [x] Module docs in `diagnostic_policy.rs`.
- [x] `cargo xtask verify --skip-rust-tests` (the workspace tests ran separately).

## End-to-end verification (2026-12-01)

`q2 render` on the issue's repro, warning codes counted from stderr and
the output inspected:

| Configuration                              | Q-2-49 | Q-5-6 | Q-12-13 |
|--------------------------------------------|--------|-------|---------|
| A. no `diagnostics:`                       | 1      | 2     | 1       |
| B. all three off in `_quarto.yml`          | 0      | 0     | 0       |
| C. Q-5-6 / Q-12-13 off in front matter     | 1      | 0     | 1       |

`Q-12-13` survives in C because it is a project-scoped diagnostic with a
placeholder location: no document's scope reaches it (see below).

A document that includes `sub/_part.qmd`, with `Q-5-6: off` in
`sub/_metadata.yml`: the `Q-5-6` located in `sub/_part.qmd` is gone.
`pre_render:` typo with `Q-5-11: off` in `_quarto.yml`: no warning.

`cargo nextest run --workspace`: 20814 passed. The Windows cross-check
(`cargo clippy -p quarto-core --target x86_64-pc-windows-msvc`) could not
run from macOS: `aws-lc-sys` compiles C for the target. The change uses no
platform-specific API.

## Out of scope, tracked separately

- Warnings with no code cannot be keyed by any policy (bd-m2w7a).
- `Q-12-13` and the listing feed warnings carry a placeholder location,
  so only the project scope and the listing page's scope reach them.
  Giving them a real location is a per-diagnostic fix.
- The unlocated `Q-5-6` raised while building a listing (GH #1434).
- A policy nested under a format (`format: html: diagnostics:`) is seen
  by the in-pipeline application only.
