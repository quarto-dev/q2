---
title: 'Q1-DIFF: what Quarto 1 takes on adoption'
description: 'Per-tree diff of the six subtrees against the Quarto 1 pin, grouped by kind, plus every Quarto 1 edit outside the subtrees.'
---

Plan [07.2](../07.2-q1-proof-of-concept.md), step 3. The base is Quarto 1 `4550edb47` (`v1.12.4`); the trees are the shared
repo's `5f414e9c00c81d60885de06829fe76470ee33cf1`. This list is meant to go with the adoption pull request.

## Diff per tree

### `src/resources/filters`

```text
 src/resources/filters/crossref/format.lua                       |  19 +-
 src/resources/filters/customnodes/floatreftarget.lua            |  26 +-
 src/resources/filters/customnodes/shortcodes.lua                |   3 +
 src/resources/filters/layout/ipynb.lua                          |   4 +-
 src/resources/filters/layout/latex.lua                          |  11 +
 src/resources/filters/main.lua                                  | 523 +---------------------------
 src/resources/filters/modules/callouts.lua                      |   7 +-
 src/resources/filters/modules/crossref_numbering.lua            |  25 ++
 src/resources/filters/modules/default_groups.lua                | 324 +++++++++++++++++
 src/resources/filters/modules/filter_loader.lua                 | 390 +++++++++++++++++++++
 src/resources/filters/modules/filter_registry.lua               | 230 ++++++++++++
 src/resources/filters/modules/host.lua                          |  83 +++++
 src/resources/filters/modules/import_all.lua                    |  18 +
 src/resources/filters/modules/mediabag.lua                      |  16 +-
 src/resources/filters/modules/profile_contract.lock             |   4 +
 src/resources/filters/modules/profile_contract.lua              | 240 +++++++++++++
 src/resources/filters/normalize/astpipeline.lua                 |  92 ++---
 src/resources/filters/normalize/normalize.lua                   |  79 +++--
 src/resources/filters/quarto-finalize/mediabag.lua              |   2 +-
 src/resources/filters/quarto-init/resourcerefs.lua              |  13 +-
 src/resources/filters/quarto-post/latex.lua                     |  13 +-
 src/resources/filters/quarto-post/typst-brand-yaml.lua          |   8 +-
 .../filters/quarto-post/typst-css-property-processing.lua       |  13 +-
 src/resources/filters/quarto-post/typst.lua                     |  41 ++-
 24 files changed, 1568 insertions(+), 616 deletions(-)
```

### `src/resources/pandoc/datadir`

```text
 (no change)
```

### `src/resources/formats/typst/pandoc/quarto`

```text
 src/resources/formats/typst/pandoc/quarto/definitions.typ     |  4 +-
 src/resources/formats/typst/pandoc/quarto/editorial-marks.typ | 71 +++++++++++++++++++++++++++++++
 2 files changed, 74 insertions(+), 1 deletion(-)
```

### `src/resources/formats/pdf/pandoc`

```text
 src/resources/formats/pdf/pandoc/hypersetup.latex | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
```

### `src/resources/formats/beamer/pandoc`

```text
 src/resources/formats/beamer/pandoc/hypersetup.latex | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
```

### `tests/unit-lua`

```text
 tests/unit-lua/crossref-format.test.lua    | 116 ++++++++++
 tests/unit-lua/crossref-numbering.test.lua |  54 +++++
 tests/unit-lua/filter-loader.test.lua      | 465 ++++++++++++++++++++++++++++++++++++++
 tests/unit-lua/host-profile.test.lua       | 596 +++++++++++++++++++++++++++++++++++++++++++++++++
 tests/unit-lua/lazy-shortcodes.test.lua    |  51 +++++
 tests/unit-lua/mediabag.test.lua           |  14 ++
 tests/unit-lua/typst-brand-yaml.test.lua   |  56 +++++
 7 files changed, 1352 insertions(+)
```

## Hunks by class

A hunk gets the first class that fits.

### Seam

- `main.lua`: the list body is replaced by `quarto_filter_loader.build()`, with the bootstrap hunks around it.
- `modules/filter_loader.lua`, `filter_registry.lua`, `host.lua`, `import_all.lua`, `profile_contract.lua` and
  `profile_contract.lock`: the loader, the contract and profile discovery. With no profile they build Quarto 1's own list.
  `filter_loader.lua` also holds the docx metadata drop listed under "Allow-listed output change" (first class that fits).
- `normalize/astpipeline.lua`: the `juice` call becomes `_quarto.host.service("inline_css")`, with `juice` as the default.
- `customnodes/shortcodes.lua`: the shortcode pass is built on first use, so a profile can leave its entry out.
- `modules/crossref_numbering.lua` and its readers in `customnodes/floatreftarget.lua`, `layout/ipynb.lua` and
  `modules/callouts.lua`: `param("enable-crossref")` becomes `crossref_present()`, which is the same value with no profile.

### Registry refactor

- `modules/default_groups.lua`: the filter list moved out of `main.lua`.
- `normalize/normalize.lua`: the `normalize` entry is split into named steps.
- `normalize/astpipeline.lua`: combined entries become lists of members.
- `quarto-init/resourcerefs.lua`: split into the image and raw-HTML members.

### Allow-listed output change

| Hunk | Catalog row | What Quarto 1 output changes |
|---|---|---|
| `quarto-post/typst.lua` | 11 | `.typ` text of citeproc margin citations (`\(` becomes `(`); the PDF is unchanged |
| `customnodes/floatreftarget.lua` (the `margintable` wrap), `layout/latex.lua` | 16 | a plain margin table on the longtable path gains `margintable` (quarto-cli#15561) |
| `quarto-post/latex.lua` | 18 | numbered simple callout titles follow the document language (quarto-cli#15557) |
| `quarto-post/typst-css-property-processing.lua` | 19 | CSS on foot and intermediate body-head cells reaches Typst (quarto-cli#15560) |
| `modules/filter_loader.lua` (the `post-finalize` marker) | 22 | docx `docProps/custom.xml` drops Quarto's internal metadata (quarto-dev/q2#1650) |

### Repo-added file

- `formats/typst/pandoc/quarto/editorial-marks.typ`, and the guarded call to it at the end of `definitions.typ`
  (row 14). Quarto 1 output is unchanged, but Quarto 1 must stage the partial (see below).
- `formats/{pdf,beamer}/pandoc/hypersetup.latex` (row 20): the class the plan assigns to the row 20 template hunks.
  Output is identical for a string author and for a list author.
- `tests/unit-lua/`: six new test files (`crossref-format`, `crossref-numbering`, `filter-loader`, `host-profile`,
  `lazy-shortcodes`, `typst-brand-yaml`).

### Upstream fix with no change to Quarto 1 output

These are catalog rows that plan [08a](../08a-upstream-fixes.md) lands as plain fixes. None of the four classes above fits them.

- `crossref/format.lua` (rows 4 and 15): the `startAppendix` guard and the `order.chapter` component, which Quarto 1 never sets.
- `modules/callouts.lua` (row 4): the missing-`order` guard.
- `modules/mediabag.lua`, `quarto-finalize/mediabag.lua`, `quarto-post/typst-brand-yaml.lua` and
  `tests/unit-lua/mediabag.test.lua` (rows 8 and 10): `typst_root_relative()`, a no-op without `typst-root-dir`, and a plain-string `brand`.

## Quarto 1 edits outside the six subtrees

1. `src/command/dev-call/pull-git-subtree/cmd.ts`: six `SUBTREES` rows.
2. `src/format/typst/format-typst.ts`: `"editorial-marks.typ"` in the partial list. Without it every Typst render fails with
   pandoc exit code 97.
3. `tests/smoke/lua-unit/lua-unit.test.ts`: the six new files in `LUA_TESTS`.
4. The same file: `cwd: join(repoRoot, "src", "resources")` for those runs. The new tests load filters by paths relative to
   the resource root, and all six fail with "cannot open" without it. The three existing tests pass either way.
