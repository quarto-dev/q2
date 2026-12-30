# Vendored emil.js build

`emiljs-build.mjs` is [emil.js](https://github.com/posit-dev/emil.js)'s
embedded build: one self-contained ES module that turns a deck written in
emil.js's Markdown dialect into a single HTML file. `format: emiljs` writes
that Markdown and runs this module in a Node subprocess
(`crates/quarto-core/src/emiljs/build.rs`). The file is compiled into the
`q2` binary through `quarto-resources` (`EMILJS_EMILJS_BUILD_MJS`).

emil.js is not published to npm yet, so the bundle is built from a checkout.
bd-15gf1hv8 tracks moving to a published package.

## Source and version

- emil.js `0.1.0`, commit `d428a445ab1f563c4eb305bf585f3415f91195de`
  (`main`, 2026-12-29). MIT licensed.
- `VERSION` holds the package version; `emiljs-build.mjs.sha256` holds the
  checksum of the bundle. A test in `crates/quarto-core/src/emiljs/build.rs`
  checks that the bundle matches its checksum.

## Files

| File                      | Source (`packages/cli/dist/embed-release/`) |
| ------------------------- | ------------------------------------------- |
| `emiljs-build.mjs`        | same name                                   |
| `emiljs-build.mjs.sha256` | same name                                   |
| `VERSION`                 | same name                                   |
| `LICENSE`                 | emil.js's MIT license                       |
| `LICENSE-3RD-PARTY.txt`   | licenses of the packages bundled inside     |

## Updating

In a checkout of emil.js at the commit to vendor (Node 24, pnpm 10):

```bash
pnpm install --frozen-lockfile
pnpm -r --filter '!@emiljs/editor-app' --filter '!@emiljs/docs' build
pnpm --filter @emiljs/cli embed:release
cp packages/cli/dist/embed-release/* <q2>/resources/emiljs/
```

Then update the commit above and `version` in `resources/vendored.toml`
(asset `emiljs-build`), and run `cargo xtask verify`. The deck tests in
`crates/quarto-core/tests/integration/emiljs_format.rs` build real decks with
the new bundle.

The bundle is compared byte for byte with its checksum, so it is marked
`-text` in `.gitattributes`: a line-ending conversion would break the check.
