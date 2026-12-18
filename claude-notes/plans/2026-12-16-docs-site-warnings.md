---
title: "Fix the render warnings in the docs/ site"
date: 2026-12-16
status: implemented
---

# Fix the render warnings in the docs/ site

## Baseline

`cargo xtask stage-doc-examples && target/debug/q2 render docs` at
`08e20ef22` (the same steps as `.github/workflows/deploy-docs.yml`)
finishes with:

> `Rendered 474 of 474 files to docs/_site — 33 warnings`

All 33 warnings come from three pages. Each of them was ported from
quarto-web in June 2026 (`cc910a26f`, `7f8344db6`), or written in October
2026 (`e4b0c8f30`, lua-filters). The warnings showed up later, when newer
q2 diagnostics started to flag them.

| Page | Code | Count | Cause |
|---|---|---:|---|
| `guides/authoring/brand.qmd` | Q-13-4 | 5 | Links to quarto-web paths (`/docs/...qmd`) that the q2 docs don't have |
| `guides/authoring/brand.qmd` | Q-5-6 | 6 | Screenshots under `/docs/authoring/images/` were never copied over |
| `guides/authoring/figures.qmd` | Q-5-6 | 14 | Screenshots under `images/` were never copied over |
| `guides/authoring/figures.qmd` | Q-13-4 | 2 | Links to `article-layout.qmd` and `/docs/computations/execution-options.qmd` |
| `guides/authoring/figures.qmd` | Q-2-50 | 5 | quarto-web `{{python}}` / `{{r}}` display escape, which q2 doesn't support |
| `guides/authoring/lua-filters.qmd` | Q-16-5 | 1 | The literal `{{{< env NAME >}}}` in a code span is evaluated as a shortcode |

The broken images and links are visible in the deployed pages, not only in
the log.

## Work items

### 1. lua-filters.qmd: escape the shortcode (1 warning)

At line 531, the code span that shows `{{{< env NAME >}}}` uses double braces, so
q2 evaluates it. Write it with triple braces instead. This is the triple-brace escape that `guides/authoring/shortcodes.qmd`
§ Escaping documents, and that `guides/projects/environment.qmd` and
`profiles.qmd` already use.

### 2. figures.qmd: display code cells without the doubled braces (5 warnings)

Lines 441, 459, 481, 501, and 520 use quarto-web's doubled-brace
trick (a fence whose info string is `python` or `r` inside two pairs of
braces) to display a cell without running it. Follow the convention in
`guides/authoring/computations.qmd` (around line 95): wrap each cell in a
four-backtick fence with the `markdown` info string, and use single braces
on the inner cell fence. The q2 parser then shows the cell verbatim and
does not run it.

### 3. Missing screenshots (20 warnings)

All 20 images exist in `quarto-dev/quarto-web` under
`docs/authoring/images/`. I checked each one with `gh api`.

- **brand.qmd** (6 images, about 0.8 MB): `brand-{html,dashboard,revealjs,typst}.png`
  and `brand-html-{defaults,no-defaults}.png`. Copy them to
  `docs/guides/authoring/images/`. Change the references from
  `/docs/authoring/images/…` to `images/…`.
- **figures.qmd, format and engine screenshots** (8 images, about 0.3 MB):
  `{html,pdf,word}-figure.png`, `{jupyter,knitr}-figure-layout{,-caption}.png`,
  and `knitr-layout-complex.png`. Copy them as they are. These show output
  from PDF, Word, Jupyter, and knitr, which the docs build can't produce
  live, because CI renders without engines.
- **figures.qmd, markdown-only layout screenshots** (6 images, about 11 MB):
  `elephant-subfigures`, `elephant-figures-no-subcaption`, `elephant-rows`,
  `layout-attrib`, `layout-attrib-negative`, and `valign`. These are
  1–3 MB each. Options:
  - (a) Copy them and run them through `pngquant` or downscale them first.
    This is the smallest diff.
  - (b) **Recommended:** replace them with live examples that q2 renders
    itself. The page would then show what Quarto 2 actually produces, and it
    would double as a smoke test of figure layout. The elephant photos the
    snippets name (`surus.png` and the others) are *not* in quarto-web. We
    would need four small source images, for example crops of the existing
    `guides/authoring/elephant.png` or freely licensed photos. The displayed
    snippets would keep their current file names.

The brand screenshots show Quarto 1 output. That is acceptable for now. A
follow-up could regenerate them with q2.

### 4. Dead cross-links (7 warnings)

None of these quarto-web pages has a direct q2 counterpart. The docs
currently never link out to quarto.org.

| Link (page:line) | Proposed target |
|---|---|
| brand:592 `/docs/reference/metadata/brand.qmd#font-resource-definitions` | `https://quarto.org/docs/reference/metadata/brand.html#font-resource-definitions` (q2 has no reference section) |
| brand:781 `/docs/advanced/typst/brand-yaml.qmd#typography` | `/guides/formats/typst/index.qmd#brandyml-support`. Check the anchor id |
| brand:793, 956, 1225 `/docs/output-formats/html-themes-more.qmd` | `/guides/formats/html/themes.qmd`, which covers SCSS layers. If the layering text is too thin there, use quarto.org |
| figures:353 `article-layout.qmd#margin-captions` | `layout.qmd` is a "TBD." stub. Drop the sentence, or link to quarto.org until the layout page exists |
| figures:432 `/docs/computations/execution-options.qmd#figure-options` | `computations.qmd` or `execution-context.qmd`. Neither has a figure-options section, so use quarto.org or rewrite the sentence |

**Decision needed:** may the q2 docs link to quarto.org (Quarto 1) pages
when q2 has no equivalent? If not, the fallback is to drop or reword those
sentences.

### 5. Keep it at zero

After 1–4, the render should report 0 warnings. To keep it that way, change
the deploy step in `.github/workflows/deploy-docs.yml` to
`cargo run --bin q2 -- render docs --strict`. Then PRs that touch `docs/`
fail on new warnings instead of silently shipping broken images. That
workflow already runs on `pull_request`, so this check needs no new CI
job. Related: bd-28bvg9ab (`--strict` and Lua `quarto.log.warning`) just
landed in `08e20ef22`, so `--strict` now covers Lua-raised warnings too.
Confirm on a branch that `--strict` exits non-zero on a warning in a
website project before relying on it.

## Verification

```bash
cargo xtask stage-doc-examples
target/debug/q2 render docs --strict    # expect: 0 warnings, exit 0
```

Then check `brand.html`, `figures.html`, and `lua-filters.html` in
`docs/_site/` by eye. Look at the image grids, the tabsets with the displayed
cells, and the literal `{{{< env NAME >}}}` text.

## Suggested sequencing

One PR covers items 1–4, since it is all docs content. Item 5 can go in the
same PR, or follow it so that the CI change is easy to revert on its own.

## Resolution (2026-12-16)

Implemented on branch `docs-site-warnings`. `q2 render docs --strict`
now reports 0 warnings and exits 0.

- Item 1: done.
- Item 2: done. The cells now display with markdown highlighting.
- Item 3: the 14 brand, format, and engine screenshots are copied into
  `docs/guides/authoring/images/` (1.3 MB). The 6 markdown-only elephant
  layout screenshots were removed. Each one is replaced by an HTML comment
  marker that starts with `TKTK: live rendered example (quartolive)`. Live
  examples will come from the planned quartolive extension, which builds on
  the collaborative-writer stack, so we did not add one-off live demos now.
- Item 4: the three `html-themes-more` links now point to
  `/guides/formats/html/themes.qmd`. The other four links have no local
  equivalent, so they are now visible `TKTK:` notes: the brand reference,
  Typst brand docs, article layout, and figure execution options. The Typst
  guide does have a `brand.yml support` section, but it is two lines that
  link back to the brand page. Linking there would have been circular.
- Item 5: done. A scratch website with a missing image confirmed that
  `--strict` exits 1, and a render without it exits 0.
