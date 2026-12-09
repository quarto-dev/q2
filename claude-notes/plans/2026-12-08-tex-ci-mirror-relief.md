---
title: 'TeX in CI: stop depending on one CTAN mirror'
date: 2026-12-08
description: 'Short-term relief for the red test suite after the TeX merge (bounded downloads, mirror fallback, network tests off the PR path), then a durable fix that takes CTAN out of PR CI.'
status: in-progress  # phase 1 (bd-eo2yetnp) in progress; phase 2 is bd-5ao4abw6
braid:
  strand: bd-eo2yetnp
  priority: P0
  labels: [ci, tex]
---

Strands: bd-eo2yetnp (phase 1, this branch), bd-5ao4abw6 (phase 2,
follow-up, `discovered-from` bd-eo2yetnp).

## Overview

Since TeX output merged (`eadad91be`), `test-suite.yml` has been red on
`main` and on many PRs. Every failure traces back to `tlmgr` being unable to
download from the one package repository we pin,
`https://mirror.math.princeton.edu/pub/CTAN/systems/texlive/tlnet`. The
mirror answers in about 0.1 s from a developer machine, so the failures are
intermittent or specific to GitHub's runners. Either way, the suite should
not depend on one university mirror being up.

The work comes in two phases:

1. **Relief (this PR, bd-eo2yetnp).** Bound how long a failed download can
   take. Fall back to a second mirror when installing TeX. Move the tests
   that need the network off the PR path to a scheduled run. Goal: main is
   green again and a mirror outage costs minutes, not hours.
2. **Durable fix (follow-up, bd-5ao4abw6).** Remove CTAN from the PR path
   entirely: a complete package list, a prebuilt TinyTeX tree published as a
   release asset, a local `tlmgr` repository for the auto-install tests, and
   an Actions cache budget that stops evicting the TeX cache.

## Evidence

The failing runs and what each shows:

| Run | Leg | What failed |
|---|---|---|
| 48100479244 (main, `febe34808`) | macOS | `Set up TeX`: cache miss, `tlmgr update --self` hung 14 min, then `TLPDB::from_file could not get texlive.tlpdb` |
| 48100479244 | Ubuntu | `smoke_all`: `tex/new/pdf-callout-order-latex.qmd` took 4,649 s; `citation-margin-natbib.qmd` failed installing `marginfix` (Q-28-11); `tex_matrix::callouts_with_figures_build` failed at 4,577 s |
| 48090922179 (PR) | Ubuntu | `tex_matrix::a_subfolder_document_builds_its_image_and_bibliography_in_place` failed after **7,114 s**: "could not install `natbib`: the download from the repository failed" |
| 48099822352 (dispatch) | Windows | `Set up TeX`: three `could not get texlive.tlpdb` failures, about 10 min apart |
| 48061157930 (main, `eadad91be`) | macOS | `tex_goldens::corpus::every_document_renders_as_tex_with_its_markers`: "network gate: mirror.math.princeton.edu:443 is not reachable (QUARTO_REQUIRE_TEX=1 requires it)" |
| 48064804619 (main, `d45b3d54c`) | macOS | `tex_matrix::tex_mutates_tree::a_custom_index_command_is_installed_and_builds`: `sansmath.tar.xz` download failed |

Two failure modes:

1. **TeX setup fails on a cache miss.** The TinyTeX cache is keyed per OS and
   saved only after a fresh install. The repository's Actions cache holds
   10.5 GB in 20 entries, over the 10 GB limit; each Rust cache is about
   1.5 GB, and each PR adds its own. The macOS TinyTeX cache saved on `main`
   at 12:42 was evicted by 16:05. Each miss reinstalls from the mirror.
2. **Tests download packages at render time.** `.github/tinytex-packages.txt`
   is small on purpose, so many fixtures depend on q2's on-demand install
   (`natbib`, `marginfix`, `tcolorbox`, `environ`, `trimspaces`, `listings`,
   `sansmath`, ...). When the mirror stalls, a download does not fail fast: it
   hangs for over an hour before the render reports Q-28-11, and nextest has
   no timeout for these tests.

## Phase 1: relief (bd-eo2yetnp)

### D1. Find where the hours go

Before changing anything, reproduce the hang locally against a repository
that accepts connections and never answers. A small local HTTP server that
holds each request open works for this. That makes the bad behavior a
mechanical test, and it answers the questions the fix depends on:

- [x] Write the reproduction. A local server that answers every request with
  a 100 MB `Content-Length` and then trickles one byte every 10 s stands in for
  the repository, and `tlmgr --repository http://127.0.0.1:<port>/tlnet update --list`
  runs against it. That is the same `TLPDB::from_file` download that failed in
  `Set up TeX`, and the same `download_file` path the on-demand installs use. With
  the default downloaders it was **still hanging when killed at 300 s**. (The
  script lived in the session scratchpad; the numbers are recorded here and in
  the action's comment.)
- [x] Find the downloader. `tlmgr` (TeX Live's `TLUtils::download_file`) tries
  LWP, then curl, then wget. LWP has a 30 s *idle* timeout. The curl fallback
  has `--connect-timeout 30 --retry 4` and **no `--max-time` or speed limit**,
  so a server that accepts the connection and then stalls or trickles holds it
  indefinitely. With `TL_DOWNLOAD_PROGRAM` set, `tlmgr` uses only that program
  with `TL_DOWNLOAD_ARGS`. With curl and
  `--speed-limit 1024 --speed-time 30 --max-time 300 --retry 2`, the
  reproduction fails in 128 s with the same `could not get texlive.tlpdb`
  message CI shows. Against the real Princeton mirror, `update --list` still
  succeeds in 2 s.
- [x] `ctx.tex_deadline` is `None` on the CLI render path
  (`render.rs`, `render_to_file.rs`), so q2 itself puts no time limit on
  `tlmgr install` during a render. The CI fix below does not depend on it.
  Whether q2 should bound downloads for users (a default deadline, or setting
  the downloader variables when it spawns `tlmgr`) is a product question,
  filed separately as bd-s5jiuqsf rather than decided in this PR.

### D2. Bound download time (tests)

- [x] Cap downloads in CI. A first step in `setup-tex` exports
  `TL_DOWNLOAD_PROGRAM=curl` and the bounded `TL_DOWNLOAD_ARGS` to
  `$GITHUB_ENV`, so the cap covers the install and every test's on-demand
  install for the rest of the job. `tinytex-rs` passes the environment through
  to `tlmgr` (it sets variables, never clears them). No q2 code change.
- [x] Add a nextest `slow-timeout` override (`.config/nextest.toml`): 60 s
  periods, terminated after 10 (ten minutes), for `tex_matrix`, `tex_goldens`,
  `tex_engines` and `tex_install_guide` (158 tests). Healthy CI runs of these
  take at most about 90 s. `smoke_all` is left out (one test, about 20 minutes).

### D3. Mirror fallback in `setup-tex`

- [x] Bound the setup's `tlmgr` calls. D2's downloader variables apply to the
  setup step too. They are not enough on their own: `tlmgr install` moves on
  after a failed package, so a primary that stalls on every archive still holds
  the step for hours. See [Takeover](#takeover) T3.
- [x] Retry from the fallback mirror. `install_from <repo>` runs
  `option repository`, `update --self`, `install` and `verify-packages.sh`
  against one repository. When the primary fails, the step runs it again
  against `TINYTEX_FALLBACK_REPOSITORY`
  (`https://mirrors.rit.edu/CTAN/systems/texlive/tlnet`; its
  `texlive.tlpdb.sha512` matched Princeton's on 2026-12-08), then sets the
  tree's repository back to the primary. Checked locally with a stub `tlmgr`:
  primary fails and fallback succeeds → the step passes and the repository ends
  on the primary; both fail → the step exits 1 with an error naming both.
- [x] A tree installed from the fallback is saved under the primary's cache
  key. Both mirrors serve the same release, and `verify-packages.sh` checks the
  result either way.
- [x] Lint: `tinytex-pin-agreement` now requires `TINYTEX_FALLBACK_REPOSITORY`
  in both workflows and a `Fallback package repository:` line in
  `dev-docs/tex.md`, all equal, not a redirector, and not equal to the primary
  (five new tests in `crates/xtask/src/lint/tex_pin.rs`, written first and
  seen failing). `dev-docs/tex.md` documents the fallback and the download bound.

### E1. Network-dependent tests off the PR path

The network gate exists today only in the `tex_goldens` corpus
(`network_closed()` in `crates/quarto-core/tests/integration/tex_goldens/mod.rs`).
Under `QUARTO_REQUIRE_TEX=1` it panics instead of skipping. Most fixtures
that depend on the network do not declare it at all: they just call
`tlmgr install` mid-render.

- [x] **Census** (2026-12-08, macOS). Built a tree the way CI does
  (TinyTeX-0 `v2026.12` and `.github/tinytex-packages.txt`), pointed its
  repository at `http://127.0.0.1:9/tlnet`, and ran the four TeX modules and
  `smoke_all` in a `cargo xtask tex-sandbox` copy. Result: 159 tests run,
  13 failed, all through on-demand installs, except one local biber fault.
  - `tex_matrix`: `margin_content_builds` (`sidenotes.sty`),
    `a_subfolder_document_builds_its_image_and_bibliography_in_place`,
    `margin_citations_build_under_each_cite_method` and
    `natbib_and_citeproc_bibliographies_print_the_references` (`natbib.sty`),
    `callouts_with_figures_build` (`tcolorbox.sty`), `code_annotations_build`
    (`fancyvrb.sty`). `pdf_standard_environment_variable_reaches_the_tex`
    failed on the local biber (a PAR `DateTime` fault), not on the network.
  - `tex_matrix::tex_mutates_tree`: all four tests. They install on purpose.
  - `tex_goldens::knitr::jupyter_pdf` (the package search). The other
    network-dependent corpus fixtures already declare the `network` gate, and
    they skipped.
  - `smoke_all`: 44 fixtures under `tex/` (callouts, margin and column layout,
    citations, listings, pdf-standard, ...).

  Then the same run, excluding `tex_mutates_tree`, against the real mirror
  directly on that tree, diffing `tlmgr info --list --only-installed` before
  and after. Everything passed except five `pdf-standard/ua-*` fixtures that
  need `rsvg-convert`, which is not installed on the census machine. The run
  installed **28 packages**: `animate babel-english changepage colorprofiles
  ctablestack environ fancyvrb fontawesome5 framed grfext grffile
  hyphen-english listings luatexbase marginfix marginnote media9 natbib
  oberdiek ocgx2 pdfcol pdflscape selnolig sidenotes tcolorbox tikzfill
  trimspaces zref`.

  **Consequence for E1.** Gating these tests would take about 51 tests off
  PRs and touch three harnesses (smoke-all specs, `tex_matrix`, the
  `tex_goldens` corpus). Adding the 28 packages to the list removes the network
  from all of them. Only the deliberate auto-install tests
  (`tex_mutates_tree`, plus the corpus fixtures already gated) would still need
  the network. `fontawesome5` needs care: the auto-install fixtures expect a
  tree without it (see the list's header comment).
- [x] **Decision (user, 2026-12-08): install the packages instead of gating
  the ~51 tests.** `.github/tinytex-packages.txt` gains the 28 packages (60 →
  61 names with `fontawesome5`; see below). That pulls part of phase 2's "A"
  forward. Only the deliberate auto-install tests take the network gate.
- [x] `fontawesome5`: the callout tests load it, and the census only missed
  that because an earlier test in the same run had installed it. The
  auto-install fixtures `all.qmd` and `babel.qmd` need to start without it. New
  `Sandbox::remove_packages` and `Sandbox::is_installed`
  (`crates/quarto-test/src/tex_sandbox.rs`, local `tlmgr` calls only). The two
  tests go through `build_after_removing`, which removes the package, asserts
  that it is gone, builds, and asserts that the render installed it again. This
  is what the package list's header already claimed the fixtures did (it was
  not implemented).
- [x] Split "TeX is required" from "the network is required". New module
  `quarto_test::network`: `network_closed`, the pure `network_closed_in`,
  `install_endpoint` and `repository_endpoint` (moved from `tex_goldens`), and
  `install_network_or_skip`. New `skip_ledger::skip_network`: it ledgers
  `gate=network` and fails only under `QUARTO_REQUIRE_NETWORK=1`. Callers:
  `tex_goldens::skip_for` and `network_closed`, `tex_matrix::network_open` (the
  remote image), and the four `tex_mutates_tree` tests, which take the gate
  before the sandbox gate. Tests written first and seen failing: two in
  `skip_ledger.rs`, four in `network.rs`, and in `tex_goldens/layout.rs`
  `a_closed_network_fails_under_require_network` (renamed from
  `..._require_tex`) and the new `a_closed_network_only_skips_under_require_tex`.
- [x] `check-skip-ledger` takes `--allowlist` more than once (`merge_allowlists`;
  a gate in two lists is an error). Push and PR runs add
  `.github/skip-ledger-allowlist-pr.txt`, which permits only `network`. Three
  new tests. I wrote these tests together with the implementation, so I did not
  see them fail first.
- [x] `test-suite.yml`: a daily `schedule` (09:30 UTC, after the 08:00
  nightly), a `network` dispatch input, and a workflow-level
  `NETWORK_TESTS` (`1` on schedule or `network: true`). The test step sets
  `QUARTO_NO_NETWORK=1` when it is not `1`, and `QUARTO_REQUIRE_NETWORK` to it.
  The ledger check adds the PR allowlist when it is not `1`.
- [ ] A red scheduled run is noticed. `red-main.yml` watches `schedule` runs
  on main, but its filing job runs with `DRY_RUN=1` for every `workflow_run`
  until its rollout ends, so it files nothing yet.
- [x] `cargo xtask verify` is unchanged. It sets `QUARTO_REQUIRE_TEX=1` only,
  so locally the network tests run when the network is up and skip otherwise,
  and neither case fails.

### E2. Keep the PR legs that need the mirror from failing on it

D3 handles a cache miss in `Set up TeX`. Without the network tests (E1), a PR
leg contacts CTAN only when that cache misses.

- [x] Locally, the PR configuration makes no request to CTAN at test time. The
  setup: a tree built from the new list, its repository pointed at
  `http://127.0.0.1:9/tlnet`, `QUARTO_NO_NETWORK=1`, and a `tex-sandbox` copy.
  The four TeX modules and `smoke_all` pass, except failures that need tools
  this machine lacks (`rsvg-convert` for five `pdf-standard/ua-*` fixtures and
  one golden; a broken local biber). The ledger shows seven
  `gate=network` skips, from the mutating tests and the already gated corpus
  fixtures. The scheduled configuration (real mirror,
  `QUARTO_REQUIRE_NETWORK=1`, sandbox) passes all four `tex_mutates_tree` tests,
  including the `fontawesome5` remove-and-reinstall assertions.
- [x] Confirmed on CI (PR #1511, run 48176375788). The PR run's test step
  downloads no package archive from the mirror, and its skip ledger records
  9 skips on each leg (the 7 `network` skips plus 2 existing ones), all
  permitted.

### Phase 1 verification

- [x] The D1 reproduction (run by hand, recorded above) fails within the
  bound: 128 s, against a hang still running when killed at 300 s.
- [x] `cargo xtask lint` passes. `cargo nextest run -p quarto-test -p xtask`
  passes (550 tests), as does `tex_goldens` (120). `cargo clippy -p quarto-test -p xtask -p quarto
  -p quarto-core --all-targets -D warnings` is clean.
- [ ] Windows cross-check: `cargo clippy --target x86_64-pc-windows-msvc`
  cannot build `tree-sitter` and `wasmtime` (C) from macOS, which is the known
  limitation. The changes add no platform-specific API, and the
  `tex_mutates_tree` tests skip on Windows (sandbox gate).
- [x] Locally, after installing `librsvg`: `cargo nextest run --workspace
  --no-fail-fast` with `QUARTO_REQUIRE_TEX=1` passes 22,008 of 22,014 tests.
  The six failures need tools that machine lacks, all of which CI provides or
  does not run: `tectonic` (2), ConTeXt (3), and R's `gifski` (1). `cargo xtask
  verify --skip-hub-build` stops at the first of them (fail-fast).
- [x] CI on PR #1511. PR runs 48176375788 and 48207229612 (heads since
  rebased away) are green on Ubuntu and macOS.
  - The first `network: true` dispatch (48176375617) failed one test on both
    legs: `render_gates_skip_when_the_tool_or_network_is_absent`'s child
    inherited `QUARTO_REQUIRE_NETWORK=1`. Fixed in `8e7b6d5b5`, reproduced
    locally first.
  - The second dispatch (48199961373, on the fix) is green on both legs, in
    57 min on Ubuntu and 1 h 52 min on macOS. Its strict skip ledger recorded
    2 skips (existing gates, no `network`), so the auto-install tests ran
    against the real mirror. Both legs installed from Princeton without
    needing the fallback.
  - A TS Test Suite failure on an earlier head was a `wasm-opt` bus error on
    the macOS runner, unrelated to this change; the suite passed on the next.
- [x] Phase 2's cache item has partly landed separately: #1513 makes only
  `main` save the Rust caches.

### Takeover (2026-12-09) {#takeover}

On 2026-12-09 Princeton stopped answering (a request for
`tlpkg/texlive.tlpdb.sha512` timed out after 20-30 s all day), and every Linux
and macOS run of `test-suite.yml` without this branch stalled in the TeX tests.
A review of the branch found the gaps below, fixed in one commit each.

- [x] T1. Primary mirror `https://tlnet.yihui.org`, TinyTeX's default: one
  origin that syncs from CTAN daily, behind Cloudflare's CDN. RIT stays the
  fallback. `tlmgr` reads it (`info --only-remote sansmath` with the job's
  downloader variables); a full install is first tested by CI, since the cache
  key includes the repository.
- [x] T2. The sandbox's `env_clear()` dropped `TL_DOWNLOAD_*`, so the four
  `tex_mutates_tree` tests, the only downloads on a network run, had no
  download bound. `Sandbox::command` now passes them (`DOWNLOAD_ENV`). The curl
  cap drops to `--max-time 180`, so three attempts at one file take at most
  about 550 s from the start of that download. The 600 s nextest kill counts
  the whole test, setup included, and an install can hit several slow files
  (`tlmgr` tries `texlive.tlpdb.xz`, then `texlive.tlpdb`), so a test can still
  end in the kill, a timeout instead of the install's error. Left as is: the
  test fails either way, and a deadline per install is more machinery than that
  message is worth.
- [x] T3. `install-packages.sh` (moved out of the action, tested in
  `crates/xtask/src/setup_tex_install.rs`) runs each attempt, primary then
  fallback, in its own process group with a 1200 s budget. No budget on Windows.
- [x] T4. A network run (schedule, or `network: true` without a `filter`)
  runs the network-dependent tests (`NETWORK_FILTER`); the golden corpus
  module runs whole, its offline checks included.
- [x] T6. `knitr-pdf.qmd` no longer takes the `network` gate: its packages
  (`animate`, `media9`, `ocgx2`) are on the list since E1, and with push and
  PR runs closing the gate, the gate took the knitr PDF golden off PRs. The
  census never rendered it offline (it skipped on the gate). A PR run does not
  prove it either: the gate is closed but the mirror is still reachable, so a
  missing package would install on demand. Phase 2's check for on-demand
  installs outside `tex_mutates_tree` is what keeps it honest.
- [x] T5. The lint compares the fallback's host with the primary's, not the
  whole URL.
- [ ] CI on the takeover head: lint, clippy (Linux, macOS, Windows), the new
  xtask and quarto-test tests, and a TinyTeX install from `tlnet.yihui.org`.
  The new tests are unix-only and were not run on the Windows machine that
  wrote them.
- [ ] A `network: true` dispatch on the takeover head: the filter selects the
  network tests, and the auto-install tests pass against `tlnet.yihui.org`.

Reviewed and left as is: the network gate runs before the sandbox gate, so push
and PR runs skip without building a sandbox copy; and `install_endpoint()`
reads one local file even when `QUARTO_NO_NETWORK=1` closes the gate.

## Phase 2: take CTAN off the PR path (bd-5ao4abw6)

Planned in detail once phase 1 lands. In outline:

- **Complete package list.** Install every package the fixtures need in the
  TeX setup step (starting from E1's census). Then add a CI check that fails
  when anything outside `tex_mutates_tree` triggers an on-demand install, so
  the list cannot drift.
- **Local `tlmgr` repository.** Point the `tex_mutates_tree` auto-install
  tests at a `file://` repository holding only the archives they install
  (`sansmath`, `fontawesome5`, `xindy`, `makeindex`). q2 already supports
  choosing a repository through `latex-tlmgr-opts`. With that, the tests
  exercise the real `tlmgr install` path with no network.
- **Prebuilt TinyTeX tree.** A separate workflow, run by hand or on a
  schedule, builds the tree for each OS and publishes it as a checksummed
  GitHub release asset (for example a `tinytex-ci-v2026.12` tag).
  `setup-tex` downloads that asset instead of installing, so cache eviction
  can no longer send a PR to CTAN. Because TeX Live 2026 freezes at the 2027
  release, the asset rarely needs rebuilding.
- **Actions cache budget.** Stop the eviction that hurts every cache, not only
  TeX. Options: save Rust caches only from `main` (PRs restore but do not
  save), slim them down, or raise the repository's cache limit if the
  organization's plan allows paid storage above 10 GB.

Out of scope for both phases: turning the TeX tests off in CI. That stays the
last resort if phase 2 proves impractical.
