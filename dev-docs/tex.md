# TeX in CI and development

The TeX output tests compile real PDFs. This page records the pinned toolset,
how CI installs it, and how to run those tests locally. Plan:
`claude-notes/plans/2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md`.

## Setup

- TinyTeX version: `v2026.12`
- Package repository: `https://tlnet.yihui.org` (see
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

A test outside a `tex_mutates_tree` module must not install a package. All TeX
tests share one tree, and an install can rebuild every format file, which makes
any test that compiles at that moment fail with `Could not undump`
(posit-dev/tinytex-rs#10). When a new fixture needs a package, add it to the
list. On push and PR runs the step "Check that no test changed the TeX packages"
(`scripts/check-tex-tree.py`) fails when a package was installed, updated or
removed during the tests, and prints the names to add.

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

## Package repository pin

TeX Live freezes once a year. A pinned TinyTeX installs from the current mirror
until the next TeX Live release; afterwards the current mirror no longer serves
it. A year's frozen archive (`tlnet-final`) exists only after the next release.
For TinyTeX `v2026.12` the pin is the release plus one mirror host,
`tlnet.yihui.org`, with RIT (`https://mirrors.rit.edu/CTAN/systems/texlive/tlnet`)
as the fallback. `tlnet.yihui.org` is TinyTeX's default repository: one origin
that syncs from CTAN once a day, served through Cloudflare's CDN. It carries no
documentation or source packages, binaries only for the main platforms, and
redirects files over 25 MB to GitHub releases, which `tlmgr` follows. Because it
syncs daily, its `texlive.tlpdb` can lag the fallback's by a day. The pin is a
single host and never the `mirror.ctan.org` redirector,
which can send each run to a different mirror; one of them served a corrupt
`ocgx2` download that exited 0. `cargo xtask lint` rejects a redirector and
requires the workflow, the preview e2e workflow, and the line in
[Setup](#setup) to agree. The fallback is pinned the same way
(`TINYTEX_FALLBACK_REPOSITORY`, and it must be on another host than the primary). When the
install from the primary fails, or takes more than 20 minutes (Linux and macOS;
`.github/actions/setup-tex/install-packages.sh`), the `setup-tex` action installs
from the fallback, verifies the tree, and points it back at the primary. The
fallback gets the same 20 minutes; past that the step fails.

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
