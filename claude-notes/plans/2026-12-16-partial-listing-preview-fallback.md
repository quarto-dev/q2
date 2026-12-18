---
title: "Quiet listing fallbacks for unselected pages"
date: 2026-12-16
description: "Keep a cold single-file strict render from failing on listing previews for pages that were not selected."
status: done
---

## Overview

Strand `bd-qpnuafn0`. Rendering one `claude-notes` plan can also render the
plans listing. On a cold checkout the listing uses static descriptions for
other plans, but warns once per missing preview. Strict mode then fails a
render whose requested note was clean. `bd-rvpd` tracks source spans for
the diagnostic that remains; it is not a prerequisite.

## Checklist

- [x] Add a CLI test for a cold targeted render and a control for an
  existing sibling output without preview content. Run the new tests and
  confirm the cold case fails specifically on Q-12-13.
- [x] Use the augmented render selection to distinguish an unselected page
  without HTML from an unexpected preview failure. Keep existing fallback
  markup and I/O error behavior.
- [x] Update the diagnostic help and remove the obsolete notes workaround.
- [x] Run focused tests and lint, then inspect the listing HTML from the
  fixed CLI on a clean partial render.
- [x] Roborev 5577: reproduce a shared HTML href in a CLI test, then
  use the listing item's source path to check selection. Cover invalid
  UTF-8 as well as valid HTML without a preview paragraph.

## Reproduction and test contract

Reproduced on Windows with q2 2.0.53. No execution engine is needed. In a
fresh directory, set `quarto-required: "^2"`, `project.type: website`, and
`project.output-dir: _site` in `_quarto.yml`. Give `index.qmd` a title and
`listing: {contents: "posts/*.qmd"}`. Add `posts/first.qmd` and
`posts/second.qmd`, each with a title and a distinct body paragraph. Run:

```sh
q2 render --strict posts/first.qmd
```

Before the fix this exits 1 with Q-12-13 for `posts/second.html`. The
listing already shows the second post's static paragraph, even though
`_site/posts/second.html` was never produced. The fixed command must exit
0 and preserve both observations. A full render followed by the same
partial command already succeeds when the sibling HTML is usable. As a
control, supply a sibling HTML page with headings but no usable paragraph;
that must still produce Q-12-13 under `--strict`.

Confirmed against the checkout binary with `cargo nextest run -p quarto
--test integration strict_partial_listing --no-fail-fast`: the cold test
failed on exactly Q-12-13 after its HTML assertions passed; the control
passed.

## Implementation scope

The listing post-render pass reads siblings from the output directory.
Only an actual file-not-found for a known page outside the selected set is
routine on a partial run. Use the project index to identify the page and
the selection used for Pass 2, including listing hosts pulled in by the
dependency graph. Do not infer selection from successful outputs, which
would make a selected page with a failed render look unselected. Do not
change preview extraction, scheduling, or strict-mode policy.

## Verification

On Windows the focused listing, strict CLI, and project pipeline suites
passed: 452 tests. A cold render of the actual notes project was also
checked with:

```sh
cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-16-partial-listing-preview-fallback.md --output-dir .strict-listing-verify.EgawNy
```

It exited 0 and reported `Rendered 2 of 2138 files`, with no Q-12-13.
The generated listing HTML was inspected: it included
`href="2026-12-16-partial-listing-preview-fallback.html"`. The plan HTML
contained the correct title, and the unrelated Windows path plan had no
output in the fresh directory.

`cargo clippy -p quarto-core -p quarto --all-targets -- -D warnings`
passed on Windows. The updated error page rendered strictly as a standalone
file; the docs project itself requires staged `docs/examples`, which this
checkout did not have. The full workspace suite was not run.

## Review follow-up

Two sources, `posts/post.md` and `posts/post.qmd`, can share the indexed
href `posts/post.html`. A listing for the Markdown post must not
mistake the selected Quarto post for the listed source. The description
marker now carries the exact project-relative source path separately from
the HTML href. Older markers without that identity continue to warn for
missing output.

With the listing set to `posts/post.md` and `posts/post.qmd` set to
CommonMark, the rebuilt binary ran
`q2 render --strict index.qmd posts/post.qmd` and exited 0. Both generated
files were inspected: the listing showed `Fallback prose from the
Markdown post.` and the rendered CommonMark file contained `Different
post in CommonMark.`. No `posts/post.html` was produced. Before the fix,
the new CLI test failed on Q-12-13 after confirming the same output.

The scoped run passed 468 tests, including the shared-href and damaged
HTML cases. The two table-listing row-count failures also reproduced on
the unchanged Windows 2.0.53 release: in both cases the second body row
appeared as a pipe-delimited paragraph outside the table. Scoped Clippy
passed.
