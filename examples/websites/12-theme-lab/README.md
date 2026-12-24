# 12-theme-lab: a site for trying out a new theme

A small website for developing a more modern built-in theme. The content is
placeholder text. The colors and fonts
are in [`_brand.yml`](_brand.yml), and the rest of the theme is in
[`theme.scss`](theme.scss). [`theme-dark.scss`](theme-dark.scss) has only the
values that change in dark mode.

## How to run

```bash
cargo run --bin q2 -- preview --static examples/websites/12-theme-lab
```

The fonts load from Google Fonts, so you need a network connection.

## What to change

| To change | Edit |
|---|---|
| Colors and fonts | `color` and `typography` in `_brand.yml` |
| Sizes, widths, navbar, table of contents and callout colors | the `scss:defaults` section of `theme.scss` |
| Everything else | the `scss:rules` section of `theme.scss` |
| A font pairing under Variants | `variants/*.scss` |

## Light and dark

The site follows the reader's system setting, and the navbar has a toggle.
To add a color to the theme:

1. Add its light and dark values to the palette in `_brand.yml`.
2. Give it a role in `theme.scss`, such as `$ui-muted`, with the light value.
3. Set the same variable to the dark value in `theme-dark.scss`.

The rules in `theme.scss` use only roles, so they serve both modes.

## Contrast

All text should reach the 4.5:1 that WCAG AA asks for, in both modes. The
accent, `clay` (`#d7804f`), is 2.96:1 on the light page, so light mode uses it
only for decoration and uses the darker `clay-deep` (`#ac5927`) for text. On
the dark page `clay` is 6.2:1, so dark mode uses it for text as well.
