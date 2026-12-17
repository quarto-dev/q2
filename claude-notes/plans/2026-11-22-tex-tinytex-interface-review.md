---
title: 'TeX output plans: tinytex interface review and smoke-test port (fifth review)'
date: 2026-11-22
description: 'Record of the review of the tinytex-rs API and CLI against Quarto 1 and the R package, the implementability check of plans 5.x and 6.x, and the survey that adds the LaTeX smoke-test port plans.'
status: complete  # folded into the epic as Rev 13
---

Record of the fifth review of the [TeX output epic](2026-09-23-pandoc-hybrid-latex.md) and its [plans](2026-11-18-tex-output-epic/index.md). It has two parts. Part 1 compared the proposed `tinytex-rs` API and `tinytex` command line with the two drivers they replace, and asked whether plans 5.1 to 5.6 can be built cold. Part 2 surveyed Quarto 1\'s LaTeX smoke tests and added plans to port them. The earlier reviews are 2026-11-19 (the first review; Gordon deleted its record as superseded), [2026-11-20](2026-11-20-tex-implementability-review.md), [2026-11-21](2026-11-21-tex-integration-review.md) and the [knitr block review](2026-11-18-tex-knitr-block-review.md); this note does not repeat their verified items. The [design note](../designs/2026-09-30-tinytex-rs-api.md) holds the resulting API.

## Method

Three read-only Sonnet agents, none allowed to spawn others:

- **Design (A).** Compared the API and CLI against Quarto 1\'s driver and the R package, row by row of the design\'s section 3 tables, and asked for each dropped behavior whether `CompileRequest` or `Config` could express it as an option.
- **Implementability (B).** Checked every citation, the `Exec`, cancellation and lock design, Windows paths, the plan 6.7 adapter against the trait, CI, plan size and the dependency list.
- **Survey (C).** Classified Quarto 1\'s LaTeX-related smoke documents, chose representatives, wrote new documents for weak areas, and ran every chosen and every new document under Quarto 1 v1.11.6 against TinyTeX 2025.

Claims that changed a plan were checked by the lead against source before they were applied (the list is under Verified).

## Decided with Gordon

| Question | Decision |
|---|---|
| The rule for R-versus-Quarto-1 differences | Where Quarto 1\'s behavior is q2\'s default, it stays q2\'s default and R\'s behavior is an option. The crate and the `tinytex` CLI default to R\'s; q2 sets Quarto 1\'s explicitly. |
| A bibliography tool exits non-zero | `OnBibFailure::{Error, Warn}`. q2 sets `Warn` (Quarto 1: warn and continue); the crate default is R\'s `Error`. |
| Cleanup and the `.log` | `Clean::{Never, OnSuccess, Always}` and `KeepLog::{OnFailure, OnWarnings, Always, Never}`. q2 sets `OnSuccess` and `OnFailure`; the crate defaults are R\'s. |
| Quarto 1 baseline | `v1.12.3` (released 2026-11-17), not `v1.11.6`. The bibliography trigger is all three of `\citation`, `\bibdata`, `\bibstyle`, which R already required. |
| `posit-dev/tinytex-rs` is private, q2 is public | The repository is public (or the crate is published) before the tag q2 pins. Plan 5.5 holds the gate; plan 6.5a depends on it. |
| R-compatible options | Add `Recover::{FirstRun, EveryRun}`, `TlmgrUpdate::{Auto, Never}`, `Output` (DVI reserved) and `Driver::{Builtin, Latexmk}`. `Driver::Latexmk` is R\'s `emulation = FALSE`, run once, rejecting run counts, a bibliography or an index; q2 never sets it. |
| Windows `tlmgr` and `fmtutil` | R\'s route (`fmtutil --sys --all`, `updmap --sys`) and `tlmgr.bat` spawned directly. Quarto 1\'s temporary `.bat` script is not ported. |
| Plan 5.4 | Split into 5.4a (types, loop, recovery, cancellation) and 5.4b (cleanup, outputs, engines, tool search, real-TeX tests, CI). |
| Defaults of the standalone crate and the `tinytex` CLI | R\'s, with q2 setting Quarto 1\'s explicitly, so the bare CLI behaves like R\'s `tinytex::latexmk()`. |
| `Driver::Latexmk` with run counts, a bibliography or an index | `CompileError::InvalidRequest`, never silently ignored. |
| A user-facing key for `Driver::Latexmk` | None. Crate and CLI only, so users meet no third meaning of "latexmk". |
| Smoke-all documents that build a PDF | A TeX gate **inside** the smoke-all harness (plan 6.12): a `pdf` or `beamer` test key is gated, a `latex` key runs ungated. |
| Rewriting `pdf:` documents to `latex:` | **Not done.** Documents are ported as they are; a `pdf:` document stays gated. |
| Missing TeX in a gated document | Skip with a visible reason locally; fail under `QUARTO_REQUIRE_TEX=1` (CI). |
| The 34 new Quarto-1-passing documents | q2-only for now. Upstreaming to `quarto-cli` is not started. |
| Plan numbers | 6.12 (predicates and gate), 4.6 (LaTeX-source port), 7.5 (PDF-text port), and the 5.4a/5.4b split. |
| Plan 6.5a | Not split. |

## Experiments

- **`latexmk` flag forms.** On TinyTeX 2025 (`latexmk` 4.87) both R\'s `-latexoption=-halt-on-error -interaction=batchmode -pdf -pdflatex=pdflatex` and the Quarto 1 style (`-pdf -quiet -halt-on-error -interaction=batchmode`) built a PDF and exited 0. R\'s form exited 12 on a document with an undefined control sequence, so the halt flag reaches the engine. The Quarto 1 form was not run on a failing document.
- **R run counts** (Agent A, with a fake `pdflatex` through tinytex 0.57): `(min, max)` of (1,10) and (1,1) both run the engine twice, (3,10) four times, (2,2) three times, (0,0) once. R\'s total is one plus its reruns, so R\'s `(min, max)` is `min_runs = min + 1`, `max_runs = max + 1`.
- **Quarto 1 survey runs** (Agent C): 96 documents under Quarto 1 v1.11.6 with TinyTeX 2025: 87 pass, 9 fail for environment reasons (R and knitr, Jupyter, a Julia runner conflict, biber, a hung Mermaid run).

## Findings that changed the plans

### The design

- **Quarto 1 is lazy about `tlmgr update`.** The design called it eager. Both upstreams update lazily, once; the differences are R\'s `update_noted` gate and one call versus two. `Config.tlmgr_update` became `TlmgrUpdate`, and `Never` skips both updates.
- **Bibliography failure was an unlisted behavior change.** R fails the compile on a non-zero bibliography exit; Quarto 1 ignores it unless the log shows `open style file`. The design had adopted R\'s, turning a warning into an error for q2 users.
- **Install policy contradicted itself.** The design said retry once; plan 5.3b said not retried. The merge is: accept exit 0 or 255 (Quarto 1), retry once after `update --self` (R), rerun after any attempt, deduplicate, return per-package results.
- **The R and Quarto 1 baselines were stale.** Quarto 1 moved to `v1.12.3`; R `main` moved to `e78c2f7`. R now installs `hyphen-*` for the fatal `babel` error and removes Rtools from `PATH` on Windows; both are adopted. R\'s `prescan_packages` is deferred (design section 3.3).
- **The Windows temporary-script `cmd /c` is Quarto 1\'s, not R\'s.** R\'s fix calls `fmtutil --sys --all` and `updmap --sys`. A temporary file created inside `Distribution::command()` would have no owner to delete it.
- **`TEXLIVE_PREFER_OWN`** is scoped to `tlmgr`, `fmtutil` and `updmap`; R sets it only around `tlmgr` and Quarto 1 never sets it.
- **Cancellation.** After any `Exec::run` that returns `Err` or a non-zero exit, the crate tests `interrupted()` first. Without it every kill by q2\'s child runner would surface as `CompileError::Io`.
- **Lock and `tlmgr` semantics.** The install recheck under the lock, the registry key fallback (`bin_dir` when `root` is unknown), the shared `update_noted` flag, a per-call `changes_installation` on `Tlmgr::run`, and a type sketch for the result types the plans named but never defined.
- **Smaller API changes.** `NullObserver`, `Compiler::auto`, `CommandSpec.env` as overrides, `InstallFailure` reasons on `PackageInstall`, `NoOutput`, `InvalidRequest`, `Diagnostics.bibliography_failed` and `notices`, the CLI flags for every `Config` field, the JSON envelope with `schema`, event `type` tags, exit codes 5 and the `tlmgr` and `detect` rows, the cross-device PDF rename fallback, and the corrected `Serialize`/`Deserialize` rule.

### Plans 5.x and 6.x

- Plans 5.2, 5.4 and 6.8b ported behavior Quarto 1 had since fixed (the any-of-three bibliography trigger, a dead `(file …)` regex, the first-language-only hyphenation install); the baseline change fixes this and the citations are re-pinned.
- Plans 6.6, 5.6 and 6.4 had no end-to-end verification bullet; AGENTS.md requires one for a user-visible feature.
- Plan 6.7 lists the `tex_deadline` plumbing sites and records the Windows limit that a deadline kill stops only the child; 6.8b states that the max-runs message prints the configured `max_runs`, where Quarto 1 prints the decremented count.
- Plan 5.1 states the toolchain (edition 2024, q2\'s pinned nightly in one CI leg) and the dependency list; 5.3a no longer relies on a re-invoked test binary as the slow child.

### The smoke-test survey

- **The brief\'s premise was wrong.** Of 1,491 smoke-all documents, 206 name a TeX format. `ensurePdfRegexMatches` appears in 93 files and `ensurePdfTextPositions` in 87, but almost all are Typst: on LaTeX documents `ensurePdfRegexMatches` appears in 3 and `ensurePdfTextPositions` in none. The dominant LaTeX predicate is `ensureFileRegexMatches` on `.tex` output (83 documents), then `ensureLatexFileRegexMatches` (62). The PDF-text port plan is therefore small.
- **q2 has no `latex_file_regex` predicate**, and the harness has no way to run a PDF-building document only when TeX exists. Plan 6.12 adds both.
- **Quarto 1 has almost no LaTeX-PDF text checks and no `.tex` checks** for callouts, TOC and lists of figures and tables, footnotes, the title block, `documentclass` and `geometry`, links, lists, code blocks, images, subfigures, babel, includes, math, headings or margin content. Agent C wrote 34 documents for these (27 authored, 7 ported from `smoke/render`); all pass under Quarto 1.
- **Facts that shape the harness:** `listings: true` no longer enables the listings package, `syntax-highlighting: idiomatic` does; on a tagged PDF headings read as role `P`; a `beamer:` key renders a PDF, so content checks need `keep-tex` plus `ensureLatexFileRegexMatches`; `xelatex` cannot find "Latin Modern" by system name on this TinyTeX; `render-text-highlighting.ts` is not run by Quarto 1 and 6 of its 7 cases fail.
- The corpus lives in [`claude-notes/research/2026-11-22-q1-latex-smoke-corpus/`](../research/2026-11-22-q1-latex-smoke-corpus/survey.md).

## Verified

Read or run by the lead before applying:

- **Quarto 1 lazy update** (`pdf.ts:220-235`, `packagesUpdated`) and **bibliography ignore** (`pdf.ts:425-454`); **R fatal bibliography** (`latex.R:250-272`); **install exit policy** (`texlive.ts:265`, `tlmgr.R:117-121`). All read.
- **`v1.12.3` exists locally** and its `containsBiblioData` needs all three markers (`pdf.ts:589-592`); `git log v1.11.6..v1.12.3 -- src/command/render/latexmk` lists the four commits (#15380, #15377, #15385, #15076). Run.
- **R `main`** is `e78c2f7` (2026-11-09); the plans\' line citations match `7818777`, not the checkout. Run.
- **`posit-dev/tinytex-rs`** is private and empty; `quarto-dev/q2` is public (`gh repo view`). Run.
- **Both `latexmk` forms** on TinyTeX 2025. Run (above).
- **Survey counts:** 1,491 documents, 62 `ensureLatexFileRegexMatches` files, 93 `ensurePdfRegexMatches`, 87 `ensurePdfTextPositions`. Recomputed from `git grep` at `v1.11.6`.

Not verified: that a batch `tlmgr install` with an unknown package still installs the others (no real `tlmgr` run; plan 5.3b carries the check); what `tlmgr` exit 255 means (inferred from Quarto 1 tolerating it); the Quarto 1 style `latexmk` form on a failing document; Agent C\'s per-document pass results beyond what its logs record.

## Not applied

- **A `cwd` field.** R resolves output relative to the process directory and Quarto 1 to the `.tex` directory; Gordon settled "no field" on 2026-11-20. Listed as an R-adoption risk.
- **R\'s `delete_texmf_user()` and Ghostscript steps in the crate.** They stay host-side recipes (design section 9.4 item 8).
- **Relocation** (`copy_tinytex`, `use_tinytex`): host-side over `Config.install_dir`.
- **R\'s `tinytex.prescan_packages`:** deferred.
- **Splitting plan 6.5a:** left whole.
- **`InstallMode::{Batch, Each}`:** only if the real-`tlmgr` check in plan 5.3b shows an unknown package aborts the batch.

## Process notes

- Agent B ran `git fetch origin` in `external-sources/tinytex` despite a read-only brief. It changed remote refs only; the working tree is on the branch it was on.
- Agent B could not write its report file; its report came back as text.
- Agent C did not run `smoke/render/render-pdf.test.ts`, which removes TinyTeX packages with `tlmgr` and would modify the machine\'s TinyTeX.
