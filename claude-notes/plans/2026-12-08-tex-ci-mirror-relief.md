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

- [ ] Write the reproduction: a test helper serving a "black-hole" repository,
  and a render of a fixture that needs one missing package with the tree's
  repository pointed at it (in a `tex_mutates_tree` sandbox, so the shared
  tree is untouched). Record the time to fail.
- [ ] Determine which downloader `tlmgr` used in the CI logs (LWP persistent
  downloads, curl or wget), how it retries, and which per-attempt timeout
  applies. Check whether `TEXLIVE_DOWNLOADER`, `TL_DOWNLOAD_PROGRAM` and
  `TL_DOWNLOAD_ARGS` can cap it.
- [ ] Determine whether `ctx.tex_deadline` (the render's TeX time budget, read
  in `tex_compile/mod.rs` and enforced by `exec_adapter.rs`) is set in the test
  paths, and whether it bounds the `tlmgr install` children as well as the
  engine runs.

### D2. Bound download time (tests)

- [ ] Cap a single package download in CI to a figure chosen from D1 (target:
  a failed install reports Q-28-11 within about two minutes, not 77). Prefer
  configuring `tlmgr` (D1's environment variables) over a q2 code change. If a
  q2 change is needed (a default TeX deadline, say), write the failing test
  first.
- [ ] Add a nextest `slow-timeout` override for the TeX test modules
  (`tex_matrix`, `tex_goldens`, `tex_engines`, `tex_install_guide`). This is
  the backstop: a hung test is killed and reported, and it can no longer hold
  the job for two hours. Leave `smoke_all` out (it runs for minutes
  legitimately), and rely on D2's per-download cap for it instead.

### D3. Mirror fallback in `setup-tex`

- [ ] Wrap `tlmgr update --self` and `tlmgr install` in
  `.github/actions/setup-tex/action.yml` in `timeout`, so a stalled mirror
  fails the attempt in minutes.
- [ ] On failure, retry the whole install from the fallback mirror already
  documented in `dev-docs/tex.md`
  (`https://mirrors.rit.edu/CTAN/systems/texlive/tlnet`). Afterwards, set
  the tree's repository back to the primary, so the tests and the cache see
  the same tree configuration whichever mirror served the install.
- [ ] Decide whether a tree installed from the fallback may be saved to the
  cache under the primary key. The cache key includes the repository. Until
  the 2027 release, TeX Live 2026 is not frozen, so the two mirrors can differ
  by a sync interval. Recommended: save it, since both mirrors serve the same
  release and `verify-packages.sh` checks the result.
- [ ] Teach the `tinytex-pin-agreement` lint and the `dev-docs/tex.md` setup
  section about the fallback URL, so the pin stays in one place.

### E1. Network-dependent tests off the PR path

The network gate exists today only in the `tex_goldens` corpus
(`network_closed()` in `crates/quarto-core/tests/integration/tex_goldens/mod.rs`).
Under `QUARTO_REQUIRE_TEX=1` it panics instead of skipping. Most fixtures
that depend on the network do not declare it at all: they just call
`tlmgr install` mid-render.

- [ ] **Census.** Run the TeX test modules and `smoke_all` with the tree's
  repository pointed at an unreachable URL (with `QUARTO_NO_NETWORK=1`). Every
  test or fixture that fails needs the network. Record the list in this plan.
  Phase 2's complete package list starts from this list too.
- [ ] Give each of them the `network` gate: manifest `gates` for corpus and
  smoke-all fixtures, a gate call for the `tex_matrix` tests.
- [ ] Split "TeX is required" from "the network is required": add
  `QUARTO_REQUIRE_NETWORK=1`. With it unset, a closed network gate skips and
  writes a ledger entry, even under `QUARTO_REQUIRE_TEX=1`. Add `gate=network`
  to `.github/skip-ledger-allowlist.txt` for PR runs only, so a skip there is
  visible but not fatal.
- [ ] Give `test-suite.yml` a scheduled trigger (daily, outside the busy
  hours). Scheduled runs set `QUARTO_REQUIRE_NETWORK=1` and run the network
  tests. Push and PR runs close the gate with `QUARTO_NO_NETWORK=1`, so they
  never touch CTAN at test time.
- [ ] Make sure a red scheduled run is noticed: check whether
  `red-main.yml` (the red-main filer) watches scheduled `test-suite` runs, and
  extend it if not.

### E2. Keep the PR legs that need the mirror from failing on it

D3 handles a cache miss in `Set up TeX`. Without the network tests (E1), a PR
leg contacts CTAN only when that cache misses.

- [ ] Confirm, after E1 and D3, that a PR run with a cache hit makes no request
  to CTAN at test time. Check by scanning the run's log for `tlmgr install`
  lines or `mirror.math.princeton.edu` (or by a test asserting that the skip
  ledger has every on-demand install accounted for).

### Phase 1 verification

- [ ] The D1 reproduction test passes: a black-holed repository fails a
  render within the bound.
- [ ] `cargo xtask lint` passes (pin agreement, CI wiring).
- [ ] `cargo xtask verify --skip-hub-build` passes locally.
- [ ] A `workflow_dispatch` run of `test-suite.yml` on this branch is green on
  Ubuntu and macOS. One dispatch with `QUARTO_REQUIRE_NETWORK=1` shows that
  the network tests still run, and pass when the mirror is healthy.
- [ ] Record the run ids and timings here.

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
