# HTML dependency resources and stylesheet references (issue #1412)

- **Strands**: bd-hpi6v7zt (main), bd-mcy2316m (`name` sub-field), bd-2ly17i0d (`add_resource` path)
- **Branch**: `issue-1412`
- **Triage**: `claude-notes/issue-reports/1412/triage.md` (design, decisions D1–D4, Q1 references)

## Overview

`quarto.doc.add_html_dependency` copies only a dependency's `stylesheets` and `scripts`. Quarto 1 also copies the dependency's `resources`, and every local file the dependency's stylesheets refer to with `url()` or `@import`, into the dependency's directory. Without either, an extension that ships a font with its stylesheet gets a 404 for the font.

This plan lands one PR (decision D4) as a sequence of commits:

1. `name` sub-field on dependency file entries (bd-mcy2316m) — introduces the file-entry type the next phases reuse.
2. The `resources` field (Part A).
3. Copy-time scan of dependency stylesheets (Part B), with a new warning code.
4. `quarto.doc.add_resource` path resolution (bd-2ly17i0d), script-relative as in Quarto 1.
5. Docs and end-to-end verification.

No HTML postprocessing: every file is found by reading a file q2 was explicitly asked to copy.

## Checklist

### Phase 1 — file entries: `name` sub-field (bd-mcy2316m) and source layout (D5)

- [x] Tests first: Lua `{ name = "zoom.min.js", path = "src/zoom.js" }` is extracted with that name; a bare string and `{ path = ... }` default the name to the path's base name; `store_html_dependencies` stores at `libs/{name}[/{version}]/zoom.min.js`; the `ExecuteResult` serde round-trip still accepts the old plain-string form.
- [x] Introduce `DependencyFile { path, name }` in `crates/pampa/src/lua/quarto_doc.rs`. Serialize a file whose name equals its path's base name as a plain string, so stored engine captures stay byte-compatible; deserialize either form.
- [x] Record the registering filter's directory as `base_dir` (moved here from Phase 3; D5 needs it for every file kind).
- [x] Thread it through `extract_html_dependencies`, `store_html_dependencies`, `ts_engine::translate_html_dep`; compute output paths per D5.
- [x] Update docs sentence "The copied file always keeps the base name of its path."

### Phase 2 — `resources` field (Part A)

- [x] Tests first: `resources` no longer warns; a non-array value errors; resources are stored as `res:{name}[:{version}]:{file}` at `libs/{name}[/{version}]/{file}`, scope `Project`; they are not linked or scripted; a resources-only dependency is recognized as already registered on the second call (collision guard), and differing resource bytes count as a collision.
- [x] Move `resources` to `SUPPORTED_FIELDS`; add `resources: Vec<DependencyFile>` (`#[serde(default)]`).
- [x] Store resource artifacts; extend the collision guard to the `res:` prefix.
- [x] Confirm no consumer of `css:`/`js:` prefixes picks up `res:`.

### Phase 3 — stylesheet reference scan (Part B)

- [x] New catalog code `Q-11-8` (lua subsystem) "HTML dependency stylesheet reference not copied", with `docs/errors/lua/Q-11-8.qmd` and its sidebar entry, in the same commit (D3).
- [x] Tests first (unit, in `dependency.rs`, each on a temp directory):
  - an existing sibling `url(Mono.woff2)` is stored next to the stylesheet;
  - a nested `url(fonts/x.woff2)` is stored at `fonts/x.woff2` beside the stylesheet; `url(../fonts/x.woff2)` from `css/player.css`, with `base_dir` the extension root, resolves according to decision D5;
  - quoted, unquoted, and `?#iefix`/`#frag`-suffixed targets resolve;
  - `data:`, `http(s):`, `//host`, `#id`, and `/abs` targets are ignored without a warning;
  - a missing plain `url()` target warns once with Q-11-8;
  - a target escaping `base_dir` warns with Q-11-8 and is not copied;
  - an `@font-face` `src:` list where at least one target exists warns about none (D2 option b); one where none exists warns;
  - a local `@import "other.css"` is copied and scanned; an import cycle terminates;
  - the stylesheet bytes are stored unchanged.
- [x] Implement the scanner (a small module, so `bd-dxp854dw` can reuse it later).
- [x] Referenced files participate in the collision guard (byte comparison) like resources.

### Phase 4 — `add_resource` path resolution (bd-2ly17i0d)

- [x] **Decided 2026-11-30: script-relative (Quarto 1 parity).** q2 documented `quarto.doc.add_resource` as document-relative (`docs/guides/authoring/lua-filters.qmd`, written with bd-o8pr); the user chose Quarto 1's rule, accepting the change to documented behaviour.
- [x] Then: tests first, implement, update docs.

### Phase 5 — docs and end-to-end

- [ ] `docs/guides/authoring/lua-filters.qmd`: describe `resources` and the automatic stylesheet-reference copying; remove `resources` from "Fields not yet supported".
- [ ] End-to-end through `q2 render` on `claude-notes/issue-reports/1412/repro/` (single file and website), output inspected and recorded below.
- [ ] `cargo xtask verify` (full, since `quarto-core` and `pampa` feed the WASM build); Windows clippy cross-check for touched crates.

## Details

### Artifact keys

| Kind | Key | Path |
|---|---|---|
| stylesheet | `css:{name}[:{version}]:{file}` | `libs/{name}[/{version}]/{file}` |
| script | `js:{name}[:{version}]:{file}` | same |
| resource, or a file a stylesheet refers to | `res:{name}[:{version}]:{relpath}` | `libs/{name}[/{version}]/{relpath}` |

### Reference scan rules

Scan `url(...)` and `@import "..."` / `@import url(...)` in each stylesheet, and recursively in each local stylesheet it imports. Strip `?query` and `#fragment` before resolving. Ignore targets with a scheme (`data:`, `http:`, …), protocol-relative `//`, fragment-only `#`, and root-absolute `/`. Resolve the rest against the source stylesheet's directory.

### D5 — output layout (decided 2026-11-30: option A)

Today every dependency file is stored **flat**, by base name: `css/player.css` becomes `libs/player/1.0.0/player.css` (Quarto 1 does the same). That defeats D1. A reference `url(../fonts/x.woff2)` in `css/player.css` points, from the flat copy, at `libs/player/fonts/x.woff2`, outside the dependency directory, so without rewriting the CSS it cannot work. Quarto 1 makes it work by copying such files into a hash-named folder and rewriting the reference; the triage rejected rewriting.

Options:

- **(A) Preserve the source layout.** Store every dependency file at its path relative to the registering filter's directory (`base_dir`): `libs/player/1.0.0/css/player.css`, `libs/player/1.0.0/fonts/x.woff2`. References keep working unchanged, no CSS is rewritten, and the `<link>`/`<script>` href follows the stored path. A file outside `base_dir`, or a dependency without one (engine dependencies), is stored by base name as today. An explicit `name` sub-field is the output path relative to the dependency directory, as in Quarto 1. Changes the output path of any dependency file that lives in a subdirectory of its extension; `dependency.rs` already states q2 makes no promise about this layout.
- **(B) Keep the flat layout and rewrite** escaping references, as Quarto 1 does.
- **(C) Keep the flat layout and warn** on any reference that would leave the dependency directory. Simplest, but the common `css/` + `fonts/` layout then never works.

**Decided: (A).** The user chose to preserve the source layout. Existing tests that register a dependency file from a subdirectory of its filter's directory will see their expected paths move; each such test change is reported.

Output relative path of a dependency file, in order:

1. the explicit `name` sub-field, which must be a relative path with no `..` (else a Lua error);
2. the file's path relative to `base_dir`, after lexical normalization, when it stays inside `base_dir`;
3. the file's base name (today's behaviour; also every engine dependency, which has no `base_dir`).

### D2 — missing-target noise

Inside one `@font-face` block, the `src:` declaration's `url()` targets are a fallback list: warn only when none of them exists. Every other missing target warns individually.

## End-to-end verification (2026-11-30)

`cargo build --bin q2`, then `target/debug/q2 render` on scratch copies; output inspected.

1. The issue's repro (`claude-notes/issue-reports/1412/repro/`), single file: no warning;
   `page_files/libs/player/1.0.0/{Mono.woff2,notes.txt,player.css}`, and `page.html` links
   `page_files/libs/player/1.0.0/player.css`. Same file set as Quarto 1 (under q2's `libs/` layout).
2. The same as a website: `_site/site_libs/libs/player/1.0.0/{Mono.woff2,notes.txt,player.css}`.
3. Extension with `css/player.css` (`url(../fonts/Mono.woff2)`, a missing `Mono.woff` fallback in
   the same `src`, a font with no file, and a missing `url(../img/logo.svg#mark)`) plus
   `quarto.doc.add_resource("fonts/LICENSE.txt")`, as a website:

   ```text
   _site/_extensions/player/fonts/LICENSE.txt
   _site/site_libs/libs/player/1.0.0/css/player.css
   _site/site_libs/libs/player/1.0.0/fonts/Mono.woff2
   <link rel="stylesheet" href="site_libs/libs/player/1.0.0/css/player.css">
   ```

   Two Q-11-8 warnings, for `../img/logo.svg` and for the `Gone` font; none for the missing
   `Mono.woff` fallback. With `diagnostics: {Q-11-8: off}` in `_quarto.yml`, no warning.
