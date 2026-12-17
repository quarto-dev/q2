# Issue #1412 — An HTML dependency's stylesheet loses the files it refers to with `url()`, such as fonts

- **GitHub**: https://github.com/quarto-dev/q2/issues/1412
- **Reporter**: \@rich-iannone, 2026-11-26 (written by Claude while adding q2 support to Great Docs)
- **Triage date**: 2026-11-30
- **Branch**: topic branch `issue-1412` in the main checkout (no worktree, at the user's request), based on `main` at `e7ffaccad`
- **Braid strand**: bd-hpi6v7zt (fix); bd-2ly17i0d (`add_resource` path resolution)
- **Scope**: both requests in the issue — (1) the `resources` field of `quarto.doc.add_html_dependency`, and (2) copying files that a dependency stylesheet refers to with `url()`/`@import`. The question the user asked to settle is what the Q-11-1 warning means and how the fix should relate to the `resources:` metadata key that q2 already supports.

## Summary

Reproduced on `main`. q2 copies a dependency's `stylesheets` and `scripts` only; `resources` is accepted but ignored with a Q-11-1 warning, and nothing scans the stylesheet for `url()` targets. The font therefore 404s.

The central finding is that **the dependency field `resources` and the metadata key `resources:` are two different features that share a name.** Metadata `resources:` (and `quarto.doc.add_resource`) copies a file to the *same project-relative path* in the output. The dependency field copies a file *into the dependency's own lib directory*, next to its stylesheets and scripts, which is what makes a relative `url(Mono.woff2)` in the stylesheet resolve. Routing the dependency field through the metadata channel would copy the font to the wrong place, as the experiment under Q1 below shows. So the fix is to make dependency `resources` a third kind of dependency file in `store_html_dependencies`, alongside `css:` and `js:`, not to forward it to the project-resources machinery.

## Reproduction

The issue's script, verbatim, is in `repro/` (`page.qmd` plus `_extensions/player/`).

```sh
cp -R claude-notes/issue-reports/1412/repro /tmp/r && cd /tmp/r
q2 render page.qmd
find page_files -type f | grep player
```

q2 0.47.0 at `e7ffaccad`:

```text
Warning [Q-11-1]: add_html_dependency: field 'resources' is not yet supported and will be ignored
page_files/libs/player/1.0.0/player.css
```

`page.html` links `page_files/libs/player/1.0.0/player.css`, whose `url(Mono.woff2)` points at a file that does not exist.

Quarto 1 (dev build, `quarto --version` reports 99.9.9) on the same input:

```text
page_files/libs/quarto-contrib/player-1.0.0/notes.txt
page_files/libs/quarto-contrib/player-1.0.0/Mono.woff2
page_files/libs/quarto-contrib/player-1.0.0/player.css
```

The output was inspected for both; it matches the issue.

## Localization

q2:

- `crates/pampa/src/lua/quarto_doc.rs:60-63` — `SUPPORTED_FIELDS` / `UNSUPPORTED_FIELDS`. `resources` is in the second list, so it passes the unknown-field check and triggers the warning at line 304.
- `crates/pampa/src/lua/quarto_doc.rs:25-38` — `HtmlDependency` has only `name`, `version`, `stylesheets`, `scripts`. `read_dep_files` (line 172) already parses the exact shape `resources` needs (string or `{path = ...}` table, resolved against the script directory).
- `crates/pampa/src/lua/quarto_doc.rs:419-447` — `extract_html_dependencies`, the Lua-to-Rust handoff.
- `crates/quarto-core/src/dependency.rs:92-257` — `store_html_dependencies` stores `css:{name}[:{version}]:{file}` and `js:...` artifacts at `libs/{name}[/{version}]/{file}`, scope `Project`. The name-collision guard (around line 123) looks only at the `css:` and `js:` prefixes.
- No CSS reference scanner exists in `quarto-core`. `bd-dxp854dw` (open, P2) already tracks `url()`/`@import` chasing for *user* stylesheets copied by the `format.html.css` fix.

Quarto 1 (`external-sources/quarto-cli` at `cda410214`):

- `src/resources/pandoc/datadir/init.lua:844-890` — `add_html_dependency` resolves `scripts`, `stylesheets` and `resources` with the same `resolveFileDependencies` helper (each entry becomes `{name, path}`; `name` defaults to the basename) and writes them all into the dependency record.
- `src/command/render/pandoc-dependencies-html.ts:246-265, 362-365` — every dependency file, `resources` included, goes through one `copyFile` that copies into the dependency directory `libs/quarto-contrib/{name}-{version}/{file.name}`. Resources are copied but not injected as tags.
- `pandoc-dependencies-html.ts:372-386, 412-445` — `copyDependencyFile` runs `processCssFile` on every copied stylesheet of an external (Lua-registered) dependency: each `url()`/`@import` target that exists relative to the *source* stylesheet is copied next to the *copied* stylesheet. A reference containing `..` is relocated into a hash-named subfolder and the CSS is rewritten to match. This scan is one level deep (it does not follow into an imported stylesheet), and it runs regardless of whether `resources` is set.
- `init.lua:950-952` and `src/resources/lua-types/quarto/doc.lua` — `quarto.doc.add_resource(path)` resolves `path` relative to the **Lua script** (`resolvePathExt`).

## Open questions — resolved during triage

**Q1. Is the dependency field `resources` the same feature as metadata `resources:`, such that the Lua field could feed the existing channel?**
No. Experiment: replace the `resources` field with the existing `quarto.doc.add_resource` (the Lua face of the metadata channel), in a website project (`_quarto.yml` with `type: website`), passing the font by its document-relative path `_extensions/player/Mono.woff2`.

```text
_site/_extensions/player/Mono.woff2
_site/site_libs/libs/player/1.0.0/player.css
```

The font is published, but at its mirrored source path. The stylesheet in `site_libs/libs/player/1.0.0/` still requests `site_libs/libs/player/1.0.0/Mono.woff2` and gets a 404. Quarto 1 produces the same mirrored copy for `add_resource` (`_site/_extensions/player/Mono.woff2`), so this is the intended meaning of that channel in both versions, not a q2 gap. A dependency resource must land in the dependency directory. In a single-file render (no output directory) the metadata channel copies nothing at all, while Quarto 1 still populates `page_files/libs/...`.

**Q2. Does q2's `add_resource` match Quarto 1's path resolution?**
No — a separate parity bug found while answering Q1. Experiment: an extension filter calls `quarto.doc.add_resource("Mono.woff2")`, a path relative to the filter.

- Quarto 1: resolves against the script directory; no error.
- q2: resolves against the *document* directory and fails the render:
  `Error: Declared resource '.../Mono.woff2' does not exist on disk`.

The comment above `add_resource` in `crates/pampa/src/lua/quarto_doc.rs` (around line 373) says document-relative is "Q1 parity", which contradicts both `init.lua` (`resolvePathExt`) and Q1's own API docs ("relative to the Lua script calling this function"). This deserves its own strand; it does not block #1412.

**Q3. What is Q-11-1, and is it the right code for this warning?**
Q-11-1 is the catch-all for diagnostics *a Lua filter emits* (`docs/errors/lua/Q-11-1.qmd`: "the underlying filter is the source of the message"). The unsupported-field warning is emitted by q2 itself, but it goes out through `quarto.warn` from inside the `add_html_dependency` Rust closure, so it inherits the filter code. The text is accurate (the field really is dropped, which was a deliberate choice in `claude-notes/plans/2026-08-14-add-html-dependency-version.md`, decision 5), but the code misattributes the message to the extension author. Once `resources` is implemented the warning stops firing for it; `meta`, `links`, `serviceworkers` and `head` remain. Giving those a q2-owned code is optional polish.

**Q4. Is CSS `url()` chasing needed in addition to `resources`?**
Yes, for parity: Quarto 1 copies `Mono.woff2` even without the `resources` line, and that is how most extensions ship fonts. This overlaps `bd-dxp854dw`, which was deferred "until a project actually hits it"; this issue is that hit, though for dependency stylesheets rather than `format.html.css`.

**Q5. Does Quarto 1 find these references by post-processing the rendered HTML?**
No. q2 deliberately has no HTML/DOM postprocessing stage (`AGENTS.md`, "No DOM postprocessor"), so this mattered. Quarto 1 scans the *stylesheet file* at the moment it copies it, never the HTML:

- dependency stylesheets: `copyDependencyFile` calls `processCssFile` (`pandoc-dependencies-html.ts:372-386`), only for external (Lua-registered) dependencies;
- user stylesheets copied as project resources: `copyResourceFile` calls `handleCssReferences` (`src/project/project-resources.ts:66-82`).

The only other callers of the CSS scanners (`cssFileResourceReferences`) are `quarto inspect` and the preview file watcher. Quarto 1 does scan rendered HTML for `src`/`href` targets to discover *document* resources, but that is a separate mechanism and CSS chasing does not go through it. So q2 can match Quarto 1 by scanning at copy time, in `store_html_dependencies`, which already reads each stylesheet's bytes.

## Fix design

Agreed with the user on 2026-11-30. Two parts, both inside `store_html_dependencies` (`crates/quarto-core/src/dependency.rs`) plus the Lua parsing in `crates/pampa/src/lua/quarto_doc.rs`.

### Part A — the `resources` field

- Add `resources: Vec<PathBuf>` to `HtmlDependency`; parse with the existing `read_dep_files`; move `resources` from `UNSUPPORTED_FIELDS` to `SUPPORTED_FIELDS`; carry it through `extract_html_dependencies`.
- Store each file as a third artifact kind (for example `res:{name}[:{version}]:{file}`) at `libs/{name}[/{version}]/{file}`, scope `Project`. It is copied but never injected as a `<link>` or `<script>` tag (Quarto 1 does the same).
- The name-collision guard must consider the new prefix, or a dependency that declares only `resources` (legal in Quarto 1) is never seen as registered, and its byte comparison must include resource files.
- `resources` is the explicit escape hatch for files the stylesheet scan cannot see, mainly files a script loads at runtime.

### Part B — copy-time scan of dependency stylesheets

For each stylesheet being stored, scan its bytes for `url(...)` and `@import` targets. Skip targets that are not local relative paths (`data:`, `http:`/`https:`, protocol-relative `//`, fragment-only `#...`, and root-absolute `/...`). Resolve each remaining target against the *source* stylesheet's directory (strip any `?query` or `#fragment` first; Quarto 1 does not, and silently misses such references):

- **Exists, inside the dependency's source directory** (the directory of the registering filter, or the stylesheet's own directory; see decision D1): store it under the same relative path below `libs/{name}[/{version}]/`, as a `res:` artifact. The reference keeps working unchanged, so **the CSS is never rewritten**.
- **Does not exist:** warn, naming the stylesheet and the reference. Quarto 1 leaves these silently.
- **Escapes the dependency directory** (`../fonts/x.woff2`): warn and do not copy. Quarto 1 instead copies into a hash-named folder and rewrites the CSS. Not rewriting keeps the author's bytes intact and keeps the collision guard's byte-for-byte comparison meaningful (a rewritten stylesheet would compare unequal to its own source on the next registration). The warning tells the author to move the file under the extension directory.
- **`@import` of a local stylesheet:** copy it and scan it too, recursively, with a visited set to stop cycles. Quarto 1 stops after one level; there is no reason to repeat that.

This reads only files q2 was explicitly told to copy. It adds no HTML postprocessing, and every reference it cannot honor produces a warning. The one gap it cannot warn about (files loaded by JavaScript) is covered by `resources`.

The same scanner should later serve `bd-dxp854dw` (stylesheets copied by the `format.html.css` fix), with "escapes" measured against the project root instead of the dependency directory. That reuse is a follow-up, not part of this fix.

### Tests (write first)

- Unit tests in `dependency.rs`: the `resources` field stores `res:` artifacts at the right path; a resources-only dependency participates in the collision guard; scan copies an existing `url()` target and a nested `fonts/x.woff2` target; ignores `data:`/`http:`/`/abs` targets; warns on a missing target; warns and skips on a `..` target; follows a local `@import` and terminates on an import cycle; strips `?#iefix`-style suffixes.
- Lua unit test in `quarto_doc.rs`: `resources` no longer warns, and still rejects a non-array value.
- End-to-end through the binary: the `repro/` fixture produces `page_files/libs/player/1.0.0/{player.css,Mono.woff2,notes.txt}`, plus the website variant under `_site/site_libs/libs/player/1.0.0/`.
- Docs: replace `resources` in the "Fields not yet supported" section of `docs/guides/authoring/lua-filters.qmd` with a short description of `resources` and of the automatic `url()` copying.

## Decisions

- **D1. What counts as the dependency's directory for the escape rule?** *Decided (2026-11-30):* the directory of the filter that registered the dependency (usually the extension root), falling back to the stylesheet's own directory when the script directory is unknown. The stylesheet's own directory was rejected because it would forbid the common `css/player.css` → `../fonts/x.woff2` layout.
- **D2. Warning noise for missing targets.** *Open.* Vendored CSS often names several font formats in one `src:` list (`woff2`, `woff`, `ttf`, `eot`) while the extension ships only one. Options: (a) warn per missing target; (b) inside one `@font-face` `src:` list, warn only if *no* listed target exists; (c) one aggregated warning per dependency. The user leaned to (a), on the reasoning that a warning with a code can be turned off with `diagnostics:` metadata, and that turning it off for one extension would leave other extensions' warnings alone. Checked against the suppression mechanism (`crates/quarto-core/src/diagnostic_policy.rs`):
  - The first half holds: a coded warning can be silenced with `diagnostics: {Q-x-y: off}` in `_quarto.yml`, `_metadata.yml`, or front matter.
  - The second half does not. A policy is keyed **only by code**, and is resolved from the document's *merged* metadata. Nothing records which extension a diagnostic came from. A `diagnostics:` entry written in an extension's `contributes.metadata` becomes an ordinary low-precedence layer of that merge (`extension_contribution_layers` in `crates/quarto-core/src/metadata_layers.rs`, which takes every extension in the document's discovered set, not only the ones it uses). So it silences the code for every extension in every document it reaches. A filter-only extension such as the one in this issue has no `contributes.metadata` at all unless its author adds one.
  - Experiment (website with `a.qmd` and `b.qmd`, both containing a lone `[bare text]`): with `diagnostics: {Q-2-49: off}` in `a.qmd` only, the render reports Q-2-49 for `b.qmd` alone, so front-matter suppression is scoped to its document. After adding `_extensions/quiet/_extension.yml` with `contributes.metadata.diagnostics.Q-2-49: off`, an extension no document uses, the render reports no Q-2-49 at all.
  - Volume: a dependency is stored per document, and cross-document dedup of identical warnings is not implemented (`bd-k2ox4tqq`). With (a), one vendored stylesheet missing three font formats prints three warnings on every page of a website that uses the extension.
- **D3. Diagnostic codes.** *Decided:* one new catalog code for "dependency stylesheet reference not copied" (missing or escaping), with its docs page and sidebar entry in the same commit, per the `error-docs-*` lint rules. Moving the remaining unsupported-field warning off Q-11-1 is left out.
- **D4. Scope of the fix PR.** *Decided:* a single PR covering Parts A and B, the `add_resource` path bug (`bd-2ly17i0d`), and the ignored `name` sub-field (`bd-mcy2316m`), organized as separate commits.

## Outcome / recommended next step

Real bug, fix designed above, to land as one PR (D4); filed strands:

1. bd-hpi6v7zt — Parts A and B (#1412).
2. `bd-dxp854dw` annotated: the scanner built here should be reused for `format.html.css` stylesheets.
3. bd-2ly17i0d — `quarto.doc.add_resource` resolving relative to the document instead of the Lua script (Q2), `discovered-from` the main strand.
4. `bd-mcy2316m` (the `name` sub-field on dependency files is ignored) applies to `resources` entries too; linked as related.

## Implementation

Planned and implemented on branch `issue-1412`: `claude-notes/plans/2026-11-30-html-dependency-resources.md`. Two further decisions were taken while planning: D5 (dependency files keep their layout relative to the registering filter, so no CSS is ever rewritten) and script-relative `quarto.doc.add_resource` (Quarto 1 parity, replacing q2's documented document-relative rule). The plan records the end-to-end verification.

## Verification commands used

```sh
gh issue view 1412 --repo quarto-dev/q2 --json title,body,author,createdAt,labels,comments
cargo xtask verify --skip-hub-build            # pre-flight
target/debug/q2 render page.qmd                # repro, scratch copy of repro/
quarto render page.qmd                         # Quarto 1 comparison
# add_resource experiments: player.lua variants calling
#   quarto.doc.add_resource("Mono.woff2")                     (script-relative)
#   quarto.doc.add_resource("_extensions/player/Mono.woff2")  (document-relative)
# single-file and with `project: type: website`, under both q2 and Quarto 1
braid search "add_resource"; braid search "css url"; braid search "add_html_dependency"
```

## Cross-references

- `bd-dxp854dw` — `url()`/`@import` chasing for copied user stylesheets (open)
- `bd-format-css-not-copied-crn3bjdz` — `format.html.css` copy and rebase
- `bd-add-html-dependency-version-5tnub5ds` — `version` support; decision to keep warning on the other fields
- `bd-mcy2316m` — `name` sub-field on dependency files ignored
- `bd-o8pr` — project resources (the metadata `resources:` channel)
- `claude-notes/plans/2026-08-14-add-html-dependency-version.md`
- `claude-notes/plans/2026-05-03-project-resources.md`
