# Issue #1610 — `categories: numbered` renders no categories sidebar

- **GitHub**: https://github.com/quarto-dev/q2/issues/1610
- **Reporter**: @RyoNakagami (RyoNak), 2026-12-16
- **Triage date**: 2026-12-16
- **Branch**: `issue-1610` (topic branch in the main checkout, not a worktree, at the user's request), based on `main` @ `08e20ef22`. Pre-flight `cargo xtask verify --skip-hub-build` was green there (22347 tests passed) once the R package `gifski` was installed locally.
- **Braid**: bd-g9x7yrbx (related: bd-5vsr, which built the sidebar)
- **Scope**: the categories-sidebar report. The issue's own out-of-scope item (no filtering for `type: table` listings) is already tracked by bd-bl1e00r6 and is not covered here.

## Summary

The issue says that a listing with `categories:` set emits no categories
sidebar. I reproduced this at `main`, but the cause is narrower than the
report suggests. The sidebar was built in May (bd-5vsr,
`CategoriesSidebarTransform`), and for `categories: true`, `unnumbered`
and `cloud` it renders markup identical to Quarto 1's, which is also
identical to the issue's "proposed solution". The repro uses
`categories: numbered`. Q2's parser does not recognize that value, so it
falls through to `Disabled` with no diagnostic. Every variant the
reporter tried (`default`/`grid`/`table`, map and list forms) used
`numbered`, so every one failed the same way.

**Conclusion: real bug with a small fix.** Map `numbered` to the default
(counted) mode, and stop silently disabling the sidebar when the value
is unrecognized.

## Reproduction

Fixture: `claude-notes/issue-reports/1610/repro/` (the issue's project,
verbatim).

```console
$ cd claude-notes/issue-reports/1610/repro
$ q2 render
$ grep -c 'data-categories' _site/index.html
2
$ grep -c 'quarto-listing-category' _site/index.html
0
```

`mode-matrix.sh` renders the fixture once per `categories:` value
(results in `mode-matrix.txt`):

```
true        sidebar-lines=2 q12-diags=0
false       sidebar-lines=0 q12-diags=0
numbered    sidebar-lines=0 q12-diags=0     <- bug
unnumbered  sidebar-lines=2 q12-diags=0
cloud       sidebar-lines=2 q12-diags=0
default     sidebar-lines=2 q12-diags=0     <- accepted, but not a Q1 schema value
bogus       sidebar-lines=0 q12-diags=0     <- silently disabled
```

Output for `categories: true`, which already matches the issue's
proposed markup byte for byte:

```html
<h5 class="quarto-listing-category-title">Categories</h5>
<div class="quarto-listing-category category-default">
<div class="category" data-category="">All <span class="quarto-category-count">(2)</span></div>
<div class="category" data-category="eA==">x <span class="quarto-category-count">(2)</span></div>
<div class="category" data-category="eQ==">y <span class="quarto-category-count">(1)</span></div>
</div>
```

## Localization

- `crates/quarto-core/src/project/listing/config.rs:924`,
  `parse_categories_mode`:

  ```rust
  match value.as_plain_text().as_deref() {
      Some("true" | "default") => ListingCategoriesMode::Default,
      Some("unnumbered") => ListingCategoriesMode::Unnumbered,
      Some("cloud") => ListingCategoriesMode::Cloud,
      _ => ListingCategoriesMode::Disabled,   // `numbered` lands here
  }
  ```

- Quarto 1's schema
  (`external-sources/quarto-cli/src/resources/schema/definitions.yml:1751`)
  allows `boolean | enum: [numbered, unnumbered, cloud]`. Here `numbered`
  is the documented name of the counted list, and `default` is not a
  schema value.
- Quarto 1's parser
  (`external-sources/quarto-cli/src/project/types/website/listing/website-listing-read.ts:216`)
  maps `unnumbered` and `cloud` and sends **every other string** to
  `category-default`, so the sidebar stays on. Q2 sends every other
  string to `Disabled`, the opposite choice.
- Nothing downstream is broken. `CategoriesSidebarTransform`
  (`crates/quarto-core/src/transforms/categories_sidebar.rs`), its
  pipeline slot (`pipeline.rs:2804`) and the template wiring
  (`template.rs:345-363`) all work, as the other rows of the matrix show.
- Q2 does not validate listing options against a schema at render time.
  The Q1 schema exists only as a pampa test fixture
  (`crates/pampa/test-fixtures/schemas/definitions.yml:1511`), so no
  validator catches an unrecognized value either.

## Open questions — resolved during triage

1. **Is the sidebar missing entirely, or only for some inputs?**
   Only for some inputs. The mode matrix shows `true`/`unnumbered`/`cloud`
   rendering the sidebar on the same fixture.
2. **Did L5 (bd-5vsr) drop `numbered` deliberately?** No. The L5 plan
   (`claude-notes/plans/2026-05-06-listings-L5-categories-sidebar.md`)
   never mentions `numbered`. It spells the counted mode `default`
   (line 653), which matches the Q1 style-class name
   `category-default` rather than the Q1 YAML value. This was an
   oversight.
3. **Does the bug affect our own site?** Yes. `docs/errors/index.qmd:20`
   sets `categories: numbered`, so the error-reference page has never had
   its sidebar. The error pages carry `categories:` (389 of them), so the
   fix will turn on a large sidebar for a `type: table` listing. Table
   rows have no `data-categories` and no List.js yet (bd-bl1e00r6), so
   clicking a category there will not filter. Whoever does the fix must
   decide whether that page keeps `numbered` (Q1 parity, non-functional
   clicks for now) or sets `categories: false` until bd-bl1e00r6 lands.
4. **The issue's "Expected behavior" block shows
   `class="quarto-listing-category category-numbered"`.** Q1 never emits
   `category-numbered`. `numbered` maps to `category-default`, as the
   issue's own "Proposed solution" block shows. The fix should emit
   `category-default`, which the existing transform already does.

## Outcome / recommended next step

Filed **bd-g9x7yrbx** (bug, P2). Fix scope:

1. In `parse_categories_mode`, map `numbered` to
   `ListingCategoriesMode::Default`. Keep `default` as an accepted alias,
   since existing Q2 content may use it.
2. For an unrecognized string, emit a warning (a new `Q-12-*` code, with
   a "did you mean" against `numbered`/`unnumbered`/`cloud`) instead of
   disabling silently. Pick the fallback deliberately: Q1 enables
   `category-default`, which is the parity choice.
3. Add a unit test in `config.rs` (`numbered` → `Default`), and add a
   `numbered` case to the listing-pipeline integration test
   (`crates/quarto-core/tests/integration/listing_pipeline.rs`).
4. Docs: `docs/guides/projects/listings.qmd` mentions the sidebar but
   never lists the `categories:` values. Add them there.
5. Decide `docs/errors/index.qmd` (see open question 3).

Proposed reply on GH (to post after the fix, or now if the user wants):
thank the reporter, explain that the sidebar exists and that
`categories: true`/`unnumbered`/`cloud` work today, that `numbered`
specifically is not recognized, and that `categories: true` is a
workaround until the fix lands.

## Verification commands used

```bash
gh issue view 1610 --repo quarto-dev/q2 --json title,body,author,createdAt,labels,comments
braid search 1610; braid search categories; braid search "category sidebar"
braid show bd-5vsr bd-99ru bd-ra5j bd-nbv80e33 bd-754f bd-bl1e00r6
cd claude-notes/issue-reports/1610/repro && q2 render
claude-notes/issue-reports/1610/mode-matrix.sh target/debug/q2
grep -n -A12 "categories:" external-sources/quarto-cli/src/resources/schema/definitions.yml
sed -n 205,236p external-sources/quarto-cli/src/project/types/website/listing/website-listing-read.ts
```

## Cross-references

- bd-g9x7yrbx: this fix.
- bd-5vsr: L5 categories sidebar (closed); plan
  `claude-notes/plans/2026-05-06-listings-L5-categories-sidebar.md`.
- bd-nbv80e33 / PR #816: List.js init and category filtering (cited in
  the issue).
- bd-bl1e00r6: table-listing interactivity (the issue's out-of-scope
  item).
- bd-ujyiclxp / GH #1256: title-block categories linked to the listing
  (cited as related in the issue).
- bd-99ru: localize the sidebar's "Categories"/"All" labels.
