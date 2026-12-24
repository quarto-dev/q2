# 12-theme-lab: a site for trying out a new theme

A small website for developing a more modern built-in theme. The content is
placeholder text. The colors and fonts
are in [`_brand.yml`](_brand.yml), and the rest of the theme is in
[`theme.scss`](theme.scss).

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

## Colors

The accent is `clay`, `#d7804f`. Its contrast on white is 2.96:1, below the
4.5:1 that WCAG AA asks for in normal text, so it is only used for
decoration. `clay-deep`, `#ac5927`, is the same hue darkened until it passes
on both backgrounds: 4.99:1 on `paper` and 4.50:1 on `mist`.
