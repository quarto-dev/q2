# Theme fonts

The fonts of Quarto's own HTML themes: `clay`, `moss`, `tide` and `plum`. They
are compiled into Quarto, and a page that uses one of the themes gets that
theme's fonts beside its stylesheet, with their licenses.

| Directory | npm package | Used by |
|---|---|---|
| `newsreader` | `@fontsource-variable/newsreader` | `clay` |
| `literata` | `@fontsource-variable/literata` | `moss` |
| `ibm-plex-sans` | `@ibm/plex-sans` | `tide` |
| `source-serif-4` | `@fontsource-variable/source-serif-4` | `plum` |
| `fraunces` | `@fontsource-variable/fraunces` | `plum` |
| `libre-franklin` | `@fontsource-variable/libre-franklin` | `clay`, `moss`, `plum` |
| `ibm-plex-mono` | `@ibm/plex-mono` | all four |

Each family is split into one file per script, so a browser downloads only the
ones a page needs.

## Updating

Everything here except this file is written by a script, as are the
`@font-face` rules in `resources/scss/quarto-themes/fonts/`:

1. Change the version in `scripts/vendor-theme-fonts.mjs` and in
   `resources/vendored.toml`.
2. Run `node scripts/vendor-theme-fonts.mjs`.
3. Run `cargo nextest run -p quarto-sass quarto_themes`.
4. Render `examples/websites/12-built-in-themes` and look at each theme.

## License

All of them are under the SIL Open Font License 1.1. Each directory has its
license, and Quarto publishes it with the fonts. IBM reserves the font name
"Plex", so those files must stay exactly as IBM ships them: do not convert or
subset them.
