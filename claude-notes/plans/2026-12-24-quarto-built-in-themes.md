---
title: "Quarto's own built-in themes: clay, moss, tide, plum"
date: 2026-12-24
status: active
---

**Strand:** bd-zpc5ua5j

## Overview

Quarto 2 ships four themes of its own beside the 25 Bootswatch ones, so that
sites do not all look like Bootstrap. `clay` was designed in the theme lab
website; the other three share its layout and differ in fonts, colors and small
details. The fonts ship with Quarto, so pages work offline and send no reader
requests to a font host.

## Decisions

- **Names.** `clay` (Newsreader), `moss` (Literata), `tide` (IBM Plex Sans),
  `plum` (Source Serif 4 and Fraunces). `tide` replaced `aqua`, which is a CSS
  color name for bright cyan.
- **Light and dark.** Each theme has both. `theme: clay` is the light theme
  alone, as for every other built-in name. In a `dark:` slot, `clay` means its
  dark version, so `{light: clay, dark: clay}` gives both and the toggle. The
  dark version is also a theme of its own, `clay-dark`. A dark variant that a
  brand's content creates from `theme: clay` uses it too.
- **Shared base.** `resources/scss/quarto-themes/_base.scss` has every rule,
  written against role variables (`$ui-muted`, `$ui-line`). A theme file sets
  the values. Nothing in the base names a color.
- **Layer order.** Quarto's customization layer goes *before* one of these
  themes, not after it as for Bootswatch, because the themes choose their own
  heading sizes. A user's SCSS or brand after the theme still wins.
- **Code colors.** The themes' own code palette is the default only.
  `syntax-highlighting:` replaces it, including its background.
- **Fonts.** Vendored in `resources/theme-fonts/` by
  `scripts/vendor-theme-fonts.mjs`, published beside the theme CSS like
  `source: file` brand fonts, and only for the themes a page uses. IBM reserves
  the font name "Plex", so its files are IBM's own, unmodified.
- **Section ornament.** `plum` draws its horizontal rule as an SVG, because the
  ❦ character is missing from the system fonts of some readers.

Out of scope: reveal.js decks (they have their own theme list) and PDF output.

- **Fonts in live preview.** The preview loads the theme CSS from a `blob:` URL,
  so a relative `fonts/` URL cannot resolve. `Q2PreviewIframe` now inlines
  them. This also fixes `source: file` brand fonts in live preview.
- **Faded labels.** Quarto fades some labels with `opacity`, which takes muted
  text below 4.5:1 on a light page. The base resets it for the title block and
  the footnotes.

## `clay` is the default theme

The user asked for `clay` to be the default for Quarto 2, with the old default
kept as `quarto-1-default`.

- **Names.** No `theme:`, `theme: default` and `theme: clay` give the same CSS.
  `quarto-1-default` is plain Bootstrap, byte-identical to the old default (the
  `phase5-single-doc-baseline` hashes pin this).
- **Scope.** All Bootstrap HTML output: websites, single documents and
  dashboards.
- **Brands.** `brand:` alone goes on top of `clay`. The themes derive their
  muted text, lines, code background, links and callouts from the page's own
  colors, so a brand with a dark background stays readable (`ui-follow-page`).
- **Custom SCSS.** A list with no built-in theme still starts from plain
  Bootstrap, so existing custom themes keep their look. `[default, x.scss]`
  starts from `clay`.
- **`pandoc`.** Still ignored with a warning, and still gives plain Bootstrap.
- **Title banners.** The themes draw a dark band with light text in both modes,
  so pages that set only a dark banner color or an image stay readable, as with
  the old default. A light banner color still needs `title-block-banner-color`.
- **`title-block-style: plain` and `none`** drop the themes' title block rules.
- **Hub preview.** `Q2SandboxedPreviewIframe` now inlines the theme's fonts too,
  through the shared `readThemeCss()`.

## Checklist

- [x] Tests first: names, dark slot, layer order, code palette, contrast, fonts published
- [x] Vendor the fonts, with registry entries and a README
- [x] SCSS: base, four light themes, four dark themes
- [x] `quarto-sass`: names, dark counterpart, layers, code palette
- [x] `quarto-core`: publish the fonts a theme uses
- [x] Preview: inline the fonts
- [x] Example website uses the built-in names
- [x] User documentation
- [x] Verify in a browser: render, preview, light, dark, phone width
- [x] `cargo xtask verify`

Default theme:

- [x] `clay` as the default, `quarto-1-default` for plain Bootstrap
- [x] Readable text with a light or dark brand on top
- [x] Listings, title block categories, announcement and dashboard tabs in `clay`
- [x] Fonts in the hub's sandboxed preview
- [x] Documentation and error messages
- [x] Title banners, and `title-block-style: plain` and `none`
- [x] Check an unset theme in live preview
- [x] Full Rust suite, lint, clippy, and the hub-client and preview-renderer tests
- [ ] Browser (E2E) tests, which run in CI

## Found on the way

- bd-6llwvg8i: the table of contents is larger in live preview, for every theme
- bd-ubzjngl6: live preview shows only the light variant, for every theme
