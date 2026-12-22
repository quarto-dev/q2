---
title: 'Engine HTML dependencies in non-static previews (OJS runtime)'
date: 2026-12-17
date-modified: 2026-12-21
description: 'Makes an engine extension''s `htmlDependencies` reach the React preview, the hub-mirror viewer and the hub editor by embedding their bytes in execution records and presenting them as inline head text at splice time.'
status: done
---

**Stacks on:** `experiment/ojs-claimable` (workspace-4). The code was read at 6544526ab.
**Branch:** `html-deps-nonstatic-preview` (workspace-2).
**Related strands:** bd-j0tsv4xw (embed dependency bytes in records; Step 2 of this
plan), bd-cp3em (closed; its leftover scope is bd-j0tsv4xw), bd-sr73 (record size).
Link, no overlap: bd-e7b7 (website JS loading), bd-1vwtdwtq (mermaid CDN in preview),
bd-vhd3lugq (how html-based extension formats preview). No overlap: bd-h4rhohhy,
bd-5jxcio5d.

## Overview

The OJS engine extension (`~/src/q2-ojs`, branch `execution-records`) ships its
browser runtime as `htmlDependencies` in its execution result. `q2 render` and
`q2 preview --static` load it, so OJS cells run. The preview paths do not use that
channel: it never reaches the browser. This plan makes it reach:

- plain `q2 preview` (the React viewer),
- the hub-mirror viewer (`q2 preview --hub-url … --project <id>`),
- the hub editor's DOM.

The plan has two steps:

1. **Step 1, presentation.** At splice time, turn a dependency's files into inline
   head text and add it to `rendered.includes.header`.
2. **Step 2, transport.** Embed the dependency bytes in the execution record
   (bd-j0tsv4xw), so a replay in the browser has something to present.

Step 1 cannot show a result in a browser without Step 2: the browser reads only its
VFS, and a record holds host paths. The checklist therefore builds Step 1's derivation
and Step 2's field first, and runs the browser acceptance once, at the end.

One finding is separate from both steps: the editor's full-DOM preview
(`format: q2-html-render`) sandboxes its iframe without `allow-scripts`, so no engine
JavaScript can run there whatever we deliver. This plan documents that limit and does
not change it (see [The editor sandbox](#the-editor-sandbox)).

## Decisions

Settled on 2026-12-21, after the implementability review.

1. **Both steps ship in this plan.**
2. **Dependencies are presented as inline head text, not as URLs.** The preview
   server does not serve project files, and `HeaderIncludesEffect` already runs inline
   scripts.
3. **One hook, at splice time.** The live preview pipeline gets no hook, because the
   browser's pipeline never runs an engine.
4. **Bytes live in a new optional map on the engine entry.** It is keyed by the
   dependency file's output path (`libs/<name>[/<version>]/<file>`, forward slashes).
   Each value is `{data, encoding}`: `utf8` for text, `base64` for anything else.
   `quarto_files` is not reused (see [Step 2](#step-2-embed-the-dependency-bytes-in-the-record-bd-j0tsv4xw)).
5. **The format version stays 1.** An added optional field follows the precedent of
   `known_options`, `interleaves_output` and `dependency_data`.
6. **Bytes are inline in the record.** A size warning applies. The CI-fixture budget
   in bd-sr73 is raised for fixtures that carry a dependency (signed off 2026-12-21).
   A side file is not built.
7. **Only the record route carries dependencies.** A legacy capture does not. The
   extension's `include-in-header` stays the documented fallback there.
8. **Deduplication is within a record only,** by name and version, first registration
   wins, as in `store_html_dependencies`. Sharing across documents is deferred.
9. **A double load is left alone** when an extension sends both a dependency and an
   include. The include is a stopgap.
10. **The editor sandbox does not change in this plan.** The limit is documented and
    a strand records the real fix.
11. **An unreadable dependency file adds a warning and never fails the splice.** The
    existing `Failed to read …` wording is reused, so there is no new error code.
12. **Embedding is gated on `want_record`, and trace and `.record.bin` copies carry
    the bytes too.** Settled 2026-12-21 (option A of the second-pass review). The fold
    runs before the record is emitted, and those paths are opt-in. Embedding only for
    the hub, preview and `record: true` paths is not built.

## How each path gets engine output

**Live-engine route** (`q2 render`, `q2 preview --static`). `EngineExecutionStage`
runs the engine. `store_html_dependencies` (`crates/quarto-core/src/dependency.rs`)
stores each dependency as `css:`, `js:` and `res:` artifacts. `ApplyTemplateStage`
turns those artifacts into `<link>` and `<script>` tags through `collect_artifact_urls`,
which sorts by `(link_order, key)` with key `js:<name>:<file>`: scripts load in file
name order, not declaration order.

**Record route** (plain `q2 preview`, the hub-mirror viewer, the hub editor).

- The server side runs the engine. In plain `q2 preview`, the capture driver
  (`crates/quarto-preview/src/capture_driver.rs`) executes each document natively
  and publishes a record (or a legacy capture) to the project's sync document. In the
  hub case, `q2 provide-hub` does the same from another machine.
- The browser side never runs an engine. The WASM preview pipeline
  (`render_qmd_to_preview_ast`) runs `CaptureSpliceStage`, which calls `splice_record`
  when a record exists, and the legacy capture splice otherwise.
- `apply-template` is in `Q2_PREVIEW_STAGE_EXCLUDED`. Only
  `meta.rendered.includes.header` reaches the page, through `HeaderIncludesEffect`
  in `ts-packages/preview-renderer/src/q2-preview/chromeSlots.tsx`.
- `splice_record_with` (`crates/quarto-core/src/stage/stages/record_splice.rs`) folds
  each entry's `includes` and the derived `page_dependencies` head text. It never
  reads `html_dependencies`.
- The record stores `html_dependencies` as JSON with host paths and no bytes
  (`record/types.rs`; filled by `fold_side_data` in `engine_execution.rs`). The WASM
  runtime reads only its VFS (`quarto-system-runtime/src/wasm.rs`), so the browser
  cannot load those paths.

**Which payload a hub gets.** The writer gate (`QUARTO_ENGINE_RECORD_WRITE`,
`engine/capture_files.rs`) defaults **on** for the preview surface and **off** for the
provider surface. So `q2 provide-hub` writes the legacy capture array unless the
variable is set, and it also falls back to the legacy array whenever an engine in the
document builds no record. Decision 7 means those hubs do not get dependencies.

Phase 0 confirms in the browser that the splice runs with a non-empty record.

## Observed behavior

Tested on 2026-12-17 and 2026-12-18 with workspace-4's debug `q2` and a scratch
extension. That extension delivers the runtime two ways: as `htmlDependencies`, and as
an inline `include-in-header` file. Every result below therefore shows what the
**include** route does. None of it shows the dependency channel on its own.

| Mode | Runtime present | Outputs populated |
|---|---|---|
| `q2 render` | yes (loaded twice) | 9 of 9 |
| `q2 preview --static` | yes (loaded twice) | 9 of 9 |
| plain `q2 preview` | yes, once, as inline header text | 9 of 9 |
| hub-mirror viewer, fresh hub and record | yes, once, as inline header text | 9 of 10 (the tenth cell, `mutable clicks = 0`, shows nothing by design) |
| hub-mirror viewer, an older hub with an older record | no | 0 of 10 |
| hub editor, `format: q2-html-render`, fresh hub and record | yes, as inline header text | 0 of 10 (the iframe cannot run scripts) |

- The failing hub-viewer row used the earlier session's hub, whose record was written
  earlier or differently. Why it lacked the include is unexplained; a fresh hub and
  record work. It is a low-priority Phase 0 item.
- The hub-mirror viewer refuses `format: q2-html-render` ("has no live preview in
  q2 preview"), so the viewer row used a document without that format and the editor
  row used one with it.
- The editor and the viewer both showed page errors ("WASM module not initialized",
  a `qmd:` regex error, one 401) with no visible effect. The editor warned at startup
  that its embedded bundle is older than the checkout, which may explain them.

## Design

### Dependency-only baseline and result (plans 0.1 and 4.1, 2026-12-21)

The table above came from an extension that sent the runtime two ways. Plan 0.1 reran
it with the dependency channel alone (the extension on `execution-records` has no
`include-in-header`), and plan 4.1 reran it after the change. Probe: Playwright,
12 s wait, every frame. Fixture: three `{ojs}` cells.

| Mode | Before (0.1): runtime scripts, populated outputs | After (4.1) |
|---|---|---|
| `q2 render` | 1 | 1 (no regression, no double load) |
| `q2 preview --static` | 1, 3 of 3 | 1, 3 of 3 |
| plain `q2 preview` | 0, 0 of 3 | 1 inline, 3 of 3 |
| hub editor DOM (`q2-html-render`, local `--ui editor`) | 0, 0 of 3 | 1 inline, 0 of 3 (present but inert) |
| hub-mirror viewer, fresh hub, `QUARTO_ENGINE_RECORD_WRITE=1` (reported by the 4.1 worker; the owner ran `q2 provide-hub`) | not run | 1 inline, 3 of 3, no page errors |
| hub editor with a hub record | pending the owner | pending the owner |

- The route is confirmed indirectly: the three `.ojs-cell` blocks in the plain preview
  frame can only come from `splice_record`.
- The OJS runtime is one classic script with a singleton guard (`globalThis.__q2ojs`),
  so the module-ordering concern does not apply and a header re-insert is idempotent.
  Editing the document in an open preview did not flicker: 36 samples at 100 ms, 3 of 3
  outputs in every one, edit visible after 620 ms.
- The editor's `qmd: with groups...` page errors survive a rebuilt bundle, so a stale
  bundle does not explain them, and they predate this work.
- The earlier hub's missing record (low priority) was not investigated; it needs a hub.

### Step 1: present dependencies as head text at splice time

Add a pure function, `pub(crate)`, next to the dependency planner in
`crates/quarto-core/src/dependency.rs`, not in `presenter/page_dependencies.rs` (that
module derives from record cells by an engine label; dependencies need neither). It
takes the dependencies and a byte source, and returns head text blocks and warnings.

- **Planning and order.** Make `plan_dependency_files` `pub(crate)` and reuse it, so
  the derivation shares the output paths, the version-qualified keys and the
  first-wins rule with `store_html_dependencies`. The planner's private types
  (`PlannedFile`, `FileKind`, their fields, `key_prefix`, `content_type`) become
  `pub(crate)` too, or `private_interfaces` fails under `-D warnings`. The key and
  path qualifiers are computed inline in `store_html_dependencies`
  (`dependency.rs:112-119`); extract one helper and call it from both.
  The order is **global across the record's dependencies**, not per dependency:
  `collect_artifact_urls` runs once for `css:` and once for `js:`, sorting every
  artifact of the render by `(link_order, key)` (`link_order` is 0 for dependency
  artifacts), so all stylesheets precede all scripts, and within each group the order
  is the byte order of the key `kind:name[:version]:output`. The derivation collects
  the planned files of every kept dependency, sorts by `key` (last wins on a duplicate
  key, as `ArtifactStore::store` does), and emits stylesheets and then scripts. No
  `ArtifactStore` is needed.
- **Format gate.** Derive only when the format is an HTML target, with the same test
  `page_dependencies` uses (`InlineTarget::from_format(format).to_html`,
  `presenter/page_dependencies.rs:52`). `splice_record` also runs in the non-HTML
  Pandoc prefix stage, where script text in the header includes would be wrong.
- **Deserializing.** An entry's `html_dependencies` is `Vec<Value>`; each value is read
  with `serde_json::from_value::<HtmlDependency>`. `stylesheets` and `scripts` are
  required keys, so a value without both arrays fails. A failed deserialize adds a
  warning and skips that dependency. Before planning, normalize backslashes to
  slashes in each file path: `output_path` uses `file_name()`, which on the browser's
  WASM path model returns a whole Windows path as one component and would mis-key the
  file against the writer's key.
- **Byte source.** For each planned file, read the embedded entry from the record
  (Step 2) when present. Otherwise read the host path through `ctx.runtime`, which
  serves native callers and records written before the field existed.
- **Output.** Each stylesheet becomes `<style>`, keeping its `attribs` (for example
  `media`). Each script becomes an inline `<script>` that keeps its `attribs` (for
  example `type="module"`). The escape is a literal-level rewrite, not HTML entity
  escaping, which would corrupt the code: in scripts, `</script` (any case) becomes
  `<\/script` and `<!--` becomes `<\!--`; in styles, `</style` becomes `<\/style`. No
  helper exists to reuse (`html_escape` and `escape_html_text` are entity escapers).
  For the `url()` warning, reuse `crate::css_refs::local_references` and the Q-11-8
  wording from `plan_stylesheet_references`.
- **Hook.** `splice_record_with` appends the result to `rendered.includes.header`
  through `append_pandoc_includes`, after the stored entries and `page_deps` and before
  `fold_warnings`, as it does for `page_deps`. Keep the derivation in `dependency.rs`
  and out of `stage/`, where the `config-path-base` lint applies.
- **Execution order.** `q2 render` loads scripts as `<script src>`; the preview runs
  inline scripts synchronously on insertion, and an inline `type="module"` script runs
  after the classic scripts that follow it. Source order is therefore not execution
  order if the runtime is a module. Phase 0 and Phase 4 check this with the real
  extension.
- **Re-execution.** `HeaderIncludesEffect` re-inserts every header node when any header
  item changes, which re-runs the runtime. Whether the OJS singleton guard tolerates
  that is unverified.
- **Not stored.** The derived text is never written to the record, the rule
  `page_dependencies` follows.
- **Limits, stated rather than fixed.** `resources` are not presented. A stylesheet
  that refers to a local file through `url()` has no base directory inline, so the
  derivation warns when it sees one. A module script cannot resolve relative
  `import` specifiers inline.
- **Cost.** A runtime of about 500 KB is re-posted with each preview update.
  Phase 4 measures it.

### Step 2: embed the dependency bytes in the record (bd-j0tsv4xw)

Step 1 reads files, and the browser cannot read the host paths a record holds. So
Step 2 is required for plain `q2 preview` as well as for the hub paths.

**The field.** Add an optional map to `EngineEntry` (`record/types.rs`), skipped when
empty, so a record without dependencies is byte-identical to today's and the golden
fixture does not change. Keys are the planned output paths. Values are
`{data, encoding}`. A text file that is valid UTF-8 is stored as `utf8`; anything else
(fonts, images in `res:`) is stored as `base64`. An older reader keeps the field in
`EngineEntry.extra`, so a newer record still survives a read and write.

**Why not `quarto_files`.** It is the existing byte channel (base64, materialized into
the VFS by `materialize_files`), but its keys are document-relative and materialize
beside the document, `collect_capture_files` skips files outside the document
directory (an extension's runtime is outside it), and base64 inflates the OJS runtime
from about 180 KB to about 253 KB gzipped.

**Writing it.** `fold_side_data` (`engine_execution.rs:1183`, one caller at line 825)
serializes `html_dependencies` while the host files still exist, but it takes no
runtime today. Pass `ctx.runtime` and read each planned file there, and embed only
stylesheet and script files, not `res:` files, since resources are not presented and
fonts would inflate the record. Gate the reads on the stage-local `want_record`
(line 605: `record_requested || ctx.observer.wants_execution_record()`), not on the
mere existence of `result.record`. A record is also built whenever
`present_from_record` is true, and that is the default, so a plain `q2 render` of an
engine that offers presentation reaches `fold_side_data` too. `want_record` also
covers `--trace` and `execute: {record: true}`; the fold runs before
`emit_engine_record`, so trace events and `.record.bin` copies carry the bytes too.
That is accepted. `wants_engine_capture_files` governs only legacy-capture figure
bytes; do not reuse it.

**Hash, staleness, version.** `html_dependencies` feeds no hash
(`record/exec_hash.rs`, `record/staleness.rs`), and the new field sits outside
`hash_definition`, so `document_hash` and `quarto_execution_hash` do not change.
`quarto_record_version` stays 1: a bump would make every older reader refuse the
record (`record/reader.rs`). Paths that leave the process in the record (map keys)
use forward slashes (`quarto_util::to_forward_slashes`).

**Size.** Measured on `~/src/q2-ojs/_extensions/ojs/dist/runtime/` (branch
`execution-records`):

| Form | Bytes | Gzipped |
|---|---|---|
| `ojs-runtime.js` raw | 502,181 | 177,089 |
| `ojs-runtime.css` raw | 2,291 | 873 |
| both as one JSON string | 529,473 | 179,322 |
| both as base64 | 672,633 | 253,372 |

For scale, the bd-sr73 reference record is 23,099 bytes gzipped per figure, so one
runtime is about eight figures, repeated in every document that uses the engine. That
is about 2 percent of the 10 MB capture warning (`CAPTURE_DOC_WARN_BYTES`,
`engine/capture_files.rs:206`), so inline stays (decision 6). The 100 KB CI-fixture
budget is prose only (EXR-4 notes, line 601): no test or script enforces it, and a
dependency-carrying record exceeds it. The writer logs a size warning when a record's
embedded dependency bytes pass a threshold. `gzip_json` already warns at 10 MB but sees
only gzipped bytes, so the new warning lives where the map is filled (or in
`gzip_record`, which can sum the map); Phase 3 picks the number from a measured record.
No per-document or per-message limit exists in `quarto-hub`, `quarto-hub-provider` or
`quarto-sync-client`. Still unmeasured: the automerge-stored size of such a record and
a hosted sync server's limits.

**Measured with the change (plans 3.1 and 4.1).** The OJS runtime: `ojs-runtime.js`
502,181 bytes raw, 177,522 gzipped; `ojs-runtime.css` 2,291 raw, 876 gzipped. The writer
warns when a record entry's embedded bytes pass 2 MiB (`DEPENDENCY_BYTES_WARN_BYTES`), about
four times the runtime. In the plain preview, the inlined runtime is 502,178 bytes in the
frame, and the frame's HTML is 624,197 bytes. It travels twice per update (metadata and
`ast_json`), about 1 MB; a structured clone of two such strings took 0.28 ms, and the
measured edit latency was 620 ms end to end. The share of that latency owed to the
runtime was not isolated. The 4.1 worker reports that the largest document in the fresh hub's automerge storage was
775,619 bytes, very likely the record (the only large file mentioning `ojs-runtime.js`;
not decoded). Not measured: a hosted sync server's limits. The owner dropped the
legacy-arm run (`QUARTO_ENGINE_RECORD_WRITE=0`).

**The legacy capture path.** `capture.result` holds `html_dependencies` with host
paths and carries no bytes. Decision 7 leaves it alone. The hub provider writes it
by default, so Phase 5 documents the fallback for extension authors.

### The editor sandbox

`MorphIframe` frames the full-DOM preview with `sandbox="allow-same-origin
allow-popups"` (`ts-packages/preview-renderer/src/iframe/MorphIframe.tsx`). The editor
morphs the iframe through `iframe.contentDocument`, so `allow-same-origin` is
load-bearing. The React viewer's `Q2PreviewIframe` adds `allow-scripts` and omits
`allow-same-origin`. A probe confirmed that a script appended to the editor iframe does
not run, so the OJS runtime there is present but inert. No note or strand records why
the editor omits scripts; `git log -S` finds only the initial commit (83ab9d28f).

Presenting and embedding dependencies cannot fix this. Adding `allow-scripts` next to
`allow-same-origin` lets the framed script remove its own sandbox, so a hub document's
code would run with the hub-client's origin, including its storage and sync
credentials, and other people write hub documents. The real fix drops
`allow-same-origin` and rebuilds the morph path on `postMessage`, as the viewer does.
That is a separate, larger change: this plan documents the limit and files a strand
(Phase 5).

## Testing recipe for the hub modes

Repeat these steps whenever a phase says "hub". Every step that runs
`q2 provide-hub` is for the user to run in a terminal.

- Start a hub: `q2 hub --project <dir> --port <p>`. It can take about a minute on a
  loaded machine, so wait for the port to listen. The project id is
  `index_document_id` in `<dir>/.quarto/hub/hub.json`.
- Start the viewer or editor: `q2 preview [--ui editor] --hub-url ws://127.0.0.1:<p>/ws
  --project <id> --no-browser --port <q>`. The viewer needs a document without
  `format: q2-html-render`. The editor needs it to reach the full-DOM preview.
- Push a record. `q2 provide-hub <id> --file <doc> --server ws://127.0.0.1:<p>/ws
  --token dev`, run from `<dir>` with `QUARTO_ENGINE_RECORD_WRITE=1`. It stops at a
  consent prompt that the user must answer in a terminal; never pass
  `--dangerously-accept-requests`. Run it once without the variable too, to see the
  legacy arm (no dependencies, include fallback only).
- Check with Playwright: count `.ojs-output` elements with content, and the runtime
  `script` elements, in the preview frame (`q2-preview.html` for the viewer,
  `about:srcdoc` for the editor).
- Use a fresh hub for each test. A record from an older hub can differ from a fresh one.

## Checklist

### Phase 0: confirm and measure

Already done in the 2026-12-21 review: the gzip sizes of the runtime, the reading of
the legacy path, the sandbox history, and the check of overlapping strands.

- [x] Confirm the route in the browser: with trace logging, or a console probe on the
  `CaptureSpliceStage` call, check that plain `q2 preview` takes `splice_record`.
- [x] Run the dependency-only test: an extension variant that returns
  `htmlDependencies` and no `include-in-header`. Record the result in every mode.
  Prediction from the code: no record-route mode loads the runtime today.
- [x] Rebuild the editor bundle (`cargo xtask build-hub-client-embed`, then
  `cargo build --bin q2`) and re-test the editor, to see whether the page errors go
  away.
- [ ] (not done: needs a hub; plan 0.1) (Low priority) Find what the earlier session's hub record lacked: its format,
  or the record-writing gate.

### Phase 1: tests first (each must fail before its fix)

Write every test here, run each, and confirm it fails for the stated reason.

Every dependency JSON in these tests carries both `stylesheets` and `scripts` arrays
(they are required keys; the `freeze_readiness.rs:206` fixture omits `stylesheets` and
is not a valid `HtmlDependency`). Derivation tests fail to compile today because the
function is missing: land a stub signature first so they fail on behavior.

- [x] Unit test (derivation, in the `dependency.rs` test module): a dependency with a
  stylesheet, a script and a `type="module"` attribute yields head text with `<style>`
  and `<script>`, stylesheets first, attributes kept.
- [x] Unit test (derivation): two dependencies (`ojs` and `ojs-extra`) with scripts
  declared out of key order come out in the global key order `collect_artifact_urls`
  gives (`ojs-extra` before `ojs`, `10.js` before `2.js`), not declaration order.
- [x] Unit test (derivation): a repeated dependency (same name and version) appears
  once; two versions both appear.
- [x] Unit test (derivation): a script with `</script` and a JS string literal holding
  `<!--` is rewritten at the literal level (`<\/script`, `<\!--`), and the result is
  not entity-escaped; a stylesheet with `</style` is rewritten.
- [x] Unit test (derivation): an unreadable file adds a warning and does not fail; a
  stylesheet with a local `url()` adds the limit warning; a value that is not a valid
  `HtmlDependency` adds a warning.
- [x] Unit test (derivation): a host path with backslashes (a literal string, not built
  with `join`) plans the same key as the forward-slash form.
- [x] Unit test (splice, in `record_splice.rs` tests; helpers `ctx()`, `parse()`,
  `record_of()`/`splice()`, and `record_splice/tests/page_dependencies.rs`'s
  `splice_of()`): set `record.metadata.quarto_engines[0].html_dependencies` to a
  dependency whose file sits in a tempdir read through `NativeRuntime`, and assert a
  unique marker from the file in `rendered.includes.header`. Fails today because
  `splice_record_with` never reads `html_dependencies`.
- [x] Unit test (splice): a non-HTML format (for example `docx`) with the same record
  adds no dependency text.
- [x] Integration test: extend `tests/integration/record_preview_splice.rs` (already
  registered in `main.rs`), which has `preview()` (drives `render_qmd_to_preview_ast`
  with `CapturePayload::Record`, returns `ast_json`) and `html_with()` (the editor
  full-HTML route), and `record_with()` to build a record. Assert the marker in both.
  `with_record` in `pipeline.rs` is only `HtmlRenderConfig::with_record`; it is not the
  harness.
- [x] Record test (fails today only by not compiling): round-trip an entry with
  embedded bytes, in the pattern of `every_execute_result_fold_field_round_trips`
  (`freeze_readiness.rs:200`), including a non-UTF-8 file (base64); the map keys use
  forward slashes; a record without the field still reads; the bytes are stable.
- [x] Regression guards (these pass today, so they are not fail-first): the golden
  record (`the_record_serializes_to_the_checked_in_golden_bytes`) is byte-identical,
  and `document_hash` and `quarto_execution_hash` do not change when the field is
  added.
- [x] Writer test: with `want_record` true, recording an engine result with a
  dependency fills the map with stylesheet and script files only. A second test drives
  an engine that builds a record under the default `present_from_record = true` with
  no `want_record` (a `with_present_from_record(false)` test would pass vacuously) and
  asserts that no dependency file is read. That needs a read-counting runtime wrapper;
  `RecordingRuntime` only records writes, so write the wrapper.

### Phase 2: Step 1 derivation and hook

- [x] Make `plan_dependency_files`, `PlannedFile`, `FileKind` and the members the
  derivation uses `pub(crate)`; extract the key/path qualifier helper shared with
  `store_html_dependencies`; add the derivation function and its byte-source parameter
  next to them, in `dependency.rs`.
- [x] Call it from `splice_record_with` for HTML targets only, reading embedded bytes
  first and host paths through `ctx.runtime` otherwise.
- [x] Run `cargo clippy -p quarto-core --all-targets -- -D warnings`,
  `cargo nextest run -p quarto-core` and `cargo fmt --all -- --check`.

### Phase 3: Step 2 record field

- [x] Add the optional map to `EngineEntry` (also the struct literals at
  `record/types.rs:296` and `record/builder.rs:205`, and the `EngineEntryInput` mirror
  near `builder.rs:67`), with its writer and reader paths, and the size warning where
  the map is filled or in `gzip_record` (pick the threshold from a measured record).
- [x] Pass the runtime into `fold_side_data` and read each planned stylesheet and
  script file there, only when the stage's `want_record` is true.
- [x] Record in the EXR-4 notes that the bd-sr73 100 KB CI-fixture budget is advisory
  (no test or script enforces it) and that a dependency-carrying record exceeds it.
- [x] Check that a Positron-cache write (`record/positron_record.rs`) does not copy the
  engine entry's embedded bytes.
- [x] Update the EXR-4 format notes (`claude-notes/plans/2026-10-28-exr-04-record-format.md`):
  the new field, why `quarto_files` is not reused, and that the version stays 1.
- [ ] (raw and gzipped sizes and the frame size measured; the hub-document size is pending the owner) Measure a real record with the runtime embedded (size, gzipped, and as a hub
  document if a hub is available), and record the numbers here.
- [x] Run `cargo clippy -p quarto-core --all-targets -- -D warnings`,
  `cargo nextest run -p quarto-core` and the `cargo fmt` check. Run
  `nextest -p` on the direct dependents of `quarto-core` that read records
  (`cargo tree -i quarto-core`), and recommend the wider run in the summary.

### Phase 4: verify end to end

For each mode, record the exact invocation, a snippet of the observed output, and a
note that the output was inspected.

- [x] Rebuild what a preview serves, or the check runs old code:
  `cd hub-client && npm run build:wasm`, `cargo xtask build-q2-preview-spa`,
  `cargo xtask build-hub-client-embed`, then `cargo build --bin q2`. Add
  `cargo xtask build-hub-mcp-bundle` only if the check includes `q2 mcp`.
- [x] `q2 render` and `q2 preview --static`: no regression, and no double load from
  this change.
- [x] (plain `q2 preview` and the editor DOM verified; hub-mirror viewer and hub editor pending the owner) Acceptance, with the dependency-only extension: plain `q2 preview` and the
  hub-mirror viewer show populated outputs; the hub editor's DOM has the runtime
  present (and inert). The hub steps are for the user to run.
- [ ] (pending the owner: needs `q2 provide-hub`) Run once with `QUARTO_ENGINE_RECORD_WRITE=0` for the hub provider and confirm the
  documented legacy behavior (no dependency, include fallback only).
- [x] Measure the re-post cost of the inlined runtime on a preview update.
- [ ] (not runnable from macOS: `aws-lc-sys` fails for the msvc target; a Windows user should run the native check) Cross-check Windows:
  `cargo clippy -p quarto-core --all-targets --target x86_64-pc-windows-msvc -- -D warnings`.

### Phase 5: documentation and bookkeeping

- [x] Document the editor limit (`q2-html-render` in the editor cannot run engine
  JavaScript) and the legacy fallback (a legacy capture carries no dependencies;
  use `include-in-header`) in `docs/guides/extensions/ts-engines-node.qmd`, the
  engine-extension author page. No page under `docs/` mentions `htmlDependencies` yet.
  Rebuild the docs embed (`cargo xtask build-agents-docs`, then `cargo build --bin q2`)
  if the page changes. If the `Q-18-15` text changes, edit the catalog entry
  (`error_catalog.json:2158`) and `docs/errors/engine/Q-18-15.qmd` together.
- [x] File a strand for the editor sandbox (drop `allow-same-origin`, rebuild the
  morph path on `postMessage`), linked to bd-vhd3lugq; it lies outside this plan.
- [x] Post the correction on bd-j0tsv4xw. Comment c-ffkikrdp says the extension has
  "no other way" to ship the runtime to a replay; the include route works on the React
  viewer, the hub viewer, and the editor's DOM. Include the observed-behavior table.
- [x] Link bd-e7b7, bd-1vwtdwtq and bd-vhd3lugq to this plan; close bd-j0tsv4xw when
  Phase 4 passes.
- [x] Render this plan: `q2 render --strict <this file>`.
- [x] Reconcile the checklist with what landed, and set `status:` to match.
- [ ] (deferred to the owner) Open the stacked PR with `gh stack` on top of workspace-4's branch. Ask before
  pushing.

## Out of scope

- A DOM postprocessor. `AGENTS.md` rules one out; Step 1 works on head text.
- Serving project files by URL from the preview server.
- Changing the extension in `~/src/q2-ojs`, except to read it.
- Presenting `resources` files, and fixing relative `url()` or `import` resolution
  for inline dependencies.
- Dependencies registered by Lua filters (`shortcode_resolve.rs`, `user_filters.rs`):
  they never reach a record.
- Embedding dependencies in the legacy capture, and sharing a dependency across
  documents (a side file or content-addressed store).
- Changing the editor sandbox.
- Fixing the page errors in the viewer and editor, unless Phase 0 shows they come from
  this work.

## Implementability review (second pass)

Date: 2026-12-21. Two read-only reviews of the rewritten plan, one for Step 1 and one
for Step 2 and bookkeeping, with the main claims spot-checked against the code.
**Verdict: implementable with changes.** No decision proved unworkable. The checklist
and design text above are already rewritten in place; this section records why.

**Risky (changed the plan):**

1. **"Reads only on the record-building path" was false.**
   `engine_execution.rs:825` is inside `if let Some(..) = result.record.take()`, and a
   record is built whenever `want_record || present_from_record`; the latter defaults to
   true (line 133). A bare runtime read would hit plain `q2 render`. The gate is the
   stage-local `want_record` (line 605). The writer test needs a read-counting runtime
   (none exists) and must not set `with_present_from_record(false)`. Fixed in Step 2
   and Phases 1 and 3.
2. **The derived order is global, not per dependency** (`apply_template.rs:392-417`):
   one sort per `css:` and `js:` prefix over every dependency's artifacts, `link_order`
   0. Fixed in Step 1; test added with two dependencies.
3. **No format gate.** `splice_record` also runs in the non-HTML Pandoc prefix stage;
   `page_dependencies` gates on `to_html` (`page_dependencies.rs:52`). Fixed in Step 1;
   test added.
4. **Escaping must be a literal-level rewrite.** Entity escapers (`html_escape`,
   `escape_html_text`) would corrupt the code, and no tag-aware helper exists. The real
   runtime has five `<!--` inside string and regex literals. Fixed in Step 1.
5. **`HtmlDependency` requires `stylesheets` and `scripts`** (`quarto_doc.rs:34-35`),
   so the `freeze_readiness.rs:206` fixture is not a valid dependency. Test fixtures
   now carry both arrays; a failed deserialize becomes a warning.
6. **Windows-written record read in WASM mis-keys files.** `output_path` uses
   `file_name()`, which on the browser's path model returns a whole `C:\ext\x.js` as
   one component. The derivation normalizes backslashes first. The Windows test runs
   through the derivation: a JSON round-trip of a path string is vacuous because
   `html_dependencies` is `Vec<Value>`.
7. **Module-script ordering and re-execution.** An inline `type="module"` script runs
   after later classic scripts, and `HeaderIncludesEffect` re-inserts every header node
   when any item changes. Both are unverified against the real runtime; Phase 0 and
   Phase 4 check them.
8. **The 100 KB budget is not enforced anywhere** (prose at EXR-4 notes line 601), so
   the "raise the budget" item had nothing to raise. Rewritten as a note.

**Minor (changed the plan):**

- Making the planner `pub(crate)` needs its private types public to the crate, and the
  key/path qualifiers are inline (`dependency.rs:112-119`): extract a helper.
- Embed only stylesheet and script files; `res:` files (fonts) would inflate the record.
- Keep `attribs` on styles as well as scripts.
- The integration harness is `tests/integration/record_preview_splice.rs`, not
  `with_record`; the golden and hash tests are regression guards that pass today.
- The Phase 5 docs target is `docs/guides/extensions/ts-engines-node.qmd`.
- `EngineEntry` struct literals at `record/types.rs:296` and `record/builder.rs:205`
  need the field.

**Checked and fine:** the `extra` flatten keeps the new key through an older reader
(no `deny_unknown_fields`, no schema validation; `record/types.rs:85-148`,
`record/reader.rs`); the golden fixture stays stable with a skip-if-empty field;
nothing in `ts-packages` or `hub-client/src` reads `html_dependencies`; `ReplayEngine`
returns the stored entry unchanged; no per-document size limit exists in the in-tree hub
code; the Phase 4 rebuild chain is complete and ordered; no new lint or error-code page
applies (decision 11); the map keys are forward-slash by construction
(`dependency.rs:326-347`).

**Wording changed:** the Step 2 "Writing it" paragraph (the false gating claim), and
the Size paragraph (the budget claim).

## What the review could not verify

- Whether the real TS OJS engine offers presentation, which decides whether the
  `present_from_record` read shows up in a plain `q2 render` of an OJS document.
- Whether a Positron-cache write copies the engine entry (checklist item added).
- Whether the OJS runtime is a `type="module"` script and tolerates a re-run.
- Windows runtime behavior of the backslash normalization (code reading only).
- The automerge-stored size of a record with the runtime and a hosted sync server's
  per-document limits (Phase 3 measures what it can).
- Anything in a browser, and any run of `q2 provide-hub`.
- Whether the extension's `ojs-preview.tsx` offers the viewer a route that avoids
  dependencies altogether, and how the OJS runtime's singleton guard behaves on a
  double load.
