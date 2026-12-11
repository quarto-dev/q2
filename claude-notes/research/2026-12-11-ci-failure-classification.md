---
title: 'CI: classification of the failed test-suite PR runs, 2026-12-07 to 2026-12-10 (bd-ux5d5s3r)'
date: 2026-12-11
description: 'Every failed job of the test-suite workflow on pull requests from 2026-12-07 to 2026-12-10, classified from its log as Homebrew drift, CTAN mirror outage, the branch''s own change, flaky test or unknown, with the retry and fix recommendation.'
---

Read-only analysis with `gh`: the run list, the job lists and the job logs of the `test-suite.yml` workflow on `pull_request` events. Nothing was built, run or pushed. Each claim carries a run or job id, or is labelled **Estimate** or **Unverified**. Run ids link to `https://github.com/quarto-dev/q2/actions/runs/<id>`; job ids to `.../job/<id>`.

## The run set

**Measured** with `gh run list --workflow test-suite.yml --event pull_request --created 2026-12-07..2026-12-11 --limit 200`, keeping the runs created before 2026-12-11T00:00Z: **146 runs**, of which 69 ended `success`, 43 `failure` and 34 `cancelled`. A 147th run (48779252745, created 2026-12-11) is excluded.

The two earlier figures do not reproduce:

- "60 runs, 29 succeeded, 19 failed, 11 cancelled" (the strand, and `2026-12-09-ci-speed.md`) was taken for runs created before 2026-12-09T10:27Z. The same cut today gives 82 runs: 33 succeeded, 33 failed, 16 cancelled. Failure counts only grow after a snapshot is taken, because reruns replace a run's conclusion.
- "31 of 108" (the epic handoff) matches no cut I could find. 31 is the number of failed runs created before 2026-12-09T00:00Z (of 69 runs); the 108th run by creation time was created 2026-12-09T19:43Z, when 42 had failed.

A run's `conclusion` hides three things, so the unit classified here is the **failed job**, not the run:

1. A run that was rerun reports only its last attempt. Eight earlier attempts failed in runs that later went green or red again (listed with `Att` 1 or 2 below); `gh api .../runs/<id>/attempts/<n>/jobs` shows them.
2. A run that was cancelled can contain a job that had already failed: 48070557364, 48127451500 and 48173189818.
3. One run often has two failing legs, with different causes.

That gives **78 failed jobs in 54 failed run attempts** (43 final failures, 8 failed earlier attempts, 3 cancelled runs with a failed job). The 103 other runs contain no failed job in their last attempt.

## Method

For each failed job I fetched the whole job log (`gh api repos/quarto-dev/q2/actions/jobs/<id>/logs`), not `--log-failed`, and searched it for the nextest `FAIL` lines, `Could not undump`, `Diff in`, the `tlmgr` download errors, `network gate` and the panic text. A job is **infra** when a CTAN or Homebrew signature is in the log and is the cause of the failing step or test; **own** when the failing test is deterministic on the branch and a later push on the same branch fixed it, or the branch is the one changing that area; **flaky** when the same SHA passed on another attempt, or the failure carries an environment signature unrelated to the branch and the next push passed. I did not read each PR's diff: "own" means "the branch's change", judged from the failing test and the branch name, which is **Unverified** against the diff.

## Counts

Per failed run attempt. A run attempt is `own` when any of its jobs is own, else `infra` when any job is infra, else `flaky`, else `unknown`:

| Class | Run attempts | Wall minutes to red (**Measured**, longest failed job of the attempt) |
|---|---:|---:|
| Infra: CTAN mirror | 20 | 2478 (max 278) |
| Infra: Homebrew `minisign` drift | 9 | 454 (max 63) |
| Own change of the branch | 14 | 862 |
| Flaky | 10 | 458 |
| Unknown | 1 | 78 |
| Total | 54 | 4330 |

Per failed job (the table at the end):

| Class | Failed jobs |
|---|---:|
| Infra: CTAN mirror | 33 |
| Infra: Homebrew `minisign` drift | 13 |
| Own change of the branch (16 test jobs, 3 `Rustfmt` jobs) | 19 |
| Flaky | 11 |
| Unknown | 2 |
| Total | 78 |

Five run attempts mix classes and count as `own`: 47838269306, 47854210372, 47886175717 and 47888590448 (the macOS leg failed on `minisign`, the ubuntu leg on the branch's own test) and 48064864623 (a macOS leg on CTAN, an ubuntu leg on rustfmt). The wall minutes do not include the rerun that follows (a green leg takes 57-90 minutes, `2026-12-09-ci-speed.md`). Branches: 57 branches had a test-suite run in the window, 31 of them a failed attempt.

### Infra: Homebrew `minisign` (13 jobs, 13 runs, all macOS, 2026-12-07)

`bootstrap_sh::checksum_sidecar_file_is_used_automatically` and `bootstrap_sh::creates_dest_directory_if_missing` fail in 4.3-5.1 s with `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` (job 146632492473, run 47820214047). The macOS job installs `minisign` with `brew install minisign` (same log). `#1491` ("Fix bootstrap_sh tests under minisign 2.0", merged 2026-12-07T19:44:59Z) changed the tests to sign with the format minisign 2.0 accepts; no run created after the merge has a `bootstrap_sh` failure (the last one is 47896370402, created 18:55Z). The title of #1491 is the evidence for "minisign 2.0 drift": I did not rerun the test under both versions.

### Infra: CTAN mirror (33 jobs in 21 run attempts, one counted as own, 2026-12-08 to 2026-12-10)

Signatures, all naming `mirror.math.princeton.edu`: `TLPDB::from_file could not get texlive.tlpdb` in `Set up TeX` (macOS jobs of runs 48090922179, 48095988461, 48097645273, 48098329636, 48100069986, 48102579070, 48104734550, each 18-24 minutes); `TLPDB::_install_data: downloading did not succeed` for `sidenotes`, `marginnote`, `trimspaces`, `tcolorbox`, `environ` (runs 48276854867 to 48339967065, jobs of 103-278 minutes); `network gate: mirror.math.princeton.edu:443 is not reachable` (job 147470368511, run 48064359372). Tests hung up to 4349 s (job 148404713510, `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place`, run 48332556814; its macOS twin 148404713601 ran 2202 s with `main database ... is not signed`): the 4349 s job has no `tlmgr` error line, so its cause is **inferred**, not read.

`#1511` merged 2026-12-09T21:22:35Z. Of the 37 runs created after it and before 2026-12-11, 30 succeeded, 6 were cancelled and 1 failed (48417284594, a Jupyter timeout, see below): **no CTAN failure on a run created after the merge** (**Measured**, thin: 37 runs). One CTAN failure does sit after the merge in time: attempt 2 of run 48335319373 (job 149364684711, started 2026-12-10T17:34Z). A rerun reuses its commit, and its log has no `TINYTEX_FALLBACK_REPOSITORY` (the variable that #1511 adds, present 48 times in 148778688082 of 2026-12-10), so it ran the pre-fix workflow.

### Own change of the branch (19 jobs, 14 run attempts)

| Branch | Run(s) | Failing test or step |
|---|---|---|
| `andrew/revealjs-default-line-numbers` | 47910840077, 47927575425 | `quarto-lsp-core types::tests::code_legend_covers_render_css`, both OSes, two pushes; the push after is green (48189914606) |
| `feature/docx-book-output` | 47838269306 | `quarto-pandoc-recording recordings::every_recording_has_a_complete_manifest`: `callouts-docx manifest is stale` |
| `bugfix/bd-1wo4ozcl-environment-title-params` | 47888590448 | `pandoc_request_prepare::docx_request_matches_the_recorded_native_run` |
| `feature/tex-output` | 47854210372, 47886175717, 47923383018 | two `Q-5-53` warning assertions (`format_resolution_cli`, `tex_matrix`), then `smoke_all` with `Q-18-3 Engine Runtime Not Found` for `julia` in three tries of 10 minutes each; green on the next push (47945608580) |
| `feature/hub-sync-connect`, `feature/hub-prompt-disk-writes` | 47939796006, 48064864623 (`feature/hub-sync-connect`); 48070557364 (`feature/hub-prompt-disk-writes`, cancelled) | `Rustfmt (check)` |
| `ci/tex-tlmgr-cache` | 48127451500, 48140940020, 48173189818, 48189894376 | `Q-28-11 package installation failed` (`tcolorbox.sty not found`), `auto_install_recovery`; the branch is the TeX tlmgr cache experiment, all four runs were superseded by the next push. **Unverified**: I did not analyse the cause beyond the branch's purpose. |

### Flaky (11 jobs, 10 run attempts)

| Failure mode | Occurrences | Same SHA passed? | Details |
|---|---:|---|---|
| TeX `Could not undump 1 4-byte item(s)` | 6 jobs, 5 branches | 1 of 2 | `margin_citations_build_under_each_cite_method` 4 times (147836169939, 147927291826, 148644029147, 147843989479), `svg_converts_with_rsvg_and_leaves_no_file_beside_the_source` twice (147145027115, 148597179522). 48169691445: attempt 1 failed, attempt 2 passed on the same SHA. 48386178282: both attempts failed on the same SHA, with a different test each time, and the next push passed. One occurrence reads `Could not undump 1 4-byte item(s): <fd:3>: invalid stored block lengths` (147843989479). All happen within 7-54 s of the test starting. |
| TeX, other, cause not read | 3 jobs, 3 tests | 2 of 2 on the same SHA | macOS `a_context_document_compiles_to_a_pdf` (`mtx-context` fatal error, 147980478059, passed on attempt 2); macOS `a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone` (148582022933, passed on attempt 2); macOS `pdf_engine_after_the_double_dash_selects_the_engine`, `module 'lualatexquotejobname.lua' not found` (147836170216, the next push passed) |
| Jupyter `failed to create shell socket: Connect timed out after 30s` | 2 jobs | 1 of 1 | `engine_output_parity::parity_dependent_cells` (148778688082, passed on attempt 2); `convert_positron_cli::runs_the_engine_when_there_is_no_record_and_the_document_has_no_record_true` (148708747600, 120 s; no nextest retry because the name has no `jupyter`; the next push passed) |

nextest retries today (`.config/nextest.toml`): `retries = 2` for tests of `quarto-core` and `quarto` whose name matches `jupyter`; nothing for the TeX modules (they get `slow-timeout` with `terminate-after = 10` only); `smoke_all` retries single documents itself. Those retries recovered a Jupyter test four times inside failed jobs (`FLAKY 2/3`: `jupyter_inline_expressions` in 147006953845, `jupyter_kernel_cleanup_e2e` in 147856639727 and 147927291826, `jupyter_document_isolation_e2e` in 148404976579), so the filter works where it matches. `smoke_all` recovered one document by its own retry in the same way (`FLAKY 2/3`, 424.9 s, job 147582105602), and its per-document retries absorbed 10 more `TeX package repository unreachable (Q-28-11)` documents in CTAN-outage jobs.

### Unknown (1 job)

48125892827, macOS job 147688651582: `tex_matrix::a_beamer_document_compiles_to_a_pdf` fails with `Q-28-6 LaTeX compilation failed`. The job log has no TeX log, and artifact `tex-failures-macos-latest-1` holds only `smoke_all` fixtures (nine files, no beamer file). The test had no same-SHA rerun; the next push of the branch passed (48167467336).

Also in the table: ubuntu job 147582105602 (run 48095988461) shows a `tex_bibliography__citeproc` snapshot failure next to CTAN download errors; the macOS leg of the same run failed on CTAN, so the run counts as CTAN, and the snapshot failure is **unverified** (probably the branch's change).

## Failed jobs

`Att`: `final` is the last attempt of the run; a number is an earlier attempt; `cancelled` is a failed job inside a cancelled run. Classes: `homebrew-minisign`, `infra-ctan`, `own`, `own-rustfmt`, `flaky-tex-undump`, `flaky-tex`, `flaky-jupyter`, `unknown`.

| Run | Att | OS | Branch | Class | Failing test or step | Evidence |
|---|---|---|---|---|---|---|
| 47873713111 | final | (macos-latest) | `andrew/book-citation-details` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 48095988461 | final | (macos-latest) | `andrew/book-citation-details` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |
| 48095988461 | final | (ubuntu-latest) | `andrew/book-citation-details` | unknown | `tex_goldens::corpus::every_document_renders_as_tex_with_its_markers` | `snapshot assertion for 'tex_bibliography__citeproc' failed`; ubuntu leg of a run whose macOS leg failed on CTAN |
| 48335319373 | 1 | (macos-latest) | `andrew/book-citation-details` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48335319373 | 1 | (ubuntu-latest) | `andrew/book-citation-details` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48335319373 | 2 | (ubuntu-latest) | `andrew/book-citation-details` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 47910840077 | final | (macos-latest) | `andrew/revealjs-default-line-numbers` | own | `quarto-lsp-core` `types::tests::code_legend_covers_render_css` | `code_legend_covers_render_css` fails on both OSes (0.05 s / 0.007 s) |
| 47910840077 | final | (ubuntu-latest) | `andrew/revealjs-default-line-numbers` | own | `quarto-lsp-core` `types::tests::code_legend_covers_render_css` | same test, same push |
| 47927575425 | final | (macos-latest) | `andrew/revealjs-default-line-numbers` | own | `quarto-lsp-core` `types::tests::code_legend_covers_render_css` | same test, next push |
| 47927575425 | final | (ubuntu-latest) | `andrew/revealjs-default-line-numbers` | own | `quarto-lsp-core` `types::tests::code_legend_covers_render_css` | same test, next push |
| 48097645273 | final | (macos-latest) | `andrew/revealjs-default-line-numbers` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |
| 47887780783 | final | (macos-latest) | `bugfix/bd-0yeuo63t-lua-warn-leading-newline` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47888590448 | final | (macos-latest) | `bugfix/bd-1wo4ozcl-environment-title-params` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47888590448 | final | (ubuntu-latest) | `bugfix/bd-1wo4ozcl-environment-title-params` | own | `pandoc_request_prepare::docx_request_matches_the_recorded_native_run` | `pandoc_request_prepare.rs:454`: `callouts: QUARTO_FILTER_PARAMS` left differs from right |
| 48064359372 | final | (macos-latest) | `bugfix/bd-1wo4ozcl-environment-title-params` | infra-ctan | `tex_goldens::corpus::every_document_renders_as_tex_with_its_markers` | `network gate: mirror.math.princeton.edu:443 is not reachable` |
| 48386178282 | 1 | (ubuntu-latest) | `bugfix/bd-245wko5r-empty-brace-warning` | flaky-tex-undump | `tex_matrix::svg_converts_with_rsvg_and_leaves_no_file_beside_the_source` | `Could not undump 1 4-byte item(s): .` |
| 48386178282 | final | (ubuntu-latest) | `bugfix/bd-245wko5r-empty-brace-warning` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): .` |
| 48437100874 | 1 | (ubuntu-latest) | `bugfix/bd-245wko5r-empty-brace-warning` | flaky-jupyter | `engine_output_parity::parity_dependent_cells` | `Connect timed out after 30s` (`failed to create shell socket`); same SHA passed on attempt 2 |
| 48104734550 | final | (macos-latest) | `bugfix/bd-4wayz0sf-callout-prefix-div-crash` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |
| 48193296081 | final | (ubuntu-latest) | `bugfix/bd-4wayz0sf-callout-prefix-div-crash` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): .` |
| 48209106072 | 1 | (macos-latest) | `bugfix/bd-4wayz0sf-callout-prefix-div-crash` | flaky-tex | `tex_matrix::a_context_document_compiles_to_a_pdf` | `Q-28-6 ConTeXt compilation failed`, `mtx-context | fatal error`; same SHA passed on attempt 2 |
| 48320752195 | 1 | (macos-latest) | `bugfix/bd-7n78t38x-html-text-variation-selector` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::callouts_with_figures_build` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48320752195 | 1 | (ubuntu-latest) | `bugfix/bd-7n78t38x-html-text-variation-selector` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 47886794104 | final | (macos-latest) | `bugfix/bd-8yg2y8ql-naked-attr-leading-punct` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47896370402 | final | (macos-latest) | `bugfix/bd-dik819zp-syntax-highlighting` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 48102579070 | final | (macos-latest) | `bugfix/bd-dvn0ol9k-empty-blocks-shortcode` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |
| 48333237459 | final | (macos-latest) | `bugfix/bd-f7fv29ky-code-summary-markdown` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48333237459 | final | (ubuntu-latest) | `bugfix/bd-f7fv29ky-code-summary-markdown` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48417284594 | final | (ubuntu-latest) | `bugfix/bd-f7fv29ky-code-summary-markdown` | flaky-jupyter | `convert_positron_cli::runs_the_engine_when_there_is_no_record_and_the_document_has_no_record_true` | `Connect timed out after 30s` (`failed to create shell socket`) |
| 48381942284 | 1 | (macos-latest) | `bugfix/bd-htm7qhfv-q232-block-start` | flaky-tex | `tex_matrix::a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone` | `Q-28-6`, `The engine exited with status 1`; same SHA passed on attempt 2 |
| 48276854867 | final | (macos-latest) | `bugfix/bd-ilue4z3m-virtualfilesystemclearpreservingprefix-compares-string-prefixes` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48276854867 | final | (ubuntu-latest) | `bugfix/bd-ilue4z3m-virtualfilesystemclearpreservingprefix-compares-string-prefixes` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48100069986 | final | (macos-latest) | `bugfix/bd-teame0rv-jupyter-hang-windows` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |
| 47896183738 | final | (macos-latest) | `bugfix/issue-1473` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47896244256 | final | (macos-latest) | `bugfix/issue-1474` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 48169691445 | 1 | (ubuntu-latest) | `ci/smoke-all-doc-retry` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): <fd:3>: invalid stored block lengths.` |
| 48127451500 | cancelled | (ubuntu-latest) | `ci/tex-tlmgr-cache` | own | `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` `tex_matrix::callouts_with_figures_build` | `Q-28-11` on branch `ci/tex-tlmgr-cache` (run cancelled by the next push) |
| 48140940020 | final | (macos-latest) | `ci/tex-tlmgr-cache` | own | `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` `tex_matrix::callouts_with_figures_build` | same branch, `Q-28-11` on 88 documents |
| 48140940020 | final | (ubuntu-latest) | `ci/tex-tlmgr-cache` | own | `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` `tex_matrix::callouts_with_figures_build` | `Q-28-11 package installation failed`, `tcolorbox.sty not found`; branch `ci/tex-tlmgr-cache` |
| 48173189818 | cancelled | (ubuntu-latest) | `ci/tex-tlmgr-cache` | own | `tex_goldens::knitr::knitr_pdf` | `Q-28-11 package installation failed` on branch `ci/tex-tlmgr-cache` (run cancelled) |
| 48189894376 | final | (macos-latest) | `ci/tex-tlmgr-cache` | own | `tex_matrix::tex_mutates_tree::the_auto_install_recovery_fixture_builds_after_packages_are_removed` | `Q-28-11` in the auto-install fixture; branch `ci/tex-tlmgr-cache` |
| 48189894376 | final | (ubuntu-latest) | `ci/tex-tlmgr-cache` | own | `tex_matrix::tex_mutates_tree::the_auto_install_recovery_fixture_builds_after_packages_are_removed` | same, ubuntu |
| 48339967065 | final | (macos-latest) | `feature/bd-dzurtrew-call-test-json` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48339967065 | final | (ubuntu-latest) | `feature/bd-dzurtrew-call-test-json` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48332586736 | final | (macos-latest) | `feature/bd-ijnnztu0-ci-speed-research` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48332586736 | final | (ubuntu-latest) | `feature/bd-ijnnztu0-ci-speed-research` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48332532690 | final | (macos-latest) | `feature/bd-q3t4uecw-ci-build-hub-client` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48332532690 | final | (ubuntu-latest) | `feature/bd-q3t4uecw-ci-build-hub-client` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48332556814 | final | (macos-latest) | `feature/bd-tkd3yg6p-nextest-priority` | infra-ctan | `tex_matrix::callouts_with_figures_build` | `tlmgr: main database ... is not signed`; test ran far past its expected 90 s |
| 48332556814 | final | (ubuntu-latest) | `feature/bd-tkd3yg6p-nextest-priority` | infra-ctan | `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | test ran 4349 s; no tlmgr error line in this job (macOS twin 148404713601 shows `main database ... not signed`): mirror hang, inferred |
| 48336058181 | final | (macos-latest) | `feature/bd-w2ktq4ms-ci-opt-level` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48336058181 | final | (ubuntu-latest) | `feature/bd-w2ktq4ms-ci-opt-level` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 47838269306 | final | (macos-latest) | `feature/docx-book-output` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47838269306 | final | (ubuntu-latest) | `feature/docx-book-output` | own | `recordings::every_recording_has_a_complete_manifest` | `recordings.rs:29`: `callouts-docx manifest is stale` |
| 47876580136 | final | (macos-latest) | `feature/docx-book-output` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 48070557364 | cancelled | (ubuntu-latest) | `feature/hub-prompt-disk-writes` | own-rustfmt | step `Rustfmt (check)` | `Diff in crates/quarto-hub/tests/integration/disk_writes.rs:91:` in Rustfmt (check) |
| 48090922179 | final | (macos-latest) | `feature/hub-prompt-disk-writes` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |
| 48090922179 | final | (ubuntu-latest) | `feature/hub-prompt-disk-writes` | infra-ctan | `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48167486504 | final | (macos-latest) | `feature/hub-prompt-disk-writes` | flaky-tex | `tex_matrix::pdf_engine_after_the_double_dash_selects_the_engine` | `module 'lualatexquotejobname.lua' not found` (`kpse lua searcher`) |
| 48167486504 | final | (ubuntu-latest) | `feature/hub-prompt-disk-writes` | flaky-tex-undump | `tex_matrix::margin_citations_build_under_each_cite_method` | `Could not undump 1 4-byte item(s): .` |
| 47939796006 | final | (ubuntu-latest) | `feature/hub-sync-connect` | own-rustfmt | step `Rustfmt (check)` | `Diff in crates/quarto/src/commands/hub.rs:192:` in Rustfmt (check) |
| 48064864623 | final | (macos-latest) | `feature/hub-sync-connect` | infra-ctan | `tex_matrix::pdf_standard_environment_variable_reaches_the_tex` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48064864623 | final | (ubuntu-latest) | `feature/hub-sync-connect` | own-rustfmt | step `Rustfmt (check)` | `Diff in crates/quarto-hub/src/connect.rs:600:` in Rustfmt (check) |
| 48125892827 | final | (macos-latest) | `feature/hub-sync-connect` | unknown | `tex_matrix::a_beamer_document_compiles_to_a_pdf` | `Q-28-6 LaTeX compilation failed`; no TeX log in the job log or in artifact `tex-failures-macos-latest-1` |
| 48309251208 | final | (macos-latest) | `feature/hub-sync-connect` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48309251208 | final | (ubuntu-latest) | `feature/hub-sync-connect` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 47883980992 | final | (macos-latest) | `feature/snyk-report-skill` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47854210372 | final | (macos-latest) | `feature/tex-output` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47854210372 | final | (ubuntu-latest) | `feature/tex-output` | own | `format_resolution_cli::a_whole_book_render_in_latex_is_refused_and_a_chapter_is_not` | `format_resolution_cli.rs:553`: `Warning [Q-5-53]: _quarto.yml does not declare a Quarto version` |
| 47886175717 | final | (macos-latest) | `feature/tex-output` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 47886175717 | final | (ubuntu-latest) | `feature/tex-output` | own | `tex_matrix::a_book_with_pdf_fails_as_a_whole_and_a_chapter_builds_alone` | `tex_matrix.rs:692`: same `Q-5-53` warning |
| 47923383018 | final | (macos-latest) | `feature/tex-output` | own | `smoke_all::smoke_all` | smoke_all: `code-annote-latex.qmd: Q-18-3 Engine Runtime Not Found` (`julia`), the same in TRY 1-3 |
| 47923383018 | final | (ubuntu-latest) | `feature/tex-output` | own | `smoke_all::smoke_all` | same, TRY 1-3 each 609-732 s |
| 47967543890 | final | (ubuntu-latest) | `feature/tex-output` | flaky-tex-undump | `tex_matrix::svg_converts_with_rsvg_and_leaves_no_file_beside_the_source` | `Could not undump 1 4-byte item(s): .` |
| 48305986277 | final | (macos-latest) | `release/v2.0.51` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 48305986277 | final | (ubuntu-latest) | `release/v2.0.51` | infra-ctan | `smoke_all::smoke_all` `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` | `TLPDB::_install_data: downloading did not succeed` (princeton mirror) |
| 47820214047 | final | (macos-latest) | `restore-auth-gate-local-editor` | homebrew-minisign | `bootstrap_sh::checksum_sidecar_file_is_used_automatically` `bootstrap_sh::creates_dest_directory_if_missing` | `no signature (.minisig) available ... refusing to install` after `download failed; retrying (3/3)` |
| 48098329636 | final | (macos-latest) | `seed-build-skills` | infra-ctan | step `Set up TeX` | `TLPDB::from_file could not get texlive.tlpdb` in Set up TeX |

## Recommendation

What each class says to do. Minute figures are wall minutes of CI; "rerun" is the cost of the full rerun a red job forces, taken as 75 minutes (**Estimate**, from the 57-90 minute green jobs in `2026-12-09-ci-speed.md`).

- **Homebrew `minisign` (9 attempts, 454 minutes to red): nothing more.** Fixed by #1491 on 2026-12-07; no `bootstrap_sh` failure in a run created later (**Measured**, 124 runs created after the merge).
- **CTAN mirror (20 attempts, 2478 minutes to red, 57% of the 4330): nothing more, watch.** #1511 (fallback mirror, per-download limits, ten-minute TeX test timeout) is merged. No CTAN failure among the 37 runs created after it (**Measured**, thin); the one later CTAN failure is a rerun of a pre-fix SHA (149364684711). Retries would not have helped: the tests hung for minutes (up to 4349 s in job 148404713510) and a retry adds time.
- **Own change (14 attempts, 862 minutes): CI doing its job, no retry or config change.** Three of them are `Rustfmt (check)` failures found 17 to 27 minutes into the job (147050009555, 147472120247; the third was cancelled); the fast lint lane (bd-ld8y3i0d) would show them in a few minutes. The `smoke_all` failure in 47923383018 ran three tries of about 10 minutes each (TRY 1-3) on a deterministic missing-`julia` fixture, about 20 minutes beyond the first try (**Measured**, 732, 611 and 609 s in job 146994535948). That `smoke_all` retry is not what `.config/nextest.toml` documents at HEAD (it says `smoke_all` has no whole-test retry); where it came from on that branch is **Unverified**.
- **Flaky (10 attempts, 458 minutes to red):**
  - **Fix the TeX `Could not undump` flake** (bd-s6t07e2s): 6 of the 11 flaky jobs, in 5 runs on 5 branches, always within 54 s of the test start, always `margin_citations_build_under_each_cite_method` or `svg_converts_with_rsvg_and_leaves_no_file_beside_the_source`. Same SHA: one rerun passed (48169691445), one failed twice (48386178282). A retry of the test would rescue the first kind and not the second, so retries are a backstop, not the fix. Its cause is open.
  - **Add retries for the Jupyter-timeout tests the name filter misses** (bd-rmgj9a6z): `convert_positron_cli::...` (148708747600) and `engine_output_parity::parity_dependent_cells` (148778688082) fail with the same `failed to create shell socket: Connect timed out after 30s` that the `jupyter` filter already retries. The parity test passed on a rerun of the same SHA.
  - **TeX tests, other (3 jobs, 3 tests):** `a_context_document_compiles_to_a_pdf` and `a_book_with_pdf_builds_as_a_whole_and_a_chapter_builds_alone` passed on the rerun of the same SHA; `pdf_engine_after_the_double_dash_selects_the_engine` failed once with a missing `lualatexquotejobname.lua`. Three different tests and causes, one occurrence each: no action; add `retries = 1` for the `tex_(matrix|engines|goldens)` modules only if the undump flake is still open after its own fix.
- **Unknown (1):** the beamer failure (job 147688651582) has no log; no action.

Minutes saved per PR (**Estimate**, **Unverified**): if retries absorbed all 10 flaky attempts, 10 reruns of 75 minutes over the 57 branches with a run in the window is about 13 minutes per PR; if they absorbed only the Jupyter-name extension (2 attempts), about 3 minutes per PR; if only the undump cases that passed on the same SHA (1 of 6 observed, 1 of 2 with a same-SHA rerun), under 2 minutes per PR. The fix for the undump flake, if it removes all 6 undump attempts, is worth about 8 minutes per PR (6 x 75 / 57) by the same arithmetic. The infra classes would have cost 29 attempts; with both causes fixed they are worth nothing more, and their absence from the 37 post-#1511 runs is the only measured check.

## Follow-up

Strands: bd-s6t07e2s (undump flake) and bd-rmgj9a6z (Jupyter-timeout tests outside the retry filter) already exist; this note adds job ids to both. Open: the cause of the three single TeX flakes and of the beamer failure, which need the TeX log of each job (`tex-failures-*` artifacts only hold `smoke_all` fixtures today).
