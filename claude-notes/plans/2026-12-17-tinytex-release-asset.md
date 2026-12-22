---
title: 'TinyTeX release asset for CI (bd-5ao4abw6 part B)'
date: 2026-12-17
description: 'Plan for publishing the per-OS TinyTeX tree as a checksummed release asset that setup-tex downloads when the Actions cache misses, so that once the matching asset is published a cache eviction or a pin bump does not send a PR to CTAN.'
status: draft  # plan only; nothing built. The open questions were answered on 2026-12-17 (see the end); Phase 1 has not started.
braid:
  strand: bd-5ao4abw6
  priority: P2
  labels: [ci, tex]
---

Strands: bd-5ao4abw6 (this part, B), bd-eo2yetnp (phase 1, merged), bd-46ct313y
(cache budget), epic bd-ijnnztu0. Parent plan:
`claude-notes/plans/2026-12-08-tex-ci-mirror-relief.md`, Phase 2.

## Overview

`setup-tex` (`.github/actions/setup-tex/action.yml`) restores the pinned
TinyTeX tree from an Actions cache. On a miss it downloads TinyTeX-0 from
`rstudio/tinytex-releases` and installs the 28 census packages from the CTAN
mirror through `install-packages.sh`, which retries from a second mirror. The
cache is saved right after that install. A PR that misses therefore depends on
a mirror being up, which is how the suite went red for days in December 2026.

Part B removes that dependency from the PR path: a separate workflow builds the
tree once per OS and publishes it as a checksummed GitHub release asset, and
`setup-tex` downloads the asset on a cache miss before it considers CTAN.

## Evidence: how often does the miss happen?

The priority of this work depends on that, so it was measured on 2026-12-17.

- 150 Test Suite runs from 2026-12-10 to 2026-12-17 contain 229 executions of
  the `Set up TeX` step. None ran the CTAN install: the slowest took 141 s (a
  macOS cache restore), and a CTAN install takes minutes. The two TinyTeX
  entries (Linux 139 MiB, macOS 203 MiB) are read by every run, so LRU eviction
  does not reach them; the December 9 eviction came from the release pipeline
  flooding the cache (fixed by #1532 and #1513).
- What is left is the day of a change to the key: `tinytex-version`, the
  package list (`.github/tinytex-packages.txt`, hashed into the key) or the
  repository. The first run after the change builds from CTAN, and every run
  that starts before its cache save finishes does the same. A PR that edits the
  package list also saves its entry on a PR ref no other PR can read.
- The Actions cache is still over its limit (11.6 GiB in use against the 10 GiB
  limit on 2026-12-17), so an eviction of a TinyTeX entry is possible, not impossible.

Consequence: the asset is insurance for pin and list changes and for an
eviction, not a fix for something that fails weekly. A defensible case for
lowering the strand from P1 to P2; Chris lowered it on 2026-12-17.

## Design

### D1. Asset identity

One asset per OS and architecture, named from the same inputs as the cache key:

``tinytex-ci-<os>-<arch>-<tinytex-version>-<list-hash>-<repo-hash>.tar.xz``

plus ``<same name>.sha256``. `<list-hash>` is the first 12 characters of
`hashFiles('.github/tinytex-packages.txt')`, computed by the same expression in
the build workflow and in `setup-tex`, so both agree without a lookup table.
`<repo-hash>` is the first 8 characters of the SHA-256 of the `tinytex-repository`
input (`printf %s "$repo" | shasum -a 256 | cut -c1-8`, the same line in both
places). The repository belongs in the name because it is in the cache key and in
the tree: `install-packages.sh` ends with `tlmgr option repository "$primary"`, and
the on-demand install gate in `quarto-test` reads that repository back from
`tlpkg/texlive.tlpdb`. Without it, a change of the repository alone (for example
to the frozen TeX Live archive) would miss the cache, accept the old asset, and save
a tree that still points at the old mirror under the new key. Editing the package
list or the repository changes the name, and an asset for the new inputs simply
does not exist yet (see D3). The archive format follows what is installed on
all three runners (`tar --zstd` if `zstd` is, else `xz`, as upstream TinyTeX
ships); Phase 3 decides by measuring.

Hosting: a release of this repository with the tag `tinytex-ci-<tinytex-version>`,
marked pre-release and not "latest" (`gh release create --prerelease --latest=false`)
so that nothing that looks for the latest q2 release finds it. `release.yml`
triggers on tags matching `v*`, and `tinytex-ci-*` does not match. Several
assets share one tag; a list or repository edit adds files and `--clobber` replaces
a rebuild of the same name.

### D2. Build workflow

`.github/workflows/build-tinytex-asset.yml`, `workflow_dispatch` only, inputs
`tinytex-version` (optional: an empty value resolves to the workflow's
`TINYTEX_VERSION` in the first step, checked by the lint, because the `default:` of
a dispatch input cannot read the `env` context) and `publish` (a dry run builds and uploads a workflow artifact instead). A matrix
of `ubuntu-latest` and `macos-latest`; Windows is out of scope (its legs are
dispatch-only and keep the CTAN install). Each leg:

1. Runs the existing install path of `setup-tex` with the cache restore
   bypassed. To avoid copying 100 lines of shell, move the CTAN install into a
   composite action (`install-tinytex`) that both `setup-tex` and the build
   workflow call, together with the smoke-check script. `setup-tex` itself keeps
   registering TinyTeX on `GITHUB_PATH` and running the smoke check on every run,
   cache hits included, as it does today (the preview E2E workflow fails when
   `pdflatex` is not on `PATH`). The build workflow runs the same check on the
   fresh tree before archiving it.
2. Archives the tree (`~/.TinyTeX`, `~/Library/TinyTeX`), writes the
   `.sha256`, and records a `MANIFEST` inside the archive: TinyTeX version, the
   package list, `tlmgr list --only-installed` output, build date, runner image.
3. With `publish`, uploads both files with `gh release upload --clobber` using
   the job token with `contents: write`, only on `main` or a dispatch by someone
   with write access. A `prepare-release` job creates the release when it is
   missing, once, before the matrix starts, so the two legs cannot race on the
   first publish for a version; the legs only upload.

The archive is built after `verify-packages.sh` and the smoke check pass and
before any test runs, the same point at which the cache is saved today, so the
tree is never one a test has mutated.

### D3. Consumption in `setup-tex`

Order on every run:

1. Restore the Actions cache (unchanged, the fast path).
2. On a miss on Linux or macOS, `fetch-asset.sh` (Windows has no asset, so a
   Windows miss goes straight to the CTAN install, without a warning): download
   the asset and its `.sha256` with
   `gh release download` (public repo, the job token), verify the checksum, and
   extract into a staging directory next to the live one, never into it. Run the
   same smoke check on the staged tree and check that the repository it records
   (`opt_location` in `tlpkg/texlive.tlpdb`) is the requested one. Only a tree
   that passes is moved into the live directory, so the `GITHUB_PATH` step and the
   cache save that follow only ever see a validated tree. Exit codes separate "no
   such asset" (3), "download, checksum or repository check failed" (4),
   "extraction or smoke check failed" (5) and success (0).
3. On code 3, 4 or 5, remove the staged tree (the live directory was never
   touched, so no file of a rejected tree can end up under the CTAN install) and
   fall through to today's CTAN install, saying so with a `::warning::` that
   names the asset and the code. A PR that edits the package list or the
   repository lands here by design: it behaves as it does today, and after merge
   someone dispatches the build workflow for the new inputs.
4. Save the cache after a fresh tree from either source, as now.

The download is bounded like the tlmgr downloads (a total-time limit and a
retry), so a stalled release download costs minutes, not hours.

### D4. Integrity

The `.sha256` next to the asset catches truncation and corruption. It does not
catch a replaced asset, because anyone who can replace the asset can replace
the checksum. That boundary is the same as for the workflows themselves
(release write access is repository write access), and the TinyTeX archive the
CTAN path downloads today is not checksummed at all. If Chris wants more, the
build can add a build-provenance attestation (`actions/attest-build-provenance`)
and `fetch-asset.sh` can run `gh attestation verify`; that is an extra phase,
not part of the first cut.

### D5. What happens to the cache

Keep the Actions cache in the first cut: restore is the fastest path and costs
nothing to leave. Once the asset path has run for two weeks, compare restore
time (23-24 s for the whole `Set up TeX` step on a hit) with the asset path and
decide whether dropping the two entries (342 MiB) is worth the extra download.

### D6. Lint and documentation

- `cargo xtask lint` rule `tinytex-pin-agreement`
  (`crates/xtask/src/lint/tex_pin.rs`) also requires the build workflow's
  `TINYTEX_VERSION` to agree with the other two workflows.
- `dev-docs/tex.md` "Bumping the pin" gets the new step: after the PR that
  changes the version, the list or the repository merges, dispatch
  `build-tinytex-asset.yml` on `main`, then dispatch the test suite with the
  cache restore skipped (the Phase 2 input) and check that both the Linux and
  the macOS leg log a verified asset download. The absence of a warning on a
  normal run proves nothing: once a run has filled the new cache key from CTAN,
  every later run skips the asset step and logs nothing, whether or not the
  publication worked.
- Nothing in the PR path may require the asset, so a missing one stays a
  warning. An optional later check: the scheduled run fails when the asset for
  `main`'s list is missing, so a forgotten dispatch shows up the next morning.

## Test plan (written first)

1. `fetch-asset.sh`, driven the way `crates/xtask/src/setup_tex_install.rs`
   drives `install-packages.sh` (a temp directory and a fake `gh` on `PATH`, the
   counterpart of its fake `tlmgr`, that serves fixture bytes and simulates a
   missing asset and a transfer failure; checksum verification, extraction,
   staging and cleanup stay real, and there is no network): success extracts and
   returns 0; a checksum mismatch returns 4 and leaves no partial tree; a tree
   that records another repository returns 4; a missing asset returns 3; a
   truncated archive returns 4 and leaves no partial tree; a valid checksum with a
   failing smoke command returns 5 and leaves the live directory empty, so the
   CTAN install that follows starts clean; a re-run over an existing tree
   replaces it.
2. The lint: a fixture where the build workflow's `TINYTEX_VERSION` differs
   fails `tinytex-pin-agreement`; agreeing versions pass.
3. `actionlint` on the three workflows and the two composite actions.
4. End to end, on the real runners, in Phase 4: a dispatch that skips the cache
   restore and takes the asset path on both OSes, with the full TeX test set
   green, the asset step's time recorded, and `tlmgr list --only-installed`
   of the asset tree compared with a CTAN-built tree from the same day.

## Phases

### Phase 1: tests

- [ ] `fetch-asset.sh` tests (test plan item 1), failing against a stub script
- [ ] Lint test for the build workflow's pin (item 2), failing

### Phase 2: consumer, safe to merge before any asset exists

- [ ] Move the CTAN install of `setup-tex` into `install-tinytex` with no
  behavior change: PATH registration and the smoke check stay unconditional in
  `setup-tex`, cache hits included; the test suite and E2E workflows stay green
- [ ] Add `.github/actions/install-tinytex/**` to the `pull_request` and `push`
  path filters of `q2-preview-spa-e2e.yml` (both list only
  `.github/actions/setup-tex/**` today), so a change confined to the extracted
  action still runs the TeX render spec
- [ ] `fetch-asset.sh` and its wiring between cache restore and CTAN install,
  with the warning on fall-through, and the step skipped on Windows
- [ ] A way to skip the cache restore for one dispatch (a workflow input), so
  Phase 4 can force the asset path

### Phase 3: producer

- [ ] `build-tinytex-asset.yml` with the dry-run artifact path
- [ ] Decide the archive format by measuring size and time on both OSes
- [ ] First real publish for the current pin and list (Chris dispatches)

### Phase 4: verification

- [ ] Forced asset-path run on Linux and macOS, full TeX tests green
- [ ] Tree comparison against a CTAN-built tree; record the differences, if any
- [ ] A run with the asset removed or renamed: falls through to CTAN with the
  warning, and passes

### Phase 5: lint, docs, close

- [ ] Extend `tinytex-pin-agreement`; update `dev-docs/tex.md`
- [ ] Decide on D5 (keep or drop the cache entries) after two weeks
- [ ] Close part B on bd-5ao4abw6; part A (local `file://` tlmgr repository for
  `tex_mutates_tree`) is independent and stays open

## Risks

- A new TeX Live year: TeX Live 2026 freezes at the 2027 release, after which
  the pinned mirror stops carrying 2026. The asset does not need the mirror to
  install, so it helps here; the `tex_mutates_tree` tests still do, which is
  part A.
- A tree built on one runner image and used on another: the cache already does
  exactly this, and the smoke check runs after extraction, so it is not new.
- Release clutter: one tag per TinyTeX version with a few files per list and repository hash;
  prune old hashes by hand when the list or the repository changes.
- Concurrent first runs after a pin change all fall through to CTAN until the
  asset exists: the dispatch right after merge closes that window; it cannot be
  closed before merge because the asset's name depends on the merged list.

## Open questions for Chris (answered 2026-12-17)

Chris accepted the plan's defaults for all five and lowered the priority:

1. Hosting: this repository's releases (pre-release tag `tinytex-ci-<version>`),
   not a separate repository.
2. The Actions cache stays in front of the asset (D5 default).
3. No Windows asset; its legs keep the CTAN install.
4. bd-5ao4abw6 goes from P1 to P2 (bd-w27rt4g0 is P2).
5. Checksum-only integrity (D4) is enough for the first cut; attestation is not
   in scope.
