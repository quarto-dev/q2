# Issue #1683 — default listing: item title sits below its date

- **GitHub**: https://github.com/quarto-dev/q2/issues/1683
- **Reporter**: @cscheid (Carlos Scheidegger), 2026-12-22
- **Triage date**: 2026-12-22
- **Branch**: `issue-1683` (topic branch in the main checkout, not a worktree, at the user's request), based on `main` @ `3a9f18058`
- **Braid**: bd-ypn9z103
- **Scope**: the linked item title in `type: default` listings. The grid layout has the same misplaced classes, but #1518 / bd-2x4y6d5g covers it, and its fix there is different (the title stops being a link at all).

## Summary

In a default listing, the title of a linked item renders 25.5px below the
top of the item, lower than its date, and gets a hover anchor link. I
reproduced both at `main`. The template puts `listing-title` and
`no-anchor` on the link, while the stylesheet and the anchor transform
look for them on the heading. **Conclusion: real bug, and the one-line
fix suggested in the issue works.** Two test helpers have to change with it.

## Reproduction

`repro/` is the issue's project plus a second post whose title contains
markup. `with-fix/` is the same project, rendered through copies of the
built-in templates that carry the suggested change.

```bash
(cd repro && q2 render); (cd with-fix && q2 render)
node measure.mjs "$PWD/repro" "$PWD/with-fix"
```

Measured in headless Chromium at 1200px wide. Both posts gave the same
numbers. Offsets are from the top of `.quarto-post`. The Quarto 1 column is
`repro/` without `quarto-required`, rendered by a local development build
(it reports version 99.9.9).

| | Quarto 1 | q2 `main` | q2 with fix |
|---|---|---|---|
| `<h3>` `margin-top` | 0px | 25.5px | 0px |
| `<h3>` `margin-bottom` | 0px | 8.5px | 0px |
| `<h3>` top offset | 0px | 25.5px | 0px |
| `.listing-date` top offset | 2.7px | 4.7px | 4.7px |
| AnchorJS link in the title | no | yes | no |

## Localization

- `crates/quarto-core/src/project/listing/templates/item-default.template:28`
  is the bug. Line 30, the unlinked form, already has the classes on the
  heading.
- `resources/scss/html/templates/quarto-listing.scss:601` holds the
  `h3.listing-title` margin reset that never matches.
- `crates/quarto-core/src/transforms/anchor_sections.rs` honors `no-anchor`
  only on the heading itself, as Quarto 1 does. It needs no change.

The fix:

```diff
-### [$title$]($path$){.no-anchor .no-external .listing-title}
+### [$title$]($path$){.no-external} {.no-anchor .listing-title}
```

## Open questions — resolved during triage

**Which tests does the fix break?** I applied it temporarily and ran the 664
`quarto-core` tests matching `/listing|llms/`: 652 passed and 12 failed, 5 in
`listing_inline_records.rs` and 7 in `listing_glob_resolution.rs`. The failures
come from each file's `listing_titles` helper, which reads the text between
`listing-title">` and the next `<`. That is now the `<a>` tag, so linked titles
come back empty. Both helpers need to skip the link tag. I did not run the rest
of the workspace with the fix applied.

**Does any test pass for the wrong reason afterwards?** Yes, one assertion.
`link_only_records_render_unlinked_cards_and_custom_template_reads_flat_keys`
checks that the page does not contain `no-external listing-title`. After the
fix no default listing contains that string, so the check should be rewritten
to look for a link inside the heading.

**Do titles with markup survive the new syntax?** Yes for the case tried:
emphasis, code and a trailing `#` render the same as before (`posts/p2.qmd`).

**Does List.js still find the title?** The generated options select by the
class name `listing-title`, which is still present once per item, now on the
same element as in Quarto 1. I checked this by reading `listjs.rs`, not by
filtering in a browser.

**Why is the date still 2px lower than in Quarto 1?** The fix does not touch
the date. q2 emits it as a `<span>` inside a `<p>`, and Quarto 1 as a
`<div class="listing-date">` inside a link. That markup difference is the
likely cause, though I did not isolate it. It belongs with the card-structure
port, bd-x7c196m3.

## Outcome / recommended next step

Filed bd-ypn9z103: change line 28, update the two helpers and the assertion
above, and add a regression test that a linked title's `<h3>` has
`no-anchor listing-title` and not `anchored`.

## Verification

Pre-flight was `cargo xtask verify --skip-hub-build` at `3a9f18058`. All 22511
Rust tests passed, then the run stopped at one hub-client WASM test
(`pandocRequest.wasm.test.ts`, a `share_tree_version` mismatch). The local WASM
bundle was stale, which `--skip-hub-build` does not refresh. After
`npm run build:wasm`, the full WASM suite passed (518 tests), and so did the
steps the early stop had skipped (trace-viewer, shared packages, hub MCP,
q2-preview-spa).

## Cross-references

- #1518 / bd-2x4y6d5g: grid cards, including the same misplaced classes
- bd-x7c196m3: port of Quarto 1's default and grid card structure
- bd-d5gss9pz, bd-5kf2dnw4: heading anchors and the `anchored` class

## Resolution

Fixed on this branch as proposed: line 28 of `item-default.template`, both
`listing_titles` helpers, and the assertion. The regression test is
`default_listing_linked_title_classes_are_on_the_heading` in
`listing_title_markup.rs`.
