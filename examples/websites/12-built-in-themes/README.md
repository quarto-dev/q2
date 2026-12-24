# 12-built-in-themes: Quarto's own themes

One website that shows `clay`, `moss`, `tide` and `plum`, in light and dark
mode, on the same placeholder content. Use it to compare the themes, or to
check a change to them.

## What it demonstrates

- A light and dark pair from one theme name (`_quarto.yml`)
- A different theme for each directory (`moss/_metadata.yml`)
- An image with a light and a dark version (`article.qmd`)
- The `drop-cap` class and each theme's horizontal rule (`_components-body.qmd`)

## How to run

```bash
cargo run --bin q2 -- preview examples/websites/12-built-in-themes
```

The fonts ship with Quarto, so only the math on the article pages needs a
network connection.

## Changing a theme

The themes are in `resources/scss/quarto-themes/`: `_base.scss` has the rules
they share, and each theme file has its fonts and colors. Its `-dark` file has
only the values that change. After a change, rebuild `q2` and look at every
theme here in both modes. `cargo nextest run -p quarto-sass quarto_themes`
checks that the text still has enough contrast.
