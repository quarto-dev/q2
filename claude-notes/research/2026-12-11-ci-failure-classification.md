---
title: 'CI: classification of the failed test-suite PR runs, 2026-12-07 to 2026-12-10 (bd-ux5d5s3r)'
date: 2026-12-11
description: 'Every failed job of the test-suite workflow on pull requests from 2026-12-07 to 2026-12-10, classified from its log as Homebrew drift, CTAN mirror outage, the branch''s own change, flaky test or unknown, with the retry and fix recommendation.'
---

Read-only analysis with `gh`: the run list, the job lists and the job logs of the `test-suite.yml` workflow on `pull_request` events. Nothing was built, run or pushed. Each claim carries a run or job id, or is labelled **Estimate** or **Unverified**. Run ids link to `https://github.com/quarto-dev/q2/actions/runs/<id>`; job ids to `.../job/<id>`.

## The run set

**Measured** with `gh run list --workflow test-suite.yml --event pull_request --created 2026-12-07..2026-12-11 --limit 200`, keeping the runs created before 2026-12-11T00:00Z: **146 runs**, of which 69 ended `success`, 43 `failure` and 34 `cancelled`. A 147th run (48779252745, created 2026-12-11) is excluded.

The two earlier figures do not reproduce:

- "60 runs, 29 succeeded, 19 failed, 11 cancelled" (the strand, and `2026-12-09-ci-speed.md`) was taken for runs created before 2026-12-09T10:27Z. The same cut today gives 82 runs: 33 succeeded, 33 failed, 16 cancelled. I found no filter that gives 60 runs. Reruns change a run's conclusion either way (48437100874 went from failed to passed on attempt 2), so a count taken earlier cannot be rebuilt exactly.
- "31 of 108" (the epic handoff) matches no cut I could find. 31 is the number of failed runs created before 2026-12-09T00:00Z (of 69 runs); the 108th run by creation time was created 2026-12-09T19:43Z, when 42 had failed.

A run's `conclusion` hides three things, so the unit classified here is the **failed job**, not the run:

1. A run that was rerun reports only its last attempt. Eight earlier attempts failed in runs that later went green or red again (the class sections below summarise them with selected evidence, and the section "Flaky and unknown jobs" says how to rebuild the full list; for instance the two CTAN jobs 148362285064 and 148362285470 of attempt 1 of run 48320752195); `gh api .../runs/<id>/attempts/<n>/jobs` shows them.
2. A run that was cancelled can contain a job that had already failed: 48070557364, 48127451500 and 48173189818.
3. One run often has two failing legs, with different causes.

That gives **78 failed jobs in 54 failed run attempts** (43 final failures, 8 failed earlier attempts, 3 cancelled runs with a failed job). The 103 runs without a final `failure` conclusion are 69 `success` and 34 `cancelled`; three of the cancelled ones hold a failed job (above), so 100 runs have no failed job in their last attempt.

## Method

For each failed job I fetched the whole job log (`gh api repos/quarto-dev/q2/actions/jobs/<id>/logs`), not `--log-failed`, and searched it for the nextest `FAIL` lines, `Could not undump`, `Diff in`, the `tlmgr` download errors, `network gate` and the panic text. A job is **infra** when a CTAN or Homebrew signature is in the log and is the cause of the failing step or test; **own** when the failing test is deterministic on the branch and a later push on the same branch fixed it, or the branch is the one changing that area; **flaky** when the same SHA passed on another attempt, or the failure carries an environment signature unrelated to the branch and the next push passed. I did not read each PR's diff: "own" means "the branch's change", judged from the failing test and the branch name, which is **Unverified** against the diff.

## Counts

Per failed run attempt. A run attempt is `own` when any of its jobs is own, else `infra` when any job is infra, else `flaky`, else `unknown`:

| Class | Run attempts | Wall minutes to red (**Measured**, longest failed job of the attempt) |
|---|---:|---:|
| Infra: CTAN mirror | 20 | 2478 (max 278) |
| Infra: Homebrew `minisign` drift | 9 | 454 (max 63) |
| Own change of the branch | 10 | 606 |
| Flaky | 10 | 458 |
| Unknown (beamer; `ci/tex-tlmgr-cache`) | 5 | 334 |
| Total | 54 | 4330 |

Per failed job:

| Class | Failed jobs |
|---|---:|
| Infra: CTAN mirror | 33 |
| Infra: Homebrew `minisign` drift | 13 |
| Own change of the branch (10 test jobs, 3 `Rustfmt` jobs) | 13 |
| Flaky | 11 |
| Unknown (beamer, one snapshot job, six `ci/tex-tlmgr-cache` jobs) | 8 |
| Total | 78 |

Five run attempts mix classes and count as `own`: 47838269306, 47854210372, 47886175717 and 47888590448 (the macOS leg failed on `minisign`, the ubuntu leg on the branch's own test) and 48064864623 (a macOS leg on CTAN, an ubuntu leg on rustfmt). The wall minutes do not include the rerun that follows (a green leg takes 57-90 minutes, `2026-12-09-ci-speed.md`). Branches: 57 branches had a test-suite run in the window, 31 of them a failed attempt.

### Infra: Homebrew `minisign` (13 jobs, 13 runs, all macOS, 2026-12-07)

`bootstrap_sh::checksum_sidecar_file_is_used_automatically` and `bootstrap_sh::creates_dest_directory_if_missing` fail in 4.3-5.1 s with `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` (job 146632492473, run 47820214047). The macOS job installs `minisign` with `brew install minisign` (same log). `#1491` ("Fix bootstrap_sh tests under minisign 2.0", merged 2026-12-07T19:44:59Z) changed the tests to sign with the format minisign 2.0 accepts; no run created after the merge has a `bootstrap_sh` failure (the last one is 47896370402, created 18:55Z). The title of #1491 is the evidence for "minisign 2.0 drift": I did not rerun the test under both versions.

### Infra: CTAN mirror (33 jobs in 21 run attempts, one counted as own, 2026-12-08 to 2026-12-10)

Signatures, all naming `mirror.math.princeton.edu`: `TLPDB::from_file could not get texlive.tlpdb` in `Set up TeX` (macOS jobs of runs 48090922179, 48095988461, 48097645273, 48098329636, 48100069986, 48102579070, 48104734550, each 18-24 minutes); `TLPDB::_install_data: downloading did not succeed` for `sidenotes`, `marginnote`, `trimspaces`, `tcolorbox`, `environ` (runs 48276854867 to 48339967065, jobs of 103-278 minutes); `network gate: mirror.math.princeton.edu:443 is not reachable` (job 147470368511, run 48064359372). The longest hang is 7113.8 s (`FAIL [7113.816s]` for `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place`, job 147565117955, run 48090922179, a job with `TLPDB::_install_data` failures). A second example, 4349 s (job 148404713510, run 48332556814; its macOS twin 148404713601 ran 2202 s with `main database ... is not signed`), has no `tlmgr` error line in its own log, so its cause is **inferred**, not read.

`#1511` merged 2026-12-09T21:22:35Z. Of the 37 runs created after it and before 2026-12-11, 30 succeeded, 6 were cancelled and 1 failed (48417284594, a Jupyter timeout, see below): **no CTAN failure on a run created after the merge** (**Measured**, thin: 37 runs). One CTAN failure does sit after the merge in time: attempt 2 of run 48335319373 (job 149364684711, started 2026-12-10T17:34Z). A rerun reuses its commit, and its log has no `TINYTEX_FALLBACK_REPOSITORY` (the variable that #1511 adds, present 48 times in 148778688082 of 2026-12-10), so it ran the pre-fix workflow.

### Own change of the branch (13 jobs, 10 run attempts)

| Branch | Run(s) | Failing test or step |
|---|---|---|
| `andrew/revealjs-default-line-numbers` | 47910840077, 47927575425 | `quarto-lsp-core types::tests::code_legend_covers_render_css`, both OSes, two pushes; the push after is green (48189914606) |
| `feature/docx-book-output` | 47838269306 | `quarto-pandoc-recording recordings::every_recording_has_a_complete_manifest`: `callouts-docx manifest is stale` |
| `bugfix/bd-1wo4ozcl-environment-title-params` | 47888590448 | `pandoc_request_prepare::docx_request_matches_the_recorded_native_run` |
| `feature/tex-output` | 47854210372, 47886175717, 47923383018 | two `Q-5-53` warning assertions (`format_resolution_cli`, `tex_matrix`), then `smoke_all` with `Q-18-3 Engine Runtime Not Found` for `julia` in three nextest tries of 10 minutes each (the run is from 2026-12-07, before #1510 removed that whole-test retry); green on the next push (47945608580) |
| `feature/hub-sync-connect`, `feature/hub-prompt-disk-writes` | 47939796006, 48064864623 (`feature/hub-sync-connect`); 48070557364 (`feature/hub-prompt-disk-writes`, cancelled) | `Rustfmt (check)` |

### Flaky (11 jobs, 10 run attempts)

| Failure mode | Occurrences | Same SHA passed? | Details |
|---|---:|---|---|
| TeX `Could not undump 1 4-byte item(s)` | 6 jobs, 5 branches | 1 of 2 | `margin_citations_build_under_each_cite_method` 4 times (147836169939, 147927291826, 148644029147, 147843989479), `svg_converts_with_rsvg_and_leaves_no_file_beside_the_source` twice (147145027115, 148597179522). 48169691445: attempt 1 failed, attempt 2 passed on the same SHA. 48386178282: both attempts failed on the same SHA, with a different test each time, and the next push passed. One occurrence reads `Could not undump 1 4-byte item(s): <fd:3>: invalid stored block lengths` (147843989479). All happen within 7-54 s of the test starting. |
| TeX, other, cause not read | 3 jobs, 3 tests | 2 of 2 on the same SHA | macOS `a_context_document_compiles_to_a_pdf` (`mtx-context` fatal error, 147980478059, passed on attempt 2); macOS `a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone` (148582022933, passed on attempt 2); macOS `pdf_engine_after_the_double_dash_selects_the_engine`, `module 'lualatexquotejobname.lua' not found` (147836170216, the next push passed) |
| Jupyter `failed to create shell socket: Connect timed out after 30s` | 2 jobs | 1 of 1 | `engine_output_parity::parity_dependent_cells` (148778688082, passed on attempt 2); `convert_positron_cli::runs_the_engine_when_there_is_no_record_and_the_document_has_no_record_true` (148708747600, 120 s; no nextest retry because the name has no `jupyter`; the next push passed) |

nextest retries today (`.config/nextest.toml`): `retries = 2` for tests of `quarto-core` and `quarto` whose name matches `jupyter`; nothing for the TeX modules (they get `slow-timeout` with `terminate-after = 10` only); `smoke_all` has `retries = 0` and retries single documents itself since `dd3ebb466` (#1510, 2026-12-08). Those nextest retries recovered a Jupyter test four times inside failed jobs (`FLAKY 2/3`: `jupyter_inline_expressions` in 147006953845, `jupyter_kernel_cleanup_e2e` in 147856639727 and 147927291826, `jupyter_document_isolation_e2e` in 148404976579), so the filter works where it matches. The `FLAKY 2/3` of `smoke_all` itself (424.9 s, job 147582105602) is a whole-test nextest retry from before that commit; the per-document retries print `FLAKY <document>: TeX package repository unreachable (Q-28-11)` instead, 9 such lines in the CTAN-outage jobs.

### Unknown (8 jobs; 5 run attempts)

`ci/tex-tlmgr-cache` (runs 48127451500, 48140940020, 48173189818, 48189894376; jobs 147694220966, 147743269830, 147743269833, 147856639727, 147915229334, 147915229764; 6 jobs, 4 attempts, each superseded by the next push). The failures are `Q-28-11 package installation failed` (`tcolorbox.sty not found`; 88 documents in 147743269833) and `auto_install_recovery`. `Q-28-11` is also the diagnostic of the CTAN outage, so it does not separate a cache regression from the outage. None of the six logs has a `TLPDB::_install_data`, `could not get texlive.tlpdb` or `main database ... is not signed` line (grep count 0 in each), which is what the CTAN jobs show, so CTAN is not shown either. The branch is the TeX tlmgr cache experiment. Cause unknown (bd-n3s27cfg).

48125892827, macOS job 147688651582: `tex_matrix::a_beamer_document_compiles_to_a_pdf` fails with `Q-28-6 LaTeX compilation failed`. The job log has no TeX log, and artifact `tex-failures-macos-latest-1` holds only `smoke_all` fixtures (nine files, no beamer file). The test had no same-SHA rerun; the next push of the branch passed (48167467336).

Also in the table: ubuntu job 147582105602 (run 48095988461) shows a `tex_bibliography__citeproc` snapshot failure next to CTAN download errors; the macOS leg of the same run failed on CTAN, so the run counts as CTAN, and the snapshot failure is **unverified** (probably the branch's change).

## Flaky and unknown jobs

The other 59 failed jobs (infra and own change) are summarised by the sections above, which do not list every job id. To rebuild the full list: take every run of the window (cancelled ones included), call `gh api repos/quarto-dev/q2/actions/runs/<id>/jobs` for it and for each earlier attempt (`.../runs/<id>/attempts/<n>/jobs`), keep the jobs whose conclusion is `failure`, then read each job log. `Att` is `final` for the last attempt of the run and a number for an earlier attempt.

| Run | Att | OS | Branch | Class | Failing test or step | Evidence |
|---|---|---|---|---|---|---|
| 48095988461 | final | (ubuntu-latest) | `andrew/book-citation-details` | unknown | `tex_goldens::corpus::every_document_renders_as_tex_with_its_markers` | `snapshot assertion for 'tex_bibliography__citeproc' failed`; ubuntu leg of a run whose macOS leg failed on CTAN |
| 48386178282 | 1 | (ubuntu-latest) | `bugfix/bd-245wko5r-empty-brace-warning` | flaky-tex-undump | `tex_matrix::svg_converts_with_rsvg_and_leaves_no_file_beside_the_source` | `Could not undump 1 4-byte item(s): .` |
| 48386178282 | final | (ubuntu-latest) | `bugfix/bd-245wko5r-empty-brace-warning` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): .` |
| 48437100874 | 1 | (ubuntu-latest) | `bugfix/bd-245wko5r-empty-brace-warning` | flaky-jupyter | `engine_output_parity::parity_dependent_cells` | `Connect timed out after 30s` (`failed to create shell socket`); same SHA passed on attempt 2 |
| 48193296081 | final | (ubuntu-latest) | `bugfix/bd-4wayz0sf-callout-prefix-div-crash` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): .` |
| 48209106072 | 1 | (macos-latest) | `bugfix/bd-4wayz0sf-callout-prefix-div-crash` | flaky-tex | `tex_matrix::a_context_document_compiles_to_a_pdf` | `Q-28-6 ConTeXt compilation failed`, `mtx-context` `fatal error`; same SHA passed on attempt 2 |
| 48417284594 | final | (ubuntu-latest) | `bugfix/bd-f7fv29ky-code-summary-markdown` | flaky-jupyter | `convert_positron_cli::runs_the_engine_when_there_is_no_record_and_the_document_has_no_record_true` | `Connect timed out after 30s` (`failed to create shell socket`) |
| 48381942284 | 1 | (macos-latest) | `bugfix/bd-htm7qhfv-q232-block-start` | flaky-tex | `tex_matrix::a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone` | `Q-28-6`, `The engine exited with status 1`; same SHA passed on attempt 2 |
| 48169691445 | 1 | (ubuntu-latest) | `ci/smoke-all-doc-retry` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): <fd:3>: invalid stored block lengths.` |
| 48167486504 | final | (macos-latest) | `feature/hub-prompt-disk-writes` | flaky-tex | `tex_matrix::pdf_engine_after_the_double_dash_selects_the_engine` | `module 'lualatexquotejobname.lua' not found` (`kpse lua searcher`) |
| 48167486504 | final | (ubuntu-latest) | `feature/hub-prompt-disk-writes` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): .` |
| 48125892827 | final | (macos-latest) | `feature/hub-sync-connect` | unknown | `tex_matrix::a_beamer_document_compiles_to_a_pdf` | `Q-28-6 LaTeX compilation failed`; no TeX log in the job log or in artifact `tex-failures-macos-latest-1` |
| 48127451500 | cancelled | (ubuntu-latest) | `ci/tex-tlmgr-cache` | unknown | `Q-28-11` (job 147694220966) | `Q-28-11 package installation failed`; no CTAN download error line; run cancelled by the next push |
| 48140940020 | final | (ubuntu-latest) | `ci/tex-tlmgr-cache` | unknown | `tex_matrix::callouts_with_figures_build` (job 147743269830) | `Q-28-11`, `tcolorbox.sty not found` |
| 48140940020 | final | (macos-latest) | `ci/tex-tlmgr-cache` | unknown | `tex_matrix` tests (job 147743269833) | `Q-28-11` on 88 documents |
| 48173189818 | cancelled | (ubuntu-latest) | `ci/tex-tlmgr-cache` | unknown | `tex_goldens::knitr::knitr_pdf` (job 147856639727) | `Q-28-11 package installation failed`; run cancelled |
| 48189894376 | final | (macos-latest) | `ci/tex-tlmgr-cache` | unknown | `tex_mutates_tree::the_auto_install_recovery_fixture_builds_after_packages_are_removed` (job 147915229334) | `Q-28-11 package installation failed` |
| 48189894376 | final | (ubuntu-latest) | `ci/tex-tlmgr-cache` | unknown | same test (job 147915229764) | `Q-28-11 package installation failed` |
| 47967543890 | final | (ubuntu-latest) | `feature/tex-output` | flaky-tex-undump | `tex_matrix::svg_converts_with_rsvg_and_leaves_no_file_beside_the_source` | `Could not undump 1 4-byte item(s): .` |

## Recommendation

What each class says to do. Minute figures are wall minutes of CI; "rerun" is the cost of the full rerun a red job forces, taken as 75 minutes (**Estimate**, from the 57-90 minute green jobs in `2026-12-09-ci-speed.md`).

- **Homebrew `minisign` (9 attempts, 454 minutes to red): nothing more.** Fixed by #1491 on 2026-12-07; no `bootstrap_sh` failure in a run created later (**Measured**, 124 runs created after the merge).
- **CTAN mirror (20 attempts, 2478 minutes to red, 57% of the 4330): nothing more, watch.** #1511 (fallback mirror, per-download limits, ten-minute TeX test timeout) is merged. No CTAN failure among the 37 runs created after it (**Measured**, thin); the one later CTAN failure is a rerun of a pre-fix SHA (149364684711). Retries would not have helped: the tests hung for minutes (up to 7113.8 s in job 147565117955) and a retry adds time.
- **Own change (10 attempts, 606 minutes): CI doing its job, no retry or config change.** Three of them are `Rustfmt (check)` failures found 17 to 27 minutes into the job (147050009555, 147472120247; the third was cancelled); the fast lint lane (bd-ld8y3i0d) would show them in a few minutes. The `smoke_all` failure in 47923383018 ran three nextest tries of about 10 minutes each (TRY 1-3: the first run and two retries) on a deterministic missing-`julia` fixture, about 20 minutes beyond the first try (**Measured**, 732, 611 and 609 s in job 146994535948). That whole-test retry was removed by `dd3ebb466` (#1510, 2026-12-08, the day after this run), so HEAD no longer has the problem (`retries = 0`, per-document retry only).
- **Flaky (10 attempts, 458 minutes to red):**
  - **Fix the TeX `Could not undump` flake** (bd-s6t07e2s): 6 of the 11 flaky jobs, in 6 attempts of 5 runs on 5 branches, always within 54 s of the test start, always `margin_citations_build_under_each_cite_method` or `svg_converts_with_rsvg_and_leaves_no_file_beside_the_source`. Same SHA: one rerun passed (48169691445), one failed twice (48386178282). These are workflow reruns; whether retrying the single test inside the job would have passed is **Unverified** (no per-test retry exists for these tests, so there is no observation), so retries are at most a backstop, not the fix. Its cause is open.
  - **Add retries for the Jupyter-timeout tests the name filter misses** (bd-rmgj9a6z): `convert_positron_cli::...` (148708747600) and `engine_output_parity::parity_dependent_cells` (148778688082) fail with the same `failed to create shell socket: Connect timed out after 30s` that the `jupyter` filter already retries. The parity test passed on a rerun of the same SHA.
  - **TeX tests, other (3 jobs, 3 tests):** `a_context_document_compiles_to_a_pdf` and `a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone` passed on the rerun of the same SHA; `pdf_engine_after_the_double_dash_selects_the_engine` failed once with a missing `lualatexquotejobname.lua`. Three different tests and causes, one occurrence each: no action; add `retries = 1` for the `tex_(matrix|engines|goldens)` modules only if the undump flake is still open after its own fix.
- **Unknown (5 attempts):** the beamer failure (job 147688651582) has no log, and the four `ci/tex-tlmgr-cache` attempts have `Q-28-11` without a CTAN or a branch signature; no action beyond bd-8xwp551t and bd-n3s27cfg.

Minutes saved per PR (**Estimate**, **Unverified**): if retries absorbed all 10 flaky attempts, 10 reruns of 75 minutes over the 57 branches with a run in the window is about 13 minutes per PR; if they absorbed only the Jupyter-name extension (2 attempts), about 3 minutes per PR; if only the undump cases that passed on the same SHA (1 of 6 observed, 1 of 2 with a same-SHA rerun), under 2 minutes per PR. The fix for the undump flake is worth at most about 7 minutes per PR (5 x 75 / 57) by the same arithmetic: it removes 6 failed jobs, but one of those attempts (48167486504) also failed on a macOS TeX flake and would stay red, so 5 attempts would turn green. The infra classes would have cost 29 attempts; with both causes fixed they are worth nothing more, and their absence from the 37 post-#1511 runs is the only measured check.

## Follow-up

Existing strands: bd-s6t07e2s (undump flake) and bd-rmgj9a6z (Jupyter-timeout tests outside the retry filter). Filed from this analysis: bd-8xwp551t (keep the TeX log of a failing `tex_matrix` test in the artifact, which is what the beamer failure and three single TeX flakes need) and bd-n3s27cfg (analyse the `ci/tex-tlmgr-cache` failures before reviving the branch). bd-ki4s0190 (`smoke_all` run three times on a deterministic failure) was filed too and is moot: #1510 removed that retry. The paragraph "Failed runs" (31 of 108) and the 60-run snapshot in the failure section of `2026-12-09-ci-speed.md` quote figures that this note could not reproduce.
