---
title: 'Warn when a file claim names no processor (`Q-16-10`, #576)'
date: 2026-12-22
description: 'Extends `Q-16-10` to engine extensions that claim a file type without naming a processor, so Quarto must start the engine in Pass-1 to convert the file.'
status: done
---

## Overview

[Issue #576](https://github.com/quarto-dev/q2/issues/576) asked that execution
engines never start in Pass-1. The expectation is now narrower: a TypeScript
engine can still start in Pass-1, but Quarto always warns, and a static
declaration usually avoids it.

An extension that declares `claims-files` without `processor:` is the silent
case. It tells Quarto which files it owns, but not how to convert them, so Quarto
starts the engine to call `markdownForFile`. No diagnostic says so when all four
static-claim keys are present. This plan adds a variant of `Q-16-10` that asks
the author to upgrade.

## Design

- The check lives in `engine_contribution_static_claims_warning`
  (`crates/quarto-core/src/extension/types.rs`).
- It fires when any `claims-files` entry has no `processor:`, and names those
  extensions. `claims-files: []` doesn't warn, and neither does an entry for a
  natively owned extension (`.md`, `.qmd`, `.markdown`): Quarto refuses that
  claim without starting the engine (`Q-2-51`).
- An extension with missing keys and processor-less claims gets one warning that
  reports both.
- Like the existing warning, it isn't gated on the project containing a matching
  file.
- The docs explain a processor's two jobs, claiming a file and converting it, in
  one section. The hint gets no separate caveat.
- The PR closes #576, and the follow-up comment records the changed expectation.
- The hint names the built-in processors (`percent`, `spin`, `ipynb`). If none
  fits, it asks the author to consider contributing one to Quarto.

Accepted consequence: an engine with a custom format warns on every render, and
fails `q2 render --strict`, until Quarto has a processor for that format.

## Preview warnings

Live `q2 preview` collects the engine registry's warnings and never shows them.
It already has two places for warnings: the terminal at startup, and a list per
page that the preview app shows in its overlay (`DiagnosticSink`). Decided:

- At startup, print the registry's warnings next to the configuration warnings.
- After preview runs, or tries to run, a page's engines, add the registry's
  warnings to that page's list, without duplicates when the page runs again.

`Q-16-10` then appears in the browser on each such page. Hub execute has the same
gap and gets a braid strand, not a change here.

Code locations, all in `crates/quarto-preview/src/`:

- `lib.rs`, `run_boot_pre_render_scripts`: prints the configuration warnings and
  applies the project's `diagnostics:` policy. Check that single-file preview
  reaches it.
- `capture_driver.rs`, `record_one`, and `re_execute.rs`, `run_engine_stage`:
  each discovers its own project, and so has its own registry.
- `diagnostics.rs`: the sink. `capture_driver.rs` also has a clear-and-re-emit
  step that keeps a warning from stacking.

## Docs section (draft)

For `docs/errors/extension/Q-16-10.qmd`, with the YAML example after the table.
It also gets linked from `docs/guides/projects/render-list.qmd`, whose "hard
error" line about unknown processors needs correcting.

> ## Name a processor
>
> A `claims-files` entry without a processor claims every file that has its
> extension, and Quarto starts your engine to convert each one. A processor takes
> over both of these jobs:
>
> - **Claiming:** Quarto reads the file and claims it only if it passes the
>   processor's check.
> - **Conversion:** Quarto converts the file to Quarto Markdown itself, without
>   calling your engine's `claimsFile` or `markdownForFile` functions.
>
> | Processor | Claims a file that contains | Converts |
> |---|---|---|
> | `percent` | A `%% [markdown]` or `%% [raw]` marker after the comment character | Cells that `%%` markers separate, with code in the `language` you name |
> | `spin` | A `#'` YAML header | `#'` lines to prose, and other code to R cells |
> | `ipynb` | Notebook JSON with a `cells` array | Notebook cells |
>
> A file that fails the check isn't claimed, even though its extension matches.
> If no other engine claims it, the render fails with `Can't determine execution
> engine`.
>
> Name a processor if its check accepts your files and its conversion gives the
> result you want. If none does, omit `processor:`. Your engine keeps working,
> and the warning remains. Consider contributing a processor to Quarto.

## Checklist

### Tests first

- [x] Unit tests for the warning matrix: processor-less claim, mixed claims,
  every claim with a processor, empty `claims-files`, missing keys combined with
  a processor-less claim
- [x] CLI test in `crates/quarto/tests/integration/engine_diagnostics_cli.rs`:
  the warning appears for a fully declared extension with no processor
- [x] Run both and confirm that the processor-less cases fail (the
  all-processors and `claims-files: []` cases are guards that pass already)

### Implementation

- [x] Extend the check and word the variant
- [x] Update tests and fixtures that the new warning reaches, if any (see
  [Review findings](#review-findings)): none needed
- [x] Update the `Q-16-10` entry in `error_catalog.json`
- [x] Update `docs/errors/extension/Q-16-10.qmd`: add the variant, show
  `processor:` in the example, and invite processor contributions

### Preview

- [x] Failing tests: the registry's warnings reach the terminal at startup and the
  page's diagnostic list, once each
- [x] Print the warnings at startup
- [x] Add them to the page list after an engine run or a failed one
- [x] File the hub execute strand (`bd-dpsyyxoo`)

### Verification

- [x] `cargo clippy` and `cargo nextest run` for `quarto-core`, `quarto`, and
  `quarto-error-catalog`
- [x] Render a fixture project with the built `q2` and read the warning
- [x] Run live `q2 preview` and read the warning in the terminal and the browser
- [x] `cargo clippy` and `cargo nextest run` for `quarto-preview`
- [x] Render the changed docs page and this plan with `--strict`

### After the PR is up

- [ ] Update the [follow-up comment](#follow-up-comment-for-576) and post it on
  #576, after approval

## Verification record

Run on 2026-12-23 with the `q2` built from this branch.

Gates: `cargo nextest run` passed 11,006 tests for `quarto-core`, `quarto`, and
`quarto-error-catalog`, and 1,596 tests for `quarto-preview` and `quarto` after
the preview change. `cargo clippy -- -D warnings`, `cargo fmt --check`, and
`cargo xtask lint` were clean. The new tests don't assert on paths, and no
platform-specific code changed, so there was no Windows cross-check.

The fixture is a default project with a copy of `echo-engine`, built with
`q2 call build-ts-extension`, and an `index.qmd` with one `{echo}` cell.
`q2 render index.qmd` printed:

```text
Warning [Q-16-10]: engine extension `echo-engine` claims files without a processor
so Quarto must start it as a subprocess to convert each file it claims.
✖ no `processor:` on `claims-files` in .../_extensions/echo-engine/_extension.yml: `.echo`
ℹ name a built-in processor (`percent`, `spin`, or `ipynb`) on each entry. If none fits, consider contributing one to Quarto.

Rendered 1 of 1 files to ... — 1 warning
```

With `--strict`, the same render failed with `1 error`. With a `percent`
processor on the entry, `q2 render index.qmd --strict` passed with no warning.

`q2 preview . --no-browser --port 4976` printed the same warning once at startup.
`GET /api/preview/diagnostics?page=index.qmd` returned one `Q-16-10`, and still
one after `POST /api/preview/re-execute`. In a headless Chromium (Playwright), the
page showed `ECHO_EXECUTED`, and its warning panel showed:

```text
SERVER-SIDE DIAGNOSTICS
[Q-16-10] engine extension `echo-engine` claims files without a processor - so Quarto must start it as a subprocess to convert each file it claims.
```

The panel shows only the title and the problem of a server-side diagnostic, so
the manifest path and the hint appear only in the terminal.

`q2 render --strict` on the two changed docs pages wrote both with no warning from
either. It ended with errors about llms companions for pages outside the subset
(`errors/markdown/Q-2-66`, `Q-2-67`).

## Review findings

- Loading: every TypeScript engine reaches the registry through an extension, so
  the registry-build check sees all of them. A `path:` entry under `engines:` in
  `_quarto.yml` is skipped (`engine_entry_name`), and a claim table there affects
  only languages. The only load triggers are `claims_language`, `claims_file`,
  `valid_extensions`, `markdown_for_file`, `intermediate_files`, and `execute`.
  Post-load validation runs inside `ensure_loaded` and starts nothing.
- Fixtures: `echo-engine` is the only committed extension with a processor-less
  claim. No test that loads it expects an empty registry diagnostic list or runs
  `--strict`. The julia engine names a processor, the marimo fixtures declare
  `claims-files: []`, and no smoke-all or `docs/` extension contributes an engine.
- The CLI test needs neither Node nor a built bundle: the warning is raised at
  registry build, which only checks that the `.js` file exists. A stub file and a
  Markdown-only document are enough.
- An unknown processor name, or `percent` without `language`, drops the whole
  extension with a `Q-16-1` warning. `docs/guides/projects/render-list.qmd` still
  calls it a hard error.
- Live `q2 preview` starts a dynamic engine and shows neither `Q-16-10` nor
  `Q-16-12`; `q2 preview --static` shows both. Only the render pipeline drains the
  registry's diagnostics.
- A processor replaces the engine's `claimsFile` answer with its own content
  check. `percent` needs a `[markdown]` or `[raw]` cell marker, and `spin` needs a
  `#'` YAML header. A file that fails the check isn't claimed.
- With the built `q2`, the percent example renders in Pass-1 without starting
  `node`; the same extension without `processor:` starts it.

## Decision: engines without static claims

An engine with no `claims-files` is also asked about files it doesn't own, so it
starts in Pass-1 for another engine's script. Its behavior stays as it is:
`Q-16-10` already warns about it.

## Follow-up comment for #576

Once the PR is up, update this draft to match what the PR does, and then post it
on the issue. The last paragraph describes the change as planned, so it needs
rewording at that point.

````markdown
**Updated expectation: a TypeScript engine can run in Pass-1, but Quarto warns about it**

This issue asks that no TypeScript engine start in Pass-1. We're relaxing that goal. An engine that works through its Quarto 1 methods keeps working, even though it has to start a subprocess to answer in Pass-1. Quarto warns about that cost with `Q-16-10`, and you can usually remove it by configuring your extension statically.

To avoid the Pass-1 startup, declare all of the following in `_extension.yml`: `name`, `claims`, `file-extensions`, and `claims-files`. If your engine claims a file type, also name the processor that converts it:

```yaml
claims-files:
  - extension: .jl
    processor: { name: percent, language: julia }
```

With a processor, Quarto converts the file natively and doesn't start your engine. The built-in processors are `percent`, `spin`, and `ipynb`. If none of them suits your format, consider contributing one. Until then, your engine still runs, and the warning remains. Because it's a warning, `q2 render --strict` fails while it remains.

The planned change extends `Q-16-10` to cover a `claims-files` entry that has no `processor:`, so that Quarto warns in every case. Today it warns only when one of the four keys is missing.
````

## Reproduction

In a website project that renders `*.qmd` and `*.echo`, with `echo` declaring all
four keys and no processor, `q2 render index.qmd` started `node` and called
`markdownForFile` for `other.echo` (`q2 2.0.55-nightly.20261221`). No `Q-16-10`
appeared.
