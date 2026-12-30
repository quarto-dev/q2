---
title: '`format: emiljs`: emil.js decks with a source-mapped intermediate (bd-hl0wpunb)'
date: 2026-12-29
description: 'Plan for an emil.js slide format in Q2: qmd is lowered to emil.js Markdown plus a source-map sidecar, emil.js builds the HTML, and canvas-editor edits to the intermediate are mapped back into the qmd.'
status: done  # all six phases landed 2026-12-29, one commit per phase
braid:
  strand: bd-hl0wpunb
---

**Strand:** bd-hl0wpunb (epic). **Sources read:** `external-sources/emil.js` at `d428a44`
(`DESIGN-emil-js.md`, `packages/contract/SPEC.md`, `packages/core`, `packages/react`,
`packages/editor`, `packages/cli/src/embed.ts`, `skills/emiljs-from-quarto/`,
`implementation/QUARTO-FORMAT.md`), the Quarto 1 implementation at
`external-sources/quarto-cli-emiljs` (`EmilHvitfeldt/quarto-cli`, branch `feature/emiljs-format`, `bf3ca9d`),
and this repository at `81da9e6b8`. **Follow-up:** bd-15gf1hv8 (npm packages instead of vendored builds).

## Overview

emil.js is a slide library whose only input is a Markdown file and whose only HTML producer
is its own compiler. Its canvas editor has no model of its own: every action is a text change to that
Markdown file. This plan adds `format: emiljs` to Q2 in the shape that follows from those two facts:

```text
deck.qmd ──forward──▶ deck-emiljs.md  +  deck-emiljs.map.json ──emil.js──▶ deck.html
   ▲                        │ (canvas editor edits the .md)
   └────────reverse─────────┘  diff(old .md, new .md) + sidecar ⇒ edits to the qmd
```

Three goals, in order of delivery:

1. **Forward pass.** `q2 render` and `q2 preview --static` produce an emil.js deck from a qmd.
2. **Live preview.** Quarto Hub and `q2 preview` show the deck, rendered in the browser from the intermediate.
3. **Bidirectional editing.** The emil.js canvas editor runs over the intermediate in Quarto Hub, and its edits
   land in the qmd in automerge so that re-running the forward pass gives the edited intermediate.

Phases 0 to 2 are useful alone. Phases 3 to 6 build the round trip.

## What the reading established

### emil.js

- **Dialect.** `---` fences are YAML only: the first is the document block, and one at the start of a slide
  is that slide's block. `***` separates slides, and a heading never does. Unknown YAML keys fail the build.
  Fenced divs, bracketed spans and `{...}` attributes use Pandoc's syntax, so `.columns`, callouts,
  `.panel-tabset`, `::: notes`, `.aside`, pipe tables and `$...$` math copy over unchanged.
  The mapping from Quarto revealjs is written down in `skills/emiljs-from-quarto/references/`
  (`convert-structure.md`, `convert-content.md`), with worked `before.qmd` / `after.md` pairs.
- **No footnotes, no `. . .`, no heading-based splitting, no per-heading options.** Those need lowering.
- **The compiler.** `buildDeck({ input, outFile, assets, theme, onWarning, extensions })`
  (`packages/cli/src/embed.ts`) is synchronous, reads and writes files, and ships as a single file,
  `emiljs-build.mjs`, made for Quarto 1 to vendor. It renders code with Shiki and math with KaTeX itself.
- **Quarto 1 does the same thing**, and its source is now read (next section).
- **The editor.** `<Deck source onChange>` (`@emiljs/react`) holds a parsed deck: per slide a `source` string,
  a frontmatter map, and block anchors that are *line ranges* in `source` (`BlockAnchor`, SPEC A12).
  `@emiljs/editor` edits by splicing line ranges and by a few fixed rewrites:
  wrap a block in `::: {left= top= width= height=}`, patch a fence's attributes, set a slide key,
  reorder blocks or slides. `serialize(deck)` gives the new file. Unchanged frontmatter keeps its original text.
  It already has `locked=true` on blocks and slides, which the editor honors.
- **Packaging.** All packages are `0.1.0`, MIT, and not on npm. `@emiljs/editor-app` is a Tauri desktop app over a
  `StorageAdapter` interface with no browser implementation yet.

### The Quarto 1 implementation

`src/format/emiljs/`, `src/command/render/output-emiljs.ts`, `src/resources/filters/quarto-post/emiljs.lua`,
`src/resources/filters/customnodes/emiljs.lua`, and 24 smoke documents in `tests/docs/smoke-all/emiljs/`.

- **Pipeline.** A Markdown-family format with `pandocTo: commonmark_x`, output extension `html`,
  `echo: false`, `warning: false`, `fig-width: 10`, `fig-height: 5`, `prefer-html: true`. The recipe runs
  `buildDeck` on `<stem>-emiljs.md`, which is deleted unless `keep-emiljs: true`.
- **Its qmd is emil.js-shaped, not revealjs-shaped.** Only a top-level horizontal rule starts a slide.
  A heading never does. There is no generated title slide: `author`, `date` and the rest are dropped.
- **Slide options are the first block of a slide,** written one of three ways: a `---` YAML block
  (a pre-Pandoc text pass, `protectSlideOptions`, hides it from Pandoc), an ```` ```emiljs ```` fence, or
  ```` ```{.yaml .slide} ````. One that is not first in its slide is dropped with a message.
- **Document keys passed through:** `title`, `theme`, `aspect`, `dir`, `writing-mode`, `autoplay`, `style`,
  `fonts`, `defaults`, `vocabulary`, `extensions`, `lang`; and `footer`, `logo`, `slide-number` move under
  `defaults:`.
- **Fixups.** Quarto-internal classes and keys are stripped (`cell-*`, `quarto-*`, `fig-*`, `layout*`, ...).
  Image `width`/`height` become inline CSS (emil.js reserves the bare names). `.column` widths lose the `%`.
  Raw HTML blocks become `{=html}` fences. Floats become content plus a `{.caption}` paragraph, with the
  caption as fallback alt text. Layout panels become `.columns`. Callouts become
  `::: {.callout-TYPE}` with a `{.callout-title}` paragraph. Cross-reference links become plain text.
  Code blocks keep only their language. Footnotes are removed with a warning. Steps are emil.js's own
  `{.step}` syntax, passed through; there is no `. . .` or `.fragment` mapping.
- **emil.js `extensions:`** are loaded by the host (Deno) and handed to `buildDeck`.

### Q2

- **A native format is a `FormatIdentifier` plus a `PipelineProfile`.** The touch points are listed under
  Phase 1. `dashboard` (`2026-11-03-dashboard-format-port.md`) is the most recent complete example.
  An extension cannot deliver this format: custom writers are rejected (Q-16-19).
- **pampa already reads the dialect's attribute forms.** A probe (`pampa -t json`) on
  `para {.caption}`, `- item {.step}` and `::: {left=10 top=20 width=30}` gave a `Para` with attributes,
  a `BulletList` with `itemAttr`, and a `Div` with the three key-values. `***` is a `HorizontalRule`.
  A `---` YAML block in the middle of a document is merged into the document metadata and leaves no block behind.
- **The qmd writer can report positions**, one piece per top-level block
  (`write_with_source_info`, `crates/pampa/src/writers/qmd.rs:3758`). It canonicalizes syntax
  (`***` comes out as `---`, attribute values gain quotes) and writes nothing for a `CustomNode`.
  Finer tracking is planned and not built (`2026-06-18-qmd-per-line-provenance.md`).
- **No JavaScript engine is embedded**, and a test keeps V8 out of `Cargo.lock`
  (`crates/quarto-system-runtime/src/lib.rs:123`). Natively there is a Node 24+ subprocess
  (`quarto-node-discovery`; one-shot use in `extension/build.rs:421`). In WASM there are JS bridges, with
  `compile_sass` as the model of one operation with a native and a browser implementation.
- **Preview editing today is AST-based.** The preview posts a block's SourceInfo and new qmd text;
  `apply_node_edit` splices the untransformed AST and `incremental_write` produces a whole new qmd, which JS
  diffs into automerge (`ReactPreview.tsx` `handleSetAst`, `useAutomergeSync.ts` `handleContentRewrite`).
  It is not wired into reveal decks. The only verb is "replace one block"; insert, delete and reorder are
  designed and unbuilt (`2026-06-18-boundary-splice-edit-design.md`).
- **`SourceInfo` does not say whether bytes were copied.** `preimage_in` is a claim about offsets.
  The sidecar needs its own verbatim flag.
- **Offsets differ by layer:** UTF-8 bytes in Rust, UTF-16 units in JS and automerge.

## Decisions (Carlos, 2026-12-29)

1. **`q2 render` runs emil.js in a Node subprocess.** Node becomes a requirement of this format, as `pandoc` is
   for others.
2. **Quarto 1's implementation is the reference** for content fixups and document keys, and its smoke
   documents are fixtures.
3. **emil.js is vendored from its current `main`.** bd-15gf1hv8 tracks the move to npm.
4. **The qmd stays close to `format: revealjs`.** Headings start slides. A slide's options are a Q2
   block-level metadata block inside the slide, so the YAML moves between qmd and intermediate as text.
5. **Small emil.js changes can be requested.** The candidates are in D9.
6. **The editor is the `@emiljs/editor` overlays inside our preview,** so it works in a WASM-only deployment
   such as quarto-hub.com.
7. **The intermediate lives under `.quarto/`** and is written next to the output with `keep-md: true`. (Phase 1 uses `keep-emiljs: true`; see the notes under Phase 1.)
8. **Phase 2 order:** `_brand.yml` and SCSS, then websites that contain decks. Extension formats and emil.js
   `extensions:` come later; D10 records why nothing here blocks them.

## Design

### D1. The intermediate file is the interface

The forward pass ends in two artifacts and nothing in Q2 writes emil.js HTML.

- `<stem>-emiljs.md`: a complete emil.js deck. Same name as Quarto 1.
- `<stem>-emiljs.map.json`: the sidecar (D4).

Consequences:

- Q2 keeps a short transform list for this format. It runs what only Quarto can do (includes, shortcodes,
  engines, user filters, cross-references, citations) and skips everything emil.js renders itself
  (callouts, tabsets, columns, code highlighting, math, the title block, sectioning, Bootstrap).
- Themes are emil.js themes. Q2's SCSS and Bootstrap layers do not apply. `_brand.yml` maps onto emil.js
  `style:` tokens and `fonts:` later (Phase 2).
- The browser can build the deck from the intermediate with `@emiljs/react`, so the live preview needs no HTML from Rust.

### D2. Lowering: qmd AST to the dialect

One transform, `emiljs-lower`, late in the pipeline. The table is the contract; each row gets a golden test.
*Identity* rows need no rewrite because the qmd syntax is already dialect syntax. *Q1* rows copy Quarto 1's
behavior. *Q2* rows are where decision 4 departs from it.

| qmd | Intermediate | Source |
|---|---|---|
| Top front matter | Document block with Quarto 1's key list; `footer`, `logo`, `slide-number` under `defaults:` | Q1 |
| `author`, `date`, `subtitle` | Dropped; no generated title slide | Q1 |
| Heading at `slide-level` | `***` before it (none before the first slide) | Q2 |
| Heading above `slide-level` | Its own slide | Q2 |
| Top-level `---` / `***` rule | `***`; directly before a slide heading it adds no second break | Q1 and Q2 |
| Rule inside a block | `<hr>` | Q1 |
| Block metadata, first block after the slide's heading (or first block of a headingless slide) | The slide's `---` block, moved above the heading, YAML text unchanged | Q2; D5 |
| Block metadata anywhere else in a slide | Dropped with a diagnostic | Q1 |
| ```` ```emiljs ```` and ```` ```{.yaml .slide} ```` as a slide's first block | The slide's `---` block | Q1; read for portability, never written by the reverse pass |
| `::: {left= top= ...}`, `{.step}`, `at=`, `.incremental`, `{.caption}`, `.columns`, `::: notes`, `.aside`, `.panel-tabset`, bracketed spans | *identity* | |
| `.column width="40%"` | `width=40` | Q1 |
| Image `width` / `height` | `style="width: …"` | Q1 |
| Figure or table float | Content and a `{.caption}` paragraph; caption as fallback alt | Q1 |
| Layout panel | `.columns` per row | Q1 |
| Callout | `::: {.callout-TYPE}` | Q1 writes a `{.callout-title}` paragraph; emil.js now reads a heading or `title=` too, which is *identity* when the author wrote it that way |
| Quarto-internal classes and keys | Stripped | Q1 |
| Code cell | Echoed source as a plain fence, outputs as Markdown or a `{=html}` fence | Q1; opaque (D6) |
| Cross-references, citations | Resolved plain text | Q1; opaque inline runs |
| Shortcodes, includes | Their expansion | opaque |
| Footnotes | Removed, with a warning | Q1; a later item turns them into an `.aside` |
| `. . .`, `.fragment`, `.absolute`, heading attributes such as `background-color` | A diagnostic naming the emil.js form | Not mapped in v1 |

"Headings start slides" uses the boundary rule of `build_reveal_slides` (`crates/quarto-core/src/revealjs/slides.rs`),
so `slide-level` means the same thing in both formats.

**A Quarto 1 deck renders differently only where it has two slide-level headings in one slide.**
`slide-level: 0` turns heading splitting off and gives Quarto 1's behavior exactly.

### D3. The dialect writer copies source bytes when it can

Canonicalizing writers make poor intermediates for a round trip: every reformatted byte is a byte the
reverse pass has to explain. The writer therefore has two modes per block.

- **Verbatim.** The block comes from the main file, is structurally equal to its node in the untransformed
  AST, and needs no lowering. The writer copies its source bytes.
- **Written.** Anything else goes through a dialect writer, a variant of the qmd writer with emil.js's
  choices (`***`, unquoted numeric attributes, nested fences with one more colon per level).

Verbatim is decided per top-level block of a slide first. Phase 3 pushes it into children of divs, so that a
paragraph inside `.column` is still verbatim when the column wrapper is not.

This is the same idea as the incremental writer's `Verbatim` / `Rewrite` split, applied to a different
target. The check "these bytes parse to this node in the dialect too" is a property test over the corpus:
emil.js's own parser must agree, which a Node-driven conformance test verifies (Phase 1).

### D4. The sidecar

A flat list of segments that tiles the intermediate file completely, in order.

```json
{
  "version": 1,
  "source": { "path": "deck.qmd", "sha256": "…" },
  "output": { "path": "deck-emiljs.md", "sha256": "…" },
  "units": "utf8-bytes",
  "segments": [
    { "out": [0, 41],   "kind": "derived",  "lens": "document-config", "src": [0, 58] },
    { "out": [41, 48],  "kind": "glue" },
    { "out": [48, 120], "kind": "verbatim", "src": [60, 132], "slide": 1, "block": 0 },
    { "out": [120, 127],"kind": "derived",  "lens": "slide-break", "src": [134, 134] },
    { "out": [127, 301],"kind": "opaque",   "by": "jupyter-output", "src": [140, 215], "slide": 2, "block": 0 }
  ]
}
```

- `verbatim`: `out` and `src` hold identical bytes. An edit inside maps by offset arithmetic.
- `derived`: produced from `src` by a named lens (D5). Edits go through that lens's inverse.
- `opaque`: produced by something Quarto ran. `src` is the range that owns it (the cell, the shortcode,
  the include line). The interior cannot be edited; the segment as a whole can be moved, wrapped or deleted.
- `glue`: separators and blank lines the writer added. No source.
- Segments from another file (includes) carry `file` and are opaque from the parent in v1.
- Hashes bind a sidecar to exact inputs. A reverse call with a stale sidecar is refused.
- The WASM boundary converts to UTF-16; the file on disk stays in bytes.

Not `SourceInfo` serialized as-is: it lacks the verbatim bit and the lens name, and consumers in TypeScript
(and in emil.js, should it ever want it) need a format with no pool indirection.

### D5. The reverse pass

`reverse(qmd, sidecar, old_md, new_md) -> Result<Vec<TextEdit>, Rejection>`, in Rust, pure, shared by native
tests and WASM.

1. **Align.** Parse both intermediates with a small Rust port of emil.js's `preparse` (split on `***`,
   lift fences; about 180 lines upstream) to get slides and their config blocks. Diff slide lists, then lines
   within matched slides. Whole segments that reappear elsewhere are moves, not delete plus insert.
2. **Classify each hunk against the segments it touches.**

   | Hunk | Translation |
   |---|---|
   | Inside one verbatim segment | Same edit at the mapped qmd offsets |
   | Insertion between segments | Insert the new text at the qmd position of that boundary |
   | Whole segments deleted | Delete their `src` ranges (an opaque segment deletes its cell or shortcode) |
   | Whole segments moved | Move their `src` ranges |
   | New fence lines around whole segments (the editor's position wrapper) | Insert the same fence lines around the `src` ranges |
   | Inside a derived segment | The lens's inverse |
   | Inside an opaque segment | Reject |

3. **Lenses.** Each has a forward and an inverse and its own tests.
   - `slide-break`: a new slide whose content starts with a slide-level heading needs nothing in the qmd,
     since the heading is the break. Otherwise the break is written as `***`, which is a rule in qmd.
     Deleting a break between two slides joins them only if the second has no slide-level heading; otherwise
     the edit is rejected, because the heading would split them again.
   - `slide-config`: the slide's YAML text in the intermediate is the YAML text of its block metadata in
     the qmd, minus its `_scope: lexical` line (see Open questions). A changed block is a text edit
     inside the qmd block. A new block is inserted after the slide's heading, or as the first block of a
     headingless slide. An emptied block is removed. The lens only moves the block across the heading;
     nested values such as `style:` maps need no spelling of their own.
   - `document-config`: a changed document block edits the matching front-matter keys.
4. **Verify.** Apply the edits to get `qmd'`, run the forward pass on it without executing engines (opaque
   segments are carried over by identity from the sidecar), and compare with `new_md`.
   - Equal: accept.
   - Different only by writer normalization: accept, and the editor is re-seeded with `forward(qmd')`.
   - Otherwise: reject, and the editor reverts the action with a message naming the construct.

The two laws are property tests from the first day of Phase 4:

- **GetPut:** `reverse(qmd, map, md, md)` is empty.
- **PutGet:** for an accepted edit, `forward(apply(qmd, edits)).md == new_md` up to the declared normalization.

**Why this works more often than it seems it should.** The editor's writes are dialect syntax, and most
dialect syntax is qmd syntax that lowers to itself (D2's *identity* rows). So the common reverse step is
"put the same text in the qmd", and verification in step 4 catches the cases where that assumption is wrong.

**Alternative considered: reuse `apply_node_edit` and `incremental_write`.** Parse the new intermediate with
pampa, invert the lowering on the AST, reconcile against the untransformed AST, write incrementally.
It reuses tested machinery, but the incremental writer rewrites any changed div, list or quote whole, has no
insert, delete or move verb yet, and returns one whole-document edit. Canvas editing is mostly wrapping,
moving and restacking. The text-and-segments route also matches what the editor really does (line splices).
The two can meet later: the boundary-splice verbs would serve both.

### D6. What the canvas may touch

- The text of an opaque segment cannot be edited. Moving, resizing and deleting it stays allowed, since
  those wrap or move the owning source range. The intermediate carries no marker for this: the host knows
  the ranges from the sidecar, and tells the editor through the hook in D9 item 1. Until that exists,
  `reverse` rejects the edit and the editor reverts.
- A slide whose source is in an included file is locked in v1.

### D7. Building the HTML

| Where | How |
|---|---|
| `q2 render`, `q2 preview --static` | Node subprocess running the vendored `emiljs-build.mjs` on the intermediate file |
| Quarto Hub, `q2 preview` | The browser renders the intermediate with `@emiljs/react`; no HTML from Rust |
| Hub "printable" and export | The same vendored bundle through a JS bridge, later |

Native rendering of this format requires Node 24 or newer, found by `quarto-node-discovery`, with a
catalogued error when it is missing (decision 1). `QUARTO_EMILJS_BUILD` overrides the vendored bundle, as in
Quarto 1, for developing emil.js against Q2.

### D8. The editor in Quarto Hub

- The preview iframe mounts `<Deck source={intermediate} onChange>` with the `@emiljs/editor` overlays.
- `onChange` serializes the deck and posts `{ baseOutputHash, newMd }` to the host.
- The host calls `reverse` in WASM with the qmd text and sidecar *of the render that produced that
  intermediate*, gets text edits against that qmd snapshot, and applies them to automerge on a fork at the
  snapshot's heads, then merges. This is what `sync_document` in `crates/quarto-hub/src/sync.rs` does, and it
  avoids the hazard in today's path, where a qmd computed from a snapshot is diffed against live text and
  can revert a collaborator's edit.
- A remote change re-renders and gives a new intermediate. `<Deck>` re-seeds when `source` changes identity,
  which drops its undo stack and any gesture in progress. Phase 6 handles that: hold the re-seed while a
  gesture is active, and route undo through the host editor's history.
- Assets resolve through the project VFS (the editor's `UrlResolver` seam).

### D9. Changes to ask of emil.js

Ordered by how much they help. None blocks Phases 0 to 5. Filed as posit-dev/emil.js #602 to #607, in this order.

Item 5 is worse than first described: with equal colon counts emil.js does not fail, it builds a different
structure (the second column lands outside `.columns`) with no warning. The dialect writer must lengthen
outer fences for every nested div.

1. **A host hook for read-only content** in `@emiljs/editor`: a prop such as
   `blockPolicy(slideIndex, anchor) => { text: boolean, move: boolean }` consulted by `BlockTextEditor` and
   `DragResizeOverlay`. Today the only lock is `locked=true` in the Markdown, which is structural for some
   blocks (it adds a wrapper div) and forbids moving as well as editing. Engine output wants "movable, text
   read-only", and the fact belongs to the host, not the deck.
2. **The operation alongside `onChange`**: `onChange(deck, { op })`, where `op` names what the single `commit`
   seam in `Deck.tsx` already knows (`editSlide` index, `moveSlide` from and to, `insertSlideAfter`,
   `removeSlide`, `editSlideConfig`, `moveBlock`). The reverse pass then reads moves instead of inferring
   them from a diff. The diff stays as the fallback and as the check.
3. **Re-seeding `<Deck>` without losing state.** When the host passes back a `source` equal to what the editor
   just emitted, or one that differs only in other slides, keep the undo stack, selection and current slide.
   Today any new `source` identity resets them.
4. **A release artifact for the browser packages** (`@emiljs/react`, `@emiljs/editor`), beside the existing
   `embed-release` one, until npm.
5. **Equal colon counts for nested fenced divs**, as Pandoc and pampa accept. emil.js needs the outer fence
   longer. With this, a `.columns` block written the common Quarto way is copied verbatim; without it, it is
   always rewritten. Larger than the others, and optional.
6. **The editor reads a quoted `crop`.** Core renders `crop="25,0,25,0"`, but `readCropAttr` in
   `@emiljs/editor` splits the fence line on whitespace and takes the text after `crop=`, so a quoted value
   reads as no crop. qmd requires the quotes (Q-2-62). Either the editor writes and reads the quoted form, or
   the reverse pass quotes and the forward pass unquotes.

### D10. Nothing here blocks extensions

- **emil.js `extensions:`** are JavaScript the host loads and hands to `buildDeck`. Quarto 1 does it on Deno
  through `normalizeEntries` and `loadExtensionFolder`, which the bundle exports. The Node driver script can
  do the same, and the browser preview can import from the project VFS. The key passes through the
  document block from Phase 1; until loading exists, a non-built-in entry is a diagnostic.
- **`acme-emiljs` extension formats** need `emiljs` in `KNOWN_BASE_FORMATS` and an `is_emiljs_target`
  predicate that accepts the suffix. Both are in Phase 1, so the format layer is ready.

## Open questions

None. Phase 0 is approved to start (Carlos, 2026-12-29).

**Slide options carry `_scope: lexical` for now.** The qmd reader produces `Block::BlockMetadata` only for a
block with that key (`crates/pampa/src/readers/qmd.rs:286`); any other mid-document YAML block is merged
into the document metadata and leaves no block. That is treated as a bug, filed as
[quarto-dev/q2#1830](https://github.com/quarto-dev/q2/issues/1830), where the question of making lexical scope the default will be
decided. Until then:

- the forward pass reads the slide's `BlockMetadata` and writes its YAML without the `_scope` line (emil.js
  rejects unknown slide keys);
- the reverse pass keeps the line on an edited block and writes it on a new one;
- slide keys found at document level (`variant`, `class`, `background`, ...) get a diagnostic that says
  the block needs `_scope: lexical`.

When #1830 lands, the `_scope` handling in both passes is deleted and nothing else changes.

### D11. Keeping unscoped metadata blocks (a sketch for #1830, not part of this plan)

- The reader keeps every non-leading YAML block as `Block::BlockMetadata`, recording whether it had
  `_scope: lexical`.
- A format-agnostic stage right after parsing merges the unscoped ones into the document metadata and removes
  them, which is today's behavior for every other format.
- For an emiljs target, that stage leaves in place a block in slide-options position (the first block after
  a slide-level heading, or the first block of a headingless slide). `emiljs-lower` consumes it.
- Tests first: the reader's existing metadata tests must pass unchanged through the new stage; new tests pin
  the emiljs exception and the merge order.
- Cost to measure before starting: every caller of the reader that skips the pipeline (LSP, `pampa` CLI,
  `wasm-qmd-parser`, the incremental writer's baseline parse) must run the merge or tolerate the blocks.
  Not scheduled here.

## Answered (Carlos, 2026-12-29, second round)

- **A.** Slide options should not need `_scope: lexical`, but do until #1830 is fixed.
- **B.** No generated title slide.
- **C.** No revealjs syntax is lowered in v1 beyond slide structure. Diagnostics name the emil.js spelling
  and are added as cases come up; Phase 1 builds the mechanism and the first few, not a complete list.
- **qmd-writer escaping.** Not a bug. `pampa -t qmd` writes `"#222"` as `"\\#222"` and `a_b` as `"a\\_b"` in
  metadata, but the output re-parses to the same AST and writes back identically. It is over-escaping, and
  cosmetic. No issue filed.

## Work items

Tests come first in every phase. Each phase ends with `cargo xtask verify` and, for anything
platform-specific, the Windows cross-check in `.claude/rules/cross-platform.md`.

### Phase 0: decisions and spikes (done 2026-12-29, except the upstream requests)

- [x] Decisions 1 to 8 recorded
- [x] Answers to questions A to C
- [x] Unscoped metadata blocks: filed as quarto-dev/q2#1830; `_scope: lexical` required meanwhile
- [x] Check the block-metadata escaping seen in `pampa -t qmd`: round-trips, cosmetic, no issue
- [x] Spike: the bundle under Node 24
- [x] Spike: the dialect through pampa
- [x] Spike: the React packages and scripted edits
- [x] Per-phase strands: bd-l5dsrkcc (1), bd-4epum61p (2), bd-ymygum76 (3), bd-l9zk29m5 (4), bd-z99mq1e1 (5), bd-d4m7cjm7 (6)
- [x] D9 items filed on posit-dev/emil.js: #602 (read-only hook), #603 (operation in `onChange`), #604 (re-seed), #605 (browser release artifact), #606 (equal colon counts), #607 (quoted `crop`)

#### Results

**The bundle runs under Node as it is.** Quarto 1's vendored `emiljs-build.mjs` (emil.js `2e02d5d`) and one
built here from `main` (`d428a44`, `pnpm --filter @emiljs/cli embed:release`, SHA-256 `077bb917…f200ee`,
2.96 MB, 40 bundled packages) both load with a plain `import()` on Node 24.20. For the 11-slide workshop
example: 53 ms to import, 46 ms to build, 0.12 s wall for the process, no warnings, a 104 KB HTML file.
The exports are `buildDeck`, `VERSION`, `normalizeEntries`, `loadExtensionFolder` and the error types.
A one-shot subprocess per document is fast enough; no long-lived host is needed.

**Where pampa and emil.js read the same text differently.** 59 emil.js decks (`examples/`, `docs/*-decks/`,
`skills/`, the contract fixtures) went through `pampa -t json`, plus 22 one-construct probes.

| Text | emil.js | pampa | Consequence |
|---|---|---|---|
| `$5 and $10`, `$2.9M` in a table cell | currency (Pandoc's rule) | parse error; later lines fail with it | Written, never verbatim, in the qmd-to-intermediate direction this cannot arise (the qmd already parsed). In reverse, text typed in the canvas with a bare `$` must be escaped to `\$` in the qmd; the forward pass writes it back unescaped |
| `crop=25,0,25,0` (what the editor's crop tool writes) | four numbers | Q-2-62: a comma needs quotes | Reverse quotes it. emil.js core reads `crop="25,0,25,0"`, but the editor's `readCropAttr` returns null for it: D9 item 6 |
| `Term` / `: Definition` | definition list | Q-2-54, not supported | Reverse rejects; a diagnostic names the q2 form |
| Raw HTML block or inline | passed through | accepted, with Q-2-9 per element | Works; noisy under `--strict` |
| `---` directly followed by `---` (empty slide block) | valid; `serialize` drops it | Q-1-1 | Intermediate only. The writer never emits one |

Everything else probed parses without diagnostics and to the intended node: fenced divs closed right
after a list, paragraph or heading; equal and unequal colon counts when nested; `{.caption}` on a
paragraph; `{.step}` on a list item; task lists; `H~2~O`, `x^2^`, `~~strike~~`; bracketed spans;
`{=html}` fences; `$$ … $$ {#eq-x number=1}`; `::: notes`; `## {placeholder="…"}`; image attributes
`opacity=` and `flip=`. Only parsing was compared, not the resulting HTML.

**`serialize(parse(x))` is the identity on 49 of the 59 decks**, and the other 10 differ only in the empty
slide block above. So the editor's first save does not reformat a file. Phase 1 adds the property as a
test on every expected intermediate: the forward pass must emit a fixed point of `serialize ∘ parse`, or the
first canvas action would produce a diff that no user made.

**The editor's edits can be scripted from Node** against the built packages: `parse`, `blockText`,
`setPositionAttrs`, `replaceBlockText`, `serialize` produced the expected wrapper around a code block of
the workshop deck. That is the generator for Phase 4's "real `new_md`" tests.

**React 19.2 is what emil.js already tests with** (19.2.8 in its workspace; hub-client asks for `^19.2.0`).
`@emiljs/react` (320 tests) and `@emiljs/editor` (918 tests) pass from the checkout. No browser page was
mounted; that is the first item of Phase 5.

### Phase 1: forward pass, native (bd-l5dsrkcc; done 2026-12-29)

- [x] Lowering tests: qmd in, intermediate out, for the rows of D2 (unit tests in `crates/quarto-core/src/emiljs/`, adapted from Quarto 1's smoke documents for decision 4)
- [x] Conformance test: decks build with emil.js with no warnings and the expected slides (`tests/integration/emiljs_format.rs` and `smoke-all/emiljs/`; skipped when Node is absent, a panic under `QUARTO_CI=1`)
- [ ] Fixed-point test (`serialize(parse(·))`): **not automated.** The vendored bundle exports `buildDeck` only, and tests may not read `external-sources/`. Checked by hand against the checkout for the sample deck (it is a fixed point). Automating it needs `parse` and `serialize` in the embedded build; ask upstream when Phase 4 needs them anyway.
- [x] `FormatIdentifier::Emiljs` (`*-emiljs` resolves through `KNOWN_BASE_FORMATS`), `PipelineProfile::EmiljsRender`, `check_servable_format`. The engine-facing lists (`presenter/inline.rs`, the knitr and Julia target routes, `pandoc_request/formats.rs`) move to Phase 2 with code cells, and `ts-packages/quarto-api` mirrors Quarto 1's `main`, which has no emiljs yet.
- [x] Transform selection in `build_transform_pipeline`: an allow-list (`EMILJS_TRANSFORM_KEPT`, new `TransformPipeline::retain_only`), with guard tests for it and for the stage list
- [x] Execute defaults (`echo: false`, `warning: false`, figures 10 by 5)
- [x] Dialect writer and document and slide config emission
- [x] Slide options from block metadata
- [x] The stage that writes the intermediate and runs emil.js
- [x] Vendor `emiljs-build.mjs` built from emil.js `main` (`d428a44`), with licences, under `resources/emiljs/`; `resources/vendored.toml` entry; embedded through `resources/src/lib.rs`; a test that the bundle matches its checksum
- [x] Node driver script (one-shot, piped to `node -`), `QUARTO_EMILJS_BUILD` override
- [x] Error catalog: subsystem `emiljs`, `Q-30-1` to `Q-30-7`, with pages under `docs/errors/emiljs/`
- [x] `q2 render` integration tests and `smoke-all/emiljs/` (new `requires: node` gate in the smoke runner); `q2 preview --static` accepts the format
- [x] A first user page, `docs/presentations/emiljs/index.qmd` (brought forward from Phase 2; no embedded examples yet)
- [x] `cargo xtask verify` green, hub and WASM build included

What the implementation settled, where it differs from the design above:

- **A module, not a crate.** The code is `crates/quarto-core/src/emiljs/` (`deck.rs`, `dialect.rs`, `build.rs`, `stage.rs`). It needs `PipelineStage`, `StageContext` and the pipeline's exclude lists, all in `quarto-core`; a separate crate would have had to depend back on it. The reverse pass (Phase 4) has no such tie and can be its own crate, which is where WASM size matters.
- **No `emiljs-lower` transform, one stage.** The lowering is a function from the final AST to text (`write_deck`), called by the `emiljs-render` stage, which replaces `render-html-body` and `apply-template`. Nothing downstream wants a lowered AST, and a writer can record source ranges as it writes, which Phase 3 needs.
- **`keep-emiljs: true`, not `keep-md`**, keeps the intermediate next to the output (decision 7 said `keep-md`). `keep-md` already means "the document as it leaves the engines" in Q2, and writes `deck.emiljs.md`; Quarto 1 has the same two keys. Without `keep-emiljs` the intermediate exists only in a temporary folder. Writing it under `.quarto/` waits for Phase 3, when the sidecar gives it a reader.
- **emil.js builds in a temporary folder** with `assets: external`. Local images stay relative references, so the HTML is correct once Q2 writes it to the output path. `embed-resources` (Phase 2) needs the build to see the assets.
- **Lua sees `FORMAT == "emiljs"`**, so `is_format("html")` is false and HTML-only filter branches and shortcodes do not fire. Quarto 1 is the same in effect (its writer is `commonmark_x`).
- **Leaf blocks are written by pampa's qmd writer**; divs, code blocks, raw HTML, figures, callouts and rules are written by `dialect.rs`. Inline raw HTML and the `{.caption}` and `{.callout-title}` markers pass through the qmd writer as private-use placeholders that are filled in afterwards, so the writer cannot escape them. Written differences from Quarto 1's output: `*` bullets, and attribute values unquoted when they need no quotes.
- **A slide options block directly before a slide heading** (Quarto 1's order) belongs to that heading's slide; directly after the heading is the documented place.
- **No document block and options on slide 1**: the writer emits `lang: en` as a document block, because a `---` fence at the top of the file is always the document's and emil.js's `serialize` drops an empty one.
- **Not done, by decision C**: diagnostics for revealjs-only syntax (`.fragment`, `.r-stack`, and the like). `DialectWriter::warn_once` is the place to add them.
- **Not verified here**: the Windows cross-check (`cargo clippy --target x86_64-pc-windows-msvc`) cannot run from macOS for these crates, because `tree-sitter` and `wasmtime` compile C for the target. The new code uses no platform API beyond `std::process` and `tempfile`; a Windows run of `cargo clippy -p quarto-core --all-targets -- -D warnings` and of `emiljs_format` is still owed.

### Phase 2: breadth (bd-4epum61p; done 2026-12-29)

In this order (decision 8):

- [x] Code cells and figures from Jupyter; floats, theorems, equations and references to them. Not tried: knitr, and interactive widgets (they should pass as raw HTML blocks, but no document tests it)
- [x] `embed-resources`, resource discovery and copying
- [x] `_brand.yml`: colors and typography to emil.js `style:` tokens and `fonts:`, logo to `defaults.logo`
- [x] SCSS: a user `theme:` that names `.scss` files is compiled by Q2 and passed to `buildDeck` as a local CSS theme
- [x] Website projects containing decks (navigation links to the deck, links from the deck, search exclusion)
- [x] Docs under `docs/presentations/emiljs/` and an example in `examples/emiljs/01-deck`
- [ ] Later, separate strands: `acme-emiljs` extension formats; emil.js `extensions:` beyond built-ins; footnotes as asides

What the implementation settled:

- **Floats.** The crossref transforms run for a deck (`EMILJS_TRANSFORM_KEPT`), and `crossref-render` takes its non-HTML path for it: a float becomes a native figure, or a div with a trailing caption paragraph, already numbered ("Figure 1: ..."). The dialect writer marks that paragraph `{.caption}`, which is emil.js's own way to caption a block. A reference is written as its text, not a link.
- **Fences.** A div's fence is one colon longer than the longest fence inside its written body, measured on the text. Counting nesting depth in the AST was wrong once wrappers could be dropped.
- **Themes.** `theme:` entries are resolved in Rust (`deck::resolve_themes`): a local file is looked for beside the document, then from the project root, because the metadata merge rewrites `theme` paths to project-relative. The intermediate names the file relative to the document; the build gets absolute paths through `buildDeck`'s `theme` option, since it runs in a temporary folder.
- **Sass.** A `.scss` entry is compiled alone with grass (no Bootstrap, no reveal.js layers; emil.js themes are plain CSS over tokens) to a temporary `.css` beside the source, so relative `url()`s keep working. The intermediate leaves the entry out, because emil.js cannot read it. The live preview (Phase 5) therefore has to be given the compiled CSS another way. A failure is `Q-30-8`.
- **Brand.** No Sass: `emiljs::brand::brand_overlay` maps the brand's light half onto `style:` tokens, `fonts:` and `defaults.logo`, merged under the document's own values in the document block. Being part of the intermediate, it reaches the preview for free. Font sizes, Bunny fonts and non-woff2 files are not mapped. The brand's logo and font files are queued as resource copies by the stage, since no transform sees them.
- **`embed-resources`.** emil.js resolves assets against its *input* file's folder, so for an embedded build the intermediate is written beside the document under a temporary dot-name for the length of the build, with `assets: 'inline'` and no size limit. Otherwise the build stays in a temporary folder with `assets: 'external'`.
- **Stage order.** `emiljs-render` stands where `render-html-body` stood and `search-capture` still follows it. That stage records a deck as excluded, which is how the site's search index tells "left out" from "not rendered yet".
- **An expected warning dropped.** emil.js warns that a deck with a Google font is "not fully portable". That is true of any Quarto HTML page with such a font, so the stage does not pass it on as `Q-30-7`.
- **The smoke-all runner renders a project in one format**, so the website-with-deck case is an integration test (`emiljs_format::deck_in_a_website`), not a smoke document.

### Phase 3: the sidecar (bd-ymygum76; done 2026-12-29)

- [x] Property tests: segments tile the output; every `verbatim` segment's bytes equal its source bytes; hashes match (`deck::tests::sidecar_invariants_hold_over_the_corpus`)
- [x] Verbatim mode in the writer at top level; segment recording; sidecar serialization
- [x] Verbatim inside divs. Not inside list items: a list is copied whole or written whole
- [x] Corpus measure: share of intermediate bytes that are verbatim, per fixture, printed by the corpus test
- [x] `keep-emiljs` writes both files (`deck-emiljs.md` and `deck-emiljs.map.json`)
- [x] Added: with Node, the deck emil.js builds is byte-identical whether blocks are copied or written (`emiljs_format::verbatim_copying_does_not_change_the_deck`)

What the implementation settled:

- **One writer, two outputs.** `DialectWriter::write_blocks_mapped` returns a `Piece` (text plus segments relative to it); pieces are appended and their segments moved. `write_deck` is `write_deck_mapped` with no main file, and gives the Phase 1 text unchanged. The stage always uses the mapped writer, so the file emil.js builds from is the file the sidecar describes.
- **When a block is copied.** It comes from the main file and either (a) writing it gives its source text exactly, or (b) it uses only shared syntax (paragraphs, headings, lists, quotes; emphasis, code, math, links, spans, trailing `{...}` attributes, inline HTML), every `Str` in it occurs literally in its source text, and its source text alone parses back to a block that writes the same. Test (b) is this plan's "structurally equal to its node in the untransformed AST" without keeping that AST: a block a transform changed no longer matches its own source. The literal-text test keeps out smart punctuation and entities.
- **Segment kinds as built.** `verbatim`; `derived` with lens `document-config`, `slide-config`, `slide-break`, `div-open`, `div-close` or `written`; `opaque` with `by: generated`; `glue`. `written` is new: a block of the main file that the writer rewrote (a callout, a table, a paragraph that lost a footnote). It has a source range and no inverse, so Phase 4 can move or delete it but not edit inside it. `div-open` and `div-close` are new as well: a div whose attributes or fence length had to change is a rewritten fence around children that are mapped one by one, and the canvas's main edit, position attributes, lands on `div-open`.
- **A div that is already right is one verbatim segment**, fences included (`::: {left=10 top=30 width=45}`). Position edits on it are offset arithmetic.
- **Source ranges.** A `slide-break` made by a heading has the empty range just before the heading; one made by a rule has the rule. A `slide-config` has the whole metadata block, fences included (the reader records only the inside). The `document-config` range is the front matter, found by scanning the text.
- **Engine documents keep their ranges.** In a Jupyter deck the prose blocks still resolve to the qmd and are copied; a cell's output is `written` or `generated` with the cell's range.
- **Measured** (share of bytes that are verbatim): a prose deck 83% (all of its blocks; the rest is the document block, breaks and blank lines), the layout fixture 41%, the columns and callouts smoke document 11%. Callouts and `.column width="40%"` are what keep the last two low; a lens for each is the obvious next gain.
- **Not done:** the sidecar is written only with `keep-emiljs`. Phase 5 carries it in memory beside the intermediate; nothing needs it under `.quarto/` yet.

### Phase 4: the reverse pass (bd-l9zk29m5; done 2026-12-29)

- [x] GetPut and PutGet tests over the fixtures: an unchanged deck gives back the qmd byte for byte; 19 hand-written edits and 134 generated ones (remove, type in, swap, move, wrap every block) either satisfy PutGet or are refused with a reason (92 accepted, 42 refused, all of the refusals for cause)
- [x] Slide-aware diff and move detection
- [x] Hunk classification and offset translation
- [x] Lenses: `slide-break`, `slide-config`, `document-config`, and `div-open`
- [x] qmd spelling of canvas text on the way back (`width` of a `.column` gets its `%` again); refusal when Quarto would read new text differently from emil.js
- [x] Engine-free forward pass for verification (the tests' `forward`); normalization rules below
- [x] A hidden CLI entry for debugging: `q2 call emiljs-reverse deck.qmd deck-emiljs.md edited.md [--edits]`
- [ ] Scripted editor tests that drive `@emiljs/core` from Node. Not possible as a repository test: the vendored bundle exports `buildDeck` and little else. Done once by hand against the checkout instead (see below). An upstream export of `parse`, `serialize` and the edit functions from the embeddable build would make it a test
- [ ] Rust `preparse` port with conformance tests against upstream fixtures. The fence rule is ported (`reverse::Fences`) and used to cut new text into chunks; it is not tested against emil.js's own fixtures

What the implementation settled (`crates/quarto-core/src/emiljs/reverse.rs`):

- **Signature.** `reverse(qmd, sidecar, old_md, new_md) -> Result<Vec<TextEdit>, Rejection>`, pure and engine-free, so it runs in WASM as is. `TextEdit` is a byte range of the qmd and its new text. A `Rejection` has a message for the person who made the edit and a hint.
- **Units, not text hunks.** The segments are grouped into units (document block, slide break, slide options, top-level block). A line diff of the two decks is read against them: a change inside one unit edits that unit; anything else removes whole units and leaves a run of new lines, which is cut into chunks and matched against the removed units by text. A match is a move, and a moved unit keeps its qmd source whatever it is. That is why a callout, a table or a code cell's output can be moved or deleted from the canvas although its text cannot be edited there.
- **Rebuild, then diff.** The new qmd is put together from the units in their new order, with the qmd's own text between units that are still neighbors and a blank line elsewhere. The edits returned are the difference between the old and the new qmd, narrowed to the characters that changed. GetPut holds by construction, and a collaborative document changes only where the deck did.
- **Slide structure is translated, not copied.** A break before a slide-level heading is no text in qmd, and a break before anything else is a `---` rule. Options go after the slide's heading with `_scope: lexical`. A slide-level heading that the deck has in the middle of a slide is refused, since qmd would start a slide there.
- **Edits inside a unit** map through its segments: same offset in a `verbatim` segment; attribute delta on a `div-open` line, applied to the qmd's own line so that what Quarto keeps to itself stays; new text between the parts of a div; whole children replaced or removed. Inside `written` or `opaque` text the edit is refused.
- **New text is checked,** not converted: it must parse in qmd to blocks the forward pass would copy unchanged, or to a code block, table, raw HTML block or plain div. A footnote, a callout written emil.js's way, or anything Quarto cannot parse is refused. That check is what makes PutGet hold for text that came from the canvas.
- **Blocks with no source of their own** (a cell's echo and output) stand for the text between their neighbors in the qmd, and blocks from one cell are tied: they move together or the edit is refused.
- **`document-config` is the weak lens.** Only a key with a plain value on its own line of the front matter is carried back. The deck's block is assembled from several places (format options, shorthands, the brand), and the rest have no single line to change.
- **Normalizations** (the forward pass of the new qmd gives the edited deck up to these): div fence lengths; the order of attributes on a rewritten fence (by key); a heading id Quarto adds to a duplicated heading (`{#breakfast-1}`).
- **Against the real editor functions** (by hand, with the checkout's `@emiljs/core`): `serialize(parse(x)) == x` on an intermediate with verbatim copies; `moveSlide` and `removeSlide` outputs go through `q2 call emiljs-reverse` and re-render to exactly the edited deck; `duplicateSlide` does too, up to the duplicate heading's id.
- **The sidecar gained `slide-level`**, which the reverse pass needs.

### Phase 5: live preview (bd-z99mq1e1; done 2026-12-29)

- [x] WASM: the emiljs preview returns the intermediate and the sidecar; `map_format_for_preview` and `coerce_format_for_print`
- [x] `@emiljs/react` mounted in a real browser (through `q2 preview`, headless Chromium): the deck draws, the keyboard moves it, a saved edit shows within a second
- [x] Vendored browser build of `@emiljs/react`, `@emiljs/core` and `@emiljs/editor` from the same emil.js commit as the render bundle
- [x] `preview-renderer`: an `EmilDeck` root beside `RevealDeck`; `pipelineKindForFormat`; hub-client `getQ2Format.ts`, `ReactRenderer.tsx`
- [x] `q2-preview-spa` shows the deck instead of "no live preview"
- [x] Cursor-to-slide sync from the sidecar's slide indices
- [ ] Preview and render parity check on the fixtures (same contract DOM from `@emiljs/react` and the vendored build). Not automated. emil.js's own conformance suite holds its two renderers to one DOM, and both bundles are one commit; the gaps that remain are listed below

What the implementation settled:

- **`q2-emiljs`** is the preview pseudo-format (base `emiljs`, kind `preview`). It has no profile of its own: `PipelineProfile::from_format("q2-emiljs")` is `EmiljsRender`, so the preview runs the render's transforms and cannot drift from it. Only the last stage differs.
- **The deck rides in the AST's metadata, not beside it.** The plan had new fields on `PreviewAstOutput` and on the WASM response. `EmiljsPreviewStage` instead writes `emiljs-preview: { markdown, sidecar, slide-lines, theme-css }` into the metadata as plain strings. Every transport that already carries a preview AST (WASM response, iframe props, the SPA, hub-client) carries the deck with no change, and the host finds the sidecar where it finds the AST.
- **`PreviewRoot` mounts `EmilDeck`** when that key is present. The AST's blocks are not drawn. `EmilDeck` gives the Markdown to `<Deck mode="deck">`, resolves media through the asset manifest (the author's path is kept on the element, so a new manifest applies again), appends the document's theme CSS after emil.js's own layer, and bridges slide navigation the way `RevealNavSync` does.
- **Theme files.** A bundled theme's name stays in the Markdown, where emil.js's renderer knows it. A `.css` file is read and a `.scss` file compiled by the stage, and the CSS goes in `theme-css`. A theme that fails is a warning (`Q-30-8`) in the preview and an error in a render, so the deck stays on screen while its theme is being written.
- **The preview server's dependency discovery** (`quarto-preview` `theme_files_read`) runs `EmiljsPreviewStage` for a deck, as it runs `compile-theme-css` for a page, and so ships a deck's theme files and their Sass partials to the browser.
- **`@quarto/emiljs-browser`** (`ts-packages/emiljs-browser`) is the vendored build: one ES module, React external, built by `scripts/build.mjs` from a checkout, with hand-written types. `resources/vendored.toml` has it as `emiljs-browser`, following `emiljs-build`. It goes away when emil.js is on npm (bd-15gf1hv8).
- **Known gaps against a render:** no KaTeX and no Shiki in the browser bundle (math and code show as source); a background image named in slide options is not resolved through the asset manifest; `sanitize` is not available; printing a deck from Quarto Hub is not offered (it would need the Node build).

### Phase 6: editing in Quarto Hub (bd-d4m7cjm7; done 2026-12-29)

- [x] WASM export of `reverse` (`emiljs_reverse`), with UTF-16 conversion tested on non-ASCII decks (Rust unit test, and against the real wasm in hub-client)
- [x] Editor overlays in the preview (`DragResizeOverlay`, `BlockTextEditor`); `onChange` to host message
- [ ] Apply edits on an automerge fork at the snapshot heads, then merge. Not done: an edit is refused when the document changed after the deck's render (below). Tested as a refusal, not as a merge (bd-3q2mzqg9)
- [x] Rejections surface in the UI and revert the editor action
- [x] Opaque-segment guard: `reverse` rejection. The D9 item 1 hook is upstream work and was not needed
- [ ] Re-seed policy and undo through the host. The re-seed policy is done; undo is not (bd-3q2mzqg9)
- [ ] Asset insertion from the editor into the project (bd-3q2mzqg9)
- [ ] End-to-end browser tests. Done by hand with headless Chromium against `q2 preview --allow-edit`: edit text, drag a block, refused edits, position kept. Not in the repository; reordering slides and slide backgrounds have no control in the preview yet (bd-3q2mzqg9)

What the implementation settled:

- **A fourth edit channel.** `PreviewNodeEditPayload` gained `channel: 'emiljs'` with `{ sidecar, oldMarkdown, newMarkdown }`. It travels through the `setAst` message every preview edit already uses. The iframe does no mapping; the host has the document.
- **`reverse_json`** is `reverse` for JavaScript: text in, JSON out, edits in UTF-16 units, the whole new document beside them. The WASM export is a one-line wrapper.
- **One decision for both hosts.** `resolveEmilDeckEdit` (`ts-packages/preview-runtime/src/emilDeckEdit.ts`) is given the edit, the document as it is, the document the deck was rendered from and the host's last deck write, and answers `write` or `refuse`. Quarto Hub (`ReactPreview`) and the `q2 preview` app (`PreviewApp`) both call it and differ only in how they write and how they show a refusal (the commit-status bulb; the error overlay).
- **Refuse instead of merge.** The reverse pass answers with the new text of the render's snapshot. A host writes it only over that snapshot, or over what it last wrote for a deck edit (a second gesture made before the first one's re-render). Over anything else the document has a change the answer does not, and the edit is refused with "make the edit again". This is the plan's fork-and-merge, minus the merge: no collaborator's change is ever undone, at the price of an occasional refused gesture.
- **Refusal puts the deck back.** The host bumps `emilRevertEpoch`, which travels host, iframe, `PreviewRoot`, `EmilDeck`; `EmilDeck` mounts the deck again from the pipeline's Markdown and goes back to the slide it was on.
- **Re-seed policy.** `EmilDeck` remembers the Markdown it last emitted. When the next render's Markdown equals it, the deck is left as it is (no remount, no lost selection). When it differs (the reverse pass normalized something, or the document changed elsewhere), the deck is seeded again.
- **Callouts are no longer rewritten.** emil.js at the vendored commit reads Quarto's callouts as Quarto writes them (kind, a leading heading or `title`, `collapse`, `appearance`, `icon`). The writer had turned the title into a `{.callout-title}` paragraph, which gave every callout two titles in the deck. It now writes a callout as any other div. The callout-options warning is gone, a callout is `verbatim` in the sidecar, and the notes on callouts under Phases 3 and 4 above describe the earlier behavior.
- **Two guards added to the reverse pass.** (1) A block Quarto rewrote that disappears while new text takes its place was edited, not removed, and is refused; before, a one-line `written` block typed over in the deck replaced the author's source (a paragraph lost its footnote). (2) A deck whose fences were closed must stay closed (`check_fences`).
- **An emil.js editor bug, found by the second guard.** Editing the text of a div with a generated child (a callout and its title) writes the div's opening fence twice. Quarto refuses the result, so the document is safe, and callout text cannot be edited in the deck until emil.js is fixed (bd-lg9p5e5d).
- **Not offered in the preview:** slide options and backgrounds (`SlidePropertyEditor`), slide reorder, add and remove, images dropped on the canvas, undo. The reverse pass handles the slide edits; the preview has no control for them.

## Risks

- **The dialect and qmd disagree somewhere.** Verbatim copying assumes both parsers read the same bytes the
  same way. Known difference: emil.js wants more colons on an outer fence than on an inner one; Pandoc and
  pampa accept equal counts. Blocks with nested fences are written, not copied, until checked. The Phase 0
  spike and the conformance test bound this.
- **emil.js is at 0.1.0 and moves fast.** The mapping in D2 follows its skill references at one commit.
  The vendored bundle pins a version; the fixtures are the alarm.
- **Verification cost in the browser.** Step 4 of D5 runs a forward pass per edit. It skips engines and
  emil.js, so it is a parse, a short transform list and a write; measure it in Phase 4.
- **Two dialects of emiljs qmd.** Q2 splits on headings and Quarto 1 does not. `slide-level: 0` is the
  bridge, and the docs must say so.
