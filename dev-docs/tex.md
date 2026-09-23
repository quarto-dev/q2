# TeX in CI and development

The TeX output tests compile real PDFs. This page records the pinned toolset,
how CI installs it, and how to run those tests locally. Plan:
`claude-notes/plans/2026-11-18-tex-output-epic/06.1-tex-in-ci-and-dev-tooling.md`.

## Setup

- TinyTeX version: `v2026.11`
- Package repository: the default `mirror.ctan.org` tlnet mirror (see
  [Package repository pin](#package-repository-pin)).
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
install, its cache and the smoke check); the pins are its inputs.

Preinstalled packages are listed in `.github/tinytex-packages.txt`. CI starts
from `TinyTeX-0` (infrastructure only) and runs `tlmgr install` on that list;
editing the list changes the cache key and rebuilds the tree.

## Install locally

```bash
# macOS (arm64) — the archive unpacks to a TinyTeX directory
curl -LO https://github.com/rstudio/tinytex-releases/releases/download/v2026.11/TinyTeX-0-darwin-v2026.11.tar.xz
mkdir -p ~/Library && tar -xf TinyTeX-0-darwin-v2026.11.tar.xz -C ~/Library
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
while one runs. CI saves the TinyTeX cache only right after a fresh install,
before any test, so these tests never change what the cache stores.

## Package repository pin

TeX Live freezes once a year. A pinned TinyTeX installs from the current mirror
until the next TeX Live release; afterwards the current mirror no longer serves
it. A year's frozen archive (`tlnet-final`) exists only after the next release.
For TinyTeX `v2026.11` the pin is the release plus the default mirror. To switch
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
