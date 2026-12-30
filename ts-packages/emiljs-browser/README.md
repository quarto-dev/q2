# Vendored emil.js browser build

`vendor/emiljs-browser.mjs` is [emil.js](https://github.com/posit-dev/emil.js)'s
React renderer (`@emiljs/react`), its parser and serializer (`@emiljs/core`)
and its canvas editor (`@emiljs/editor`) as one browser ES module. React is
not inside: the module imports the host page's `react` and `react-dom`.

Quarto's live preview of `format: emiljs` mounts it on the deck Markdown that
the preview pipeline writes (`EmilDeck.tsx` in `@quarto/preview-renderer`).
The render does not use it: `q2 render` runs the Node bundle in
`resources/emiljs/`. Both come from the same emil.js commit, so that the
preview shows the deck the render builds.

emil.js is not published to npm yet, so the bundle is built from a checkout.
bd-15gf1hv8 tracks moving both bundles to published packages, at which point
this package goes away and the preview depends on `@emiljs/react` directly.

## Source and version

- emil.js `0.1.0`, commit `d428a445ab1f563c4eb305bf585f3415f91195de`
  (`main`, 2026-12-29). MIT licensed.
- `vendor/emiljs-browser.mjs.sha256` holds the bundle's checksum. A test in
  `ts-packages/preview-renderer` (`EmilDeck.test.tsx`) checks it.

## Files

| File                               | What                                         |
| ---------------------------------- | -------------------------------------------- |
| `vendor/emiljs-browser.mjs`        | the bundle (`scripts/build.mjs` writes it)   |
| `vendor/emiljs-browser.mjs.sha256` | its checksum                                 |
| `vendor/LICENSE`                   | emil.js's MIT license                        |
| `vendor/LICENSE-3RD-PARTY.txt`     | licenses of the packages bundled inside      |
| `index.d.ts`                       | hand-written types for what the preview uses |
| `scripts/`                         | the build: entry, `node:module` stand-in     |

## What is left out

- **Sanitizing.** emil.js loads `sanitize-html` through `node:module`, which a
  browser does not have. `scripts/node-module-stub.mjs` stands in for it, and
  `<Deck sanitize>` throws. The preview renders the author's own document and
  does not sanitize.
- **Math and code highlighting.** The render bundle carries KaTeX and Shiki;
  this one does not, so the preview shows math source and unhighlighted code.

## Updating

Update `resources/emiljs/` first (its README), from the same checkout. Then,
with the checkout built (`pnpm -r build` as described there):

```bash
node ts-packages/emiljs-browser/scripts/build.mjs /path/to/emil.js
```

The script prints the packages inside the bundle. If the list changed, bring
`vendor/LICENSE-3RD-PARTY.txt` in line with it. Check `index.d.ts` against
the new `packages/react/dist/index.d.ts`. Then update the commit above and
`version` in `resources/vendored.toml` (asset `emiljs-browser`), and run
`cargo xtask verify`.

The bundle is compared byte for byte with its checksum, so it is marked
`-text` in `.gitattributes`.
