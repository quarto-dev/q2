# Issue #1438 — A dashboard `logo` is written under the project `output-dir`, so `--output-dir` fails

- **GitHub**: https://github.com/quarto-dev/q2/issues/1438
- **Reporter**: @mcanouil (Mickaël Canouil), 2026-12-01
- **Triage date**: 2026-12-01
- **Branch**: `issue-1438` (topic branch in the main checkout, at the user's request; no worktree), based on `main` @ `12161d124`
- **Braid strand**: bd-output-dir-second-root-9qa9bb3c (incidental: bd-dashboard-logo-alt-undefined-s2d1i20m)
- **Scope**: the dashboard `logo` + `--output-dir` failure, plus *why the #1133 fix (#1382) missed it*: an audit of the same bug class and a structural fix proposal.

## Summary

Reproduced on `main`. In a project with `project.output-dir: _site`,
`q2 render index.qmd --output-dir out` fails on a dashboard `logo`:
`output destination <dir>/_site/logo.svg is not under any allowed root (<dir>/out)`.
This is a real bug, and it is not limited to the dashboard logo. The reveal.js `logo` and
listing item images fail the same way. A whole-project render with
`--output-dir` also **flattens the page tree** (`posts/p1.qmd` →
`out/p1.html`). All of these come from one design gap:
`--output-dir` is a *second* output root that runs alongside
`ProjectContext.output_dir`, not a replacement for it. #1382 patched the one consumer
that the #1133 error message pointed at.

## Reproduction

Fixtures are in `claude-notes/issue-reports/1438/repro/`. `_quarto.yml` sets
`project.output-dir: _site`.

```sh
cd claude-notes/issue-reports/1438/repro
q2 render <file> --output-dir out
```

| Fixture | What it exercises | Result on `main` @ 12161d124 |
|---|---|---|
| `index.qmd` | dashboard `logo:` (the issue's repro) | **error**: `_site/logo.svg is not under any allowed root (out)` |
| `revealjs-logo.qmd` | reveal.js `logo:` | **error**: same, `_site/logo.svg` |
| `listing.qmd` (+ `posts/p1.qmd` with `image:`) | listing item image | **error**: `_site/img.svg is not under any allowed root (out)` |
| `body-image.qmd` | body `![](img.svg)` and `![](/img.svg)` | OK: `out/body-image.html`, `out/img.svg` |
| `docs/nested.qmd` | page in a subdirectory | renders, but to **`out/nested.html`**. The `docs/` level is lost. Without the flag it goes to `_site/docs/nested.html`. |
| *(whole project)* `q2 render --output-dir out` | all of the above | 3 errors. `out/` gets `nested.html`, `p1.html`, `body-image.html`, all flattened |

Controls (no `--output-dir`): every fixture renders, and nested pages keep their
subdirectory under `_site/`.

## Localization

### The issue's symptom

`crates/quarto-core/src/revealjs/footer_logo.rs:192` `resolve_config_asset`
is shared by the dashboard logo (`dashboard/mod.rs:133`) and the reveal.js logo. It
asks the resource resolver for the page *URL* but builds the copy *destination*
directly from the project:

```rust
dest: ctx.project.output_dir.join(&rel),   // footer_logo.rs:222
```

The `OutputSink` only accepts writes under the resolver's `site_root`, which
#1382 moved to `out/`. So the destination is refused.

### Sibling sites with the same pattern (`dest = project.output_dir.join(..)`)

- `transforms/listing_generate.rs:508`: listing item images. `inputs.output_dir`
  comes from `&ctx.project.output_dir` (`listing_generate.rs:111`,
  `stage/stages/listing_resolve.rs:106`). **Reproduced failing.**
- `project/website_post_render.rs:246`: page-footer images (website post-render;
  also only in the missing-file diagnostic). Not reproduced, but the same shape.
- `project/orchestrator.rs:1788/1952/2549`: `project.resources` are copied to
  `self.project.output_dir`. Project renders with `--output-dir` would copy
  them into `_site`. Not reproduced.

Further readers of `project.output_dir` that silently compute the wrong thing
under `--output-dir` (wrong hrefs or exclusion roots, no hard error). These were found by
reading the code and not exercised:
`transforms/resource_collector.rs:125` (`root_output_dir` clamp),
`transforms/link_resource_discovery.rs:242`,
`stage/stages/document_profile.rs:81`, `project/listing/feed/stage.rs:134`,
`project/listing/feed/complete.rs` (36 uses), `project/search/writer.rs`,
`project/llms_post_render.rs`, `lmd/dialect.rs:143`
(`quarto.project.output_directory` exposed to Lua filters), and
`stage/context.rs:649` / `render.rs:743` (`output_path()`).
In total there are about 90 non-test reads of `project.output_dir` across about 27 files.

### The flattening

`RenderToFileOptions.output_dir` means "the directory *this page* is written
to". `apply_project_output_dir_to_options` (`render_to_file.rs:821`) fills it
with `project.output_dir.join(<input's subdir>)`, which preserves
`docs/`. The CLI sets the same field to the raw flag value
(`commands/render.rs:1010`). Because the field is already set,
`apply_project_output_dir_to_options` returns early (`:826`), and every page lands
directly in `out/`.

## Why #1382 (the #1133 fix) missed this

1. **It fixed the symptom site, not the source of truth.** #1133's error came from
   the fallback resolver's `site_root`. #1382 changed that one expression to
   `options.output_dir.unwrap_or(&project.output_dir)` and the report's
   `output_dir`. `ProjectContext.output_dir` still says `_site`, and every other
   consumer keeps reading it. The fix created a *second* place that knows the
   output root, so every consumer now has to pick the right one.
2. **The `OutputSink` fails fast on the first bad write.** A render aborts at the
   first refused destination. Fixing that one write makes the render succeed for
   a fixture that has no other offending writes, and the next offender only shows up on a
   page that has one. #1133's repro was `title: Hello` / `Hello.`, which has no
   config-declared assets, no listing and no subdirectory.
3. **The regression test covered one page shape.**
   `output_dir_flag_overrides_project_output_dir`
   (`commands/render.rs:3764`) renders a single top-level page with no assets.
   It could not catch config assets, listings, nested pages or project resources.
4. **No audit of `project.output_dir` readers.** The plan
   (`claude-notes/plans/2026-11-25-render-output-dir-flag-site-root.md`) does not
   list other consumers. A grep would have shown about 90.
5. **`options.output_dir` has two meanings** (CLI site root vs. per-page dir).
   #1382 read it as a site root at `render_to_file.rs:495`, which is only correct
   because that line reads the raw `options` and not `effective_options`. The
   flattening shows the other meaning also leaks.

## Structural recommendation

Do what Quarto 1 does: **resolve the output root once, on the project.**
Quarto 1 writes `flags.outputDir` into `project.output-dir` when it builds the
project context (`external-sources/quarto-cli/src/project/project-context.ts:647`).
Every downstream consumer then sees one value. q2 already uses this pattern
for the book-download path: `book_download.rs:202` sets
`project.output_dir = params.request_dir` before rendering.

Concretely:

1. In `commands/render.rs`, right after `ProjectContext::discover_with_profile`
   (single-doc path `:1083`, project path `:1206`, and the re-discover at
   `:1306`), set `project.output_dir = cwd.join(flag)` when `--output-dir` is
   given and a real project was found. Do **not** also put it in
   `RenderToFileOptions.output_dir` for project renders. Then
   `apply_project_output_dir_to_options` keeps subdirectories, the resolver,
   `OutputSink`, logo, listing, resources, feeds, search and Lua `output_directory`
   all agree, and the flattening goes away.
2. Revert #1382's two special cases (`render_to_file.rs:495` and the
   `RenderReport.output_dir` overrides). They are no longer needed.
3. Keep `RenderToFileOptions.output_dir` for its remaining meaning (a single
   file with no project, which writes beside the flag dir). Consider renaming it
   (`page_output_dir`) so the two meanings cannot be mixed up again.
4. Better: give `ProjectContext` a constructor or builder argument for the output-root
   override, so discovery's input walk also excludes `out/` (Quarto 1
   applies the flag before its input walk). A post-discovery mutation leaves
   discovery excluding `_site/` and not `out/`. That is harmless today (rendered
   output has no `.qmd`) but it is a trap.

Guard rails, so the class cannot come back:

- **Route copy destinations through the resolver.** Add a
  `ResourceResolverContext` method that maps a project-relative path to its
  output destination, and use it at `footer_logo.rs:222`,
  `listing_generate.rs:508` and `website_post_render.rs:246`. The resolver's `site_root`
  is what the `OutputSink` checks against, so building destinations from it
  makes "dest not under allowed root" impossible by construction.
- **A lint** (`cargo xtask lint`) that flags `ResourceCopyIntent { dest: …output_dir.join`.
- **A broad regression test**: one project fixture with a dashboard logo,
  a reveal.js logo, a listing with images, a nested page, and `project.resources`,
  rendered with `--output-dir`. Assert the full output tree and that `_site/`
  is never created. This is the test #1382 lacked.

## Open questions — resolved during triage

- *Does the body-image path have the same bug?* No. `ResourceCollectorTransform`
  derives destinations from `resolver.page_dir()`, and `body-image.qmd`
  copies `img.svg` into `out/`. (Its `root_output_dir` clamp still reads
  `project.output_dir`. It did not misfire here, but the structural fix
  covers it.)
- *Do nested pages keep their subdirectory under `--output-dir`?* No. See
  the flattening above (`docs/nested.qmd` → `out/nested.html`). Quarto 1 keeps
  the subdirectory because it overrides the project output dir instead.
- *Is the `site_root` fix at `render_to_file.rs:495` reading the right options?*
  Yes. It reads the raw `options`, not `effective_options`, so it is the
  flag value and not the per-page dir.
- *Are the `Q-10-2 Undefined variable: rendered.dashboard.logo.{light,dark}.alt`
  warnings on the no-flag render part of this bug?* No. They appear only when
  `logo-alt` is absent (`exp-logo-alt.qmd` adds it and they go away). Filed
  separately as bd-dashboard-logo-alt-undefined-s2d1i20m.

## Pre-flight note

`cargo xtask verify --skip-hub-build` on `main` @ 12161d124: all Rust tests passed
(20802). The hub-client `test:wasm` smoke-all suite failed 10 fixtures
(CSL YAML bibliographies, `pandoc.utils.references`, mermaid theming, layout
panels). The local WASM bundle dates from 2026-11-24, older than the features those fixtures
test (#1427, 2026-11-30), and `--skip-hub-build` does not rebuild it. This is
a stale local artifact, not a HEAD regression, and it does not affect this
triage.

## Outcome / recommended next step

Filed **bd-output-dir-second-root-9qa9bb3c** (P2, bug, related to
bd-ev07t8ws) with the structural fix above. Follow-up from the #1133 work:
bd-ev07t8ws is still `in_progress` although #1382 merged. It should be
closed when this lands, or now.

## Verification commands used

```sh
gh issue view 1438 --repo quarto-dev/q2 --json title,body,author,createdAt,labels,comments
gh issue view 1133 --repo quarto-dev/q2 --json title,body,state,comments
git show 0e2fc4c6f            # #1382, the #1133 fix
grep -rn "project\.output_dir" crates --include='*.rs'
grep -rn "flags?.outputDir" external-sources/quarto-cli/src
cargo build -p quarto
cd claude-notes/issue-reports/1438/repro
for f in index.qmd revealjs-logo.qmd body-image.qmd docs/nested.qmd listing.qmd; do
  rm -rf out _site .quarto; q2 render $f --output-dir out; find out -type f; done
q2 render --output-dir out     # whole project
q2 render docs/nested.qmd      # control: _site/docs/nested.html
q2 render exp-logo-alt.qmd     # logo-alt silences Q-10-2
```

## Cross-references

- GH #1133, PR #1382, bd-ev07t8ws
- `claude-notes/plans/2026-11-25-render-output-dir-flag-site-root.md`
- bd-output-dir-second-root-9qa9bb3c, bd-dashboard-logo-alt-undefined-s2d1i20m
- Quarto 1: `external-sources/quarto-cli/src/project/project-context.ts:647`
