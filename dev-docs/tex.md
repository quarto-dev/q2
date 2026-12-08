# TeX in CI and development

The TeX output tests compile real PDFs. This page records the pinned toolset,
how CI installs it, and how to run those tests locally. Plan:
`claude-notes/plans/2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md`.

## Setup

- TinyTeX version: `v2026.12`
- Package repository: `https://mirror.math.princeton.edu/pub/CTAN/systems/texlive/tlnet` (see
  [Package repository pin](#package-repository-pin)).
- Fallback package repository: `https://mirrors.rit.edu/CTAN/systems/texlive/tlnet` (used by the CI
  setup when the primary stalls; same section).
- `tectonic`: `0.17.0` (release archive; `TECTONIC_VERSION` in the workflow).
- `rsvg-convert`: `librsvg2-bin` on Debian and Ubuntu, `librsvg` from Homebrew
  on macOS. The vendored `quarto-post/pdf-images.lua` calls it by bare name.

The authority for the TinyTeX pin is `TINYTEX_VERSION` in
`.github/workflows/test-suite.yml`. The constant `TINYTEX_VERSION` in
`crates/xtask/src/dev_setup.rs` and the version line above must equal it;
`cargo xtask lint` (`tinytex-pin-agreement`) fails when they differ. The
preview e2e workflow (`.github/workflows/q2-preview-spa-e2e.yml`) copies
`TINYTEX_VERSION` and `TECTONIC_VERSION`, and the same rule fails when either
copy differs from `test-suite.yml`. Typst is not lint-pinned.

Both workflows install TeX through one composite action,
`.github/actions/setup-tex/action.yml` (rsvg-convert, tectonic, the TinyTeX
install, its cache and the smoke check); the pins are its inputs. On Windows
the action runs the self-extracting `TinyTeX-0-windows-<version>.exe` (as
Quarto 1 does), installs into `%APPDATA%\TinyTeX`, and reaches `tlmgr.bat`
through a shim for its own steps. The Windows leg runs only from a manual
dispatch (`runners` including `windows-latest`); the sandbox gate refuses on
Windows, so that leg skips the `tex_mutates_tree` tests and does not set
`QUARTO_REQUIRE_SANDBOX`.

Preinstalled packages are listed in `.github/tinytex-packages.txt`. CI starts
from `TinyTeX-0` (infrastructure only) and runs `tlmgr install` on that list;
editing the list changes the cache key and rebuilds the tree.

## Install locally

```bash
# macOS (arm64) — the archive unpacks to a TinyTeX directory
curl -LO https://github.com/rstudio/tinytex-releases/releases/download/v2026.12/TinyTeX-0-darwin-v2026.12.tar.xz
mkdir -p ~/Library && tar -xf TinyTeX-0-darwin-v2026.12.tar.xz -C ~/Library
~/Library/TinyTeX/bin/universal-darwin/tlmgr install $(grep -v '^#' .github/tinytex-packages.txt)
brew install librsvg
```

You do not need to put TinyTeX on `PATH`: the test gate and `cargo xtask
verify` also look in `TINYTEX_DIR`, `~/Library/TinyTeX`, `~/.TinyTeX` and
`%APPDATA%/TinyTeX`. Never change an existing TinyTeX for tests (no `tlmgr
remove`).

`biber` in a TinyTeX tree can be installed and still not run (it prints `usage:
lipo`). The gate warns about that; biblatex fixtures need a working `biber`.

## The gate

Tests that need TeX call `quarto_test::tex_gate(&[Tool::TexEngine, ...])`.
`Tool::Context` covers ConTeXt: CI installs the `context` TeX Live package into
the same TinyTeX tree (`.github/tinytex-packages.txt`), so the probe finds it
beside the engines. Locally, `tlmgr install context` adds it to your tree. The
recipe test is `crates/quarto-test/tests/integration/context_recipe.rs`.

- A missing tool **skips** with a notice that names where it looked.
- With `QUARTO_REQUIRE_TEX=1` a missing tool **panics**, for any listed tool,
  not only the engine.
- CI always sets `QUARTO_REQUIRE_TEX=1`. `cargo xtask verify` sets it when it
  finds an engine, `tectonic`, `rsvg-convert` and `context`; with an engine
  but one of the others missing it warns and lets the dependent tests skip; with
  no engine it warns and the TeX tests skip. A green local `verify` without TeX
  is therefore looser than CI.

## Package-mutating tests

A test that removes or installs TeX Live packages (the auto-install fixtures)
lives in a module named `tex_mutates_tree` in its crate's integration binary.
`.config/nextest.toml` routes those tests to the `tex-package-mutation` group
and gives them `threads-required = "num-cpus"`, so no other test reads the tree
while one runs.

These tests never run against your own TinyTeX. Each one starts with
`quarto_test::tex_sandbox::gate`, which runs the test only inside a disposable
copy of a TeX tree and otherwise skips it with the reason. Run them like this:

```bash
cargo xtask tex-sandbox -- -E 'test(/tex_mutates_tree::/)'
```

The command copies your TinyTeX (`TINYTEX_DIR`, else `~/.TinyTeX` or
`~/Library/TinyTeX`) into a directory under the temporary directory, runs
`cargo nextest run` with the arguments after `--` against the copy, and deletes
the copy. A TinyTeX tree is about 600 MB and the copy cannot reflink, so
creating it takes a few seconds. Flags:

- `--keep` leaves the copy after a failing run, so you can look at it.
- `--clean` deletes copies that a crash, or a run without `--`, left behind.
- With nothing after `--`, the command creates a copy and prints two lines to
  export (`TINYTEX_DIR=...` and `TINYTEX_SANDBOX_NONCE=...`). Delete it later
  with `--clean`.

The gate refuses unless every check holds: `TINYTEX_DIR` names a complete copy
(a `DISPOSABLE_TINYTEX` file with the copy's canonical path and this run's
nonce, written first, and a `COMPLETE` marker, written last); the copy lies
inside the temporary directory or `$RUNNER_TEMP` and is not, or inside, a
default install directory; `tlmgr`, the engine directory, and `kpsewhich`
resolve inside the copy; and `kpsewhich -var-value=TEXMFROOT` reports the copy.
The tests then run `q2` in a cleared environment (`PATH` with the copy's `bin`
first, a fresh `HOME`, `TMPDIR`, `LANG`, and `TINYTEX_DIR`), so no lookup can
fall through to your own tree. A system directory that holds a `tlmgr`,
`kpsewhich`, or `pdflatex` makes the gate refuse.

`QUARTO_REQUIRE_TEX`, `CI`, and `QUARTO_TEX_ALLOW_MUTATION` are not permission
to mutate a tree. `cargo xtask verify` sets `QUARTO_REQUIRE_TEX` on every
machine with a complete toolset, so a gate keyed on it would break `verify` for
everyone with a real TinyTeX. The gate fails instead of skipping only when
`QUARTO_REQUIRE_SANDBOX=1`, which `cargo xtask tex-sandbox -- ...` and CI set.

### `TINYTEX_DIR` means two things

The TinyTeX installer script (`install-bin-unix.sh`) reads `TINYTEX_DIR` as the
parent of `.TinyTeX`. The `tinytex` crate, and so `q2`, reads it as the
installation root itself. Never export it for an install step. CI exports it
only after the install steps, for the copy.

### In CI

`test-suite.yml` runs `cargo xtask tex-sandbox` after `setup-tex` has restored
or installed the tree and saved the cache, and appends its output to
`$GITHUB_ENV`. The cache stays pristine because it was saved before the copy.
The same helper exists in the `tinytex-rs` crate as `scripts/tex-sandbox.sh`,
with the same sentinel and nonce, for that crate's own tests.

### The local package repository in CI

The tests install TeX packages on demand, and the install must not depend on
one mirror being up (on 2026-12-08 the pinned mirror failed twice on `main`).
After the sandbox copy, `test-suite.yml` serves those installs from a small
local TeX Live repository (a `tlnet` subset):

1. `.github/actions/setup-tex/build-local-repo.sh` builds it. It holds the
   package database, the signature of that database, and the archives for the
   packages in `.github/tinytex-ondemand-packages.txt`, plus their
   dependencies and the platform's binary packages. The script asks `tlmgr
   install --dry-run` for that list, so the names are not hardcoded.
2. The script takes every file from the first mirror that serves a complete
   set: RIT, ibiblio, Illinois, then the pinned host. Mirrors sync at different
   times, so a database from one can disagree with archives from another. The
   script never disables certificate checks; a bad certificate moves it to the
   next mirror.
3. The workflow caches the repository. The key covers the TinyTeX version, both
   package lists, and the script, so editing any of them rebuilds it.
4. The workflow runs `tlmgr option repository <path>` on the sandbox copy
   only. Use a plain absolute path: the `file:///` form does not find the
   archives. The cached pristine tree keeps its mirror setting.

The sandbox is the tree that every TeX test in the test step uses, because the
workflow sets `TINYTEX_DIR` to it for that step. Any package that a test
installs on demand and that the pinned tree (`.github/tinytex-packages.txt`)
lacks must therefore be in the repository. The list holds the packages the
`tex_mutates_tree` tests remove and expect q2 to install again, plus a few names
the pinned tree lacks. A tree that holds a repository path in place of a URL
needs no network, so the network gate (`quarto_test::network`) stays open for
those tests even when push and PR runs set `QUARTO_NO_NETWORK=1`. The daily
scheduled run still installs from the real mirror.

#### When a test fails with `cannot find package`

A package the repository lacks fails like this (the path in the `TLPDB:` line
is a directory, not a `https://` URL):

```text
Error [Q-28-11]: LaTeX package installation failed
Compilation failed: could not install `animate`: the download from the repository failed.
✖ `tlmgr install` exited 0 (success).
TLPDB: cannot find package animate.tar.(gz|xz|zst|lz4) in /home/runner/work/_temp/tlnet-local/archive
```

The message says "download" and suggests checking the network, but nothing
was downloaded: the local repository does not hold that file. To fix it:

1. Add the package name from the `TLPDB: cannot find package NAME` line to
   `.github/tinytex-ondemand-packages.txt` if the test removes the package
   first, or to `.github/tinytex-packages.txt` if it only needs the package
   present. Dependencies come with it.
2. Push. The changed list rebuilds the cache on the next run.
3. Repeat if another package fails. A test stops at the first install that
   fails, so a run can show only some of the missing names. Dispatch the
   workflow by hand to survey them: a manual run uses `--no-fail-fast`.

The step "Report the TeX packages installed during the tests" prints what the
sandbox installed, from its `tlmgr.log`, to audit the list against the suite.

A mirror failure looks different: the `TLPDB:` line names an `https://` URL and
the text says `download_file failed`. The step that builds the repository
prints which mirror supplied it, from `SOURCE_MIRROR`.

## Package repository pin

TeX Live freezes once a year. A pinned TinyTeX installs from the current mirror
until the next TeX Live release; afterwards the current mirror no longer serves
it. A year's frozen archive (`tlnet-final`) exists only after the next release.
For TinyTeX `v2026.12` the pin is the release plus one mirror host, Princeton
Math, with RIT (`https://mirrors.rit.edu/CTAN/systems/texlive/tlnet`) as the
fallback. The pin is a single host and never the `mirror.ctan.org` redirector,
which can send each run to a different mirror; one of them served a corrupt
`ocgx2` download that exited 0. `cargo xtask lint` rejects a redirector and
requires the workflow, the preview e2e workflow, and the line in
[Setup](#setup) to agree. The fallback is pinned the same way
(`TINYTEX_FALLBACK_REPOSITORY`, and it must differ from the primary). When the
install from the primary fails, the `setup-tex` action installs from the
fallback, verifies the tree, and points it back at the primary.

The action also bounds every `tlmgr` download for the rest of the job, the
tests' on-demand installs included. It sets `TL_DOWNLOAD_PROGRAM=curl` and a
`TL_DOWNLOAD_ARGS` with a speed limit and a total-time limit. By default,
`tlmgr`'s downloaders have only a connect timeout, so a mirror that accepts
the connection and then stalls hangs a download indefinitely. In December 2026
that held single tests for more than an hour (bd-eo2yetnp). To get the same
bound locally, export the two variables with the values from
`.github/actions/setup-tex/action.yml`. To switch
to the frozen archive once it exists, change `TINYTEX_REPOSITORY` in the
workflow to
`https://ftp.math.utah.edu/pub/tex/historic/systems/texlive/2026/tlnet-final`
and confirm the URL first. A 2025 installation (some development machines) needs
the frozen archive already.

## Bumping the pin

1. Change `TINYTEX_VERSION` in `.github/workflows/test-suite.yml` and
   `.github/workflows/q2-preview-spa-e2e.yml`.
2. Change `TINYTEX_VERSION` in `crates/xtask/src/dev_setup.rs` and the version
   line in [Setup](#setup).
3. Run `cargo xtask lint`.
