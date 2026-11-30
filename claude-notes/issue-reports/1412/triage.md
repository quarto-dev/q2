# Issue #1412 — An HTML dependency's stylesheet loses the files it refers to with `url()`, such as fonts

- **GitHub**: https://github.com/quarto-dev/q2/issues/1412
- **Reporter**: \@rich-iannone, 2026-11-26 (written by Claude while adding q2 support to Great Docs)
- **Triage date**: 2026-11-30
- **Branch**: topic branch `issue-1412` in the main checkout (no worktree, at the user's request), based on `main` at `e7ffaccad`
- **Braid strand**: none yet; see Outcome
- **Scope**: both requests in the issue — (1) the `resources` field of `quarto.doc.add_html_dependency`, and (2) copying files that a dependency stylesheet refers to with `url()`/`@import`. The question the user asked to settle is what the Q-11-1 warning means and how the fix should relate to the `resources:` metadata key that q2 already supports.

## Summary

Reproduced on `main`. q2 copies a dependency's `stylesheets` and `scripts` only; `resources` is accepted but ignored with a Q-11-1 warning, and nothing scans the stylesheet for `url()` targets. The font therefore 404s.

The central finding is that **the dependency field `resources` and the metadata key `resources:` are two different features that share a name.** Metadata `resources:` (and `quarto.doc.add_resource`) copies a file to the *same project-relative path* in the output. The dependency field copies a file *into the dependency's own lib directory*, next to its stylesheets and scripts, which is what makes a relative `url(Mono.woff2)` in the stylesheet resolve. Routing the dependency field through the metadata channel would copy the font to the wrong place, as experiment 2 below shows. So the fix is to make dependency `resources` a third kind of dependency file in `store_html_dependencies`, alongside `css:` and `js:`, not to forward it to the project-resources machinery.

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
Yes, for parity: Quarto 1 copies `Mono.woff2` even without the `resources` line, and that is how most extensions ship fonts. This overlaps `bd-dxp854dw`, which was deferred "until a project actually hits it"; this issue is that hit, though for dependency stylesheets rather than `format.html.css`. One scanner (find `url()`/`@import` targets, copy existing local files, relocate `..` paths) should serve both.

## Outcome / recommended next step

Pending the user's agreement with this assessment. Proposed work:

1. **New strand: implement the `resources` field of `add_html_dependency`.** Add `resources: Vec<PathBuf>` to `HtmlDependency`, parse it with the existing `read_dep_files`, move `resources` from `UNSUPPORTED_FIELDS` to `SUPPORTED_FIELDS`, and in `store_html_dependencies` store each file as a third artifact kind (for example `res:{name}[:{version}]:{file}`) at `libs/{name}[/{version}]/{file}`, scope `Project`, never injected as a tag. The collision guard must consider the new prefix, or a resources-only dependency (legal in Q1) is never seen as registered. Update the "Fields not yet supported" section of `docs/guides/authoring/lua-filters.qmd`. Small, single-area change.
2. **Use `bd-dxp854dw` for the `url()` chasing**, widened to cover dependency stylesheets, and link it to the new strand and to #1412. Medium-sized: needs a CSS reference scanner and the `..` relocation rule.
3. **New strand: `quarto.doc.add_resource` resolves relative to the document instead of the Lua script** (Q2 above), `discovered-from` the first.
4. Optional: `bd-mcy2316m` (the `name` sub-field on dependency files is ignored) applies to `resources` entries too; whoever does item 1 may want to do it in the same change, since both touch the file-entry type.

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
