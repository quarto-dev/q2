---
title: 'Resolve a source file to its preview page (bd-0eu69rf6)'
date: 2026-12-15
description: 'Adds `quarto/resolvePreviewPage` to `q2 lsp` and a page-lookup endpoint to the static-preview server, so a tool can map a source file to its project root and its page URL in a running preview.'
status: in-progress  # built on braid/bd-0eu69rf6-resolve-source-file-its; done when the PR merges
braid:
  strand: bd-0eu69rf6  # related: bd-43pywabl (F3 session advertisement), bd-foum4ql3 (previewStart)
  priority: P2
  labels: [lsp, preview]
---

## Overview

A tool that holds a path to a source file (`claude-notes/plans/foo.md`, a
`.qmd`, an `.ipynb`) and wants to show it in a browser needs two answers:

1. **Which preview session serves this file?** That depends on the project
   root, the folder with `_quarto.yml` above the file. Each root has its own
   `q2 preview --static` session.
2. **Which page does this file render to?** The answer is a URL path inside
   that session, such as `/plans/foo.html`. It depends on `output-dir`,
   `output-file`, the format and the file's place in the project, so it
   cannot be guessed from the file name.

The motivating case is a terminal shortcut: select a path an agent printed,
press a key, and the page opens in a browser, starting a preview for that
project if none is running. Editors want the same lookup, for example "show
this file in the preview that is already open".

q2 knows both answers only in pieces:

- `session_root()` (`crates/quarto/src/commands/preview_static.rs`) maps a
  file to the root its preview serves. It is not exposed.
- `PageIndex` (same file) maps each rendered input to its page. It is filled
  from each render's `RenderReport` and lives only inside a running session.
- `quarto/previewStart` (`crates/quarto-lsp/src/preview.rs`, bd-foum4ql3) is
  the one way to query them today, and it has two problems for this use:
  - It **starts a session** as a side effect.
  - If the session has not rendered the file yet, it **silently returns the
    session's start page** (`url_for(..).unwrap_or(url.clone())`). The
    caller cannot tell "here is your page" from "here is the index". An
    agent writes a new plan, the user asks for it before the watcher
    re-renders, and lands on the wrong page with no signal.

This plan adds a lookup with no side effects, through both of q2's two
surfaces:

- **LSP:** `quarto/resolvePreviewPage`, for editors and anything else that
  holds an LSP connection.
- **HTTP:** a page-lookup route on the static-preview server, for tools that
  cannot hold an LSP connection, such as a terminal key binding that runs a
  short script and exits.

It also makes `previewStart` say whether it found the exact page.

**Decision (from review):** no one-shot CLI such as `q2 resolve-output
<file>`. Such a command would have to compute output paths without rendering
and would drift from the render's own logic. The question gets asked through
the LSP, or of the session that actually rendered the page.

## Checklist

### Phase 0: settle the open questions

- [x] Q1: a `wait` parameter chooses between answering at once and
  rendering the file first (see Decisions)
- [x] Q2: additive `exact` field on `previewStart`
- [x] Q3: build the session advertisement here, in the format F3 will reuse

### Phase 1: tests (TDD)

- [x] Static server route, against a fake session on the lookup channel
  (`crates/quarto-preview/tests/integration/static_page_lookup.rs`): a
  rendered page is 200 with its URL path and the decoded source path; `wait`
  (`true`/`1`/`false`/`0`) reaches the session; `no-page` and `not-an-input`
  are 404, `render-failed` 422; a missing or relative `path` or an unknown
  `wait` is 400 and never reaches the session; no answer within the limit
  is 504; a dropped request is 503; without a lookup the route is a plain
  404.
- [x] Session loop (`run_session` in process, tests in
  `crates/quarto/src/commands/preview_static.rs`): a rendered page answers
  from the index, also for a `..` spelling of the path; a text file, a file
  in a dot-directory, a missing file and a file outside the project are
  `not-an-input` without a render; `wait` renders a file written after boot
  and answers `rendered`; `wait` on a `_`-prefixed file renders and answers
  `not-an-input`; `wait` on a page whose filter is missing answers
  `render-failed`; a `--no-watch` session answers `no-page` with and
  without `wait`; a lone document's session refuses its neighbour.
- [x] `PreviewRegistry` (fake launcher, `crates/quarto-lsp/src/preview.rs`):
  `no-session` with the root and nothing started; a ready session is asked
  and its reply becomes the response (a second reply for the same ticket is
  ignored); statuses without a page keep `url` null and carry `sessionUrl`;
  while booting, `wait: false` answers `no-page` at once and `wait: true`
  parks until ready; a stop fails parked and in-flight resolves; a session
  error fails the resolve; `previewStart` reports `exact` both while
  booting and once ready.
- [x] JSON-RPC adapter (`crates/quarto-lsp/tests/integration/host.rs`):
  MethodNotFound for all three preview requests without preview services;
  `no-session` with the root through `serve_with`; bad params (no uri, a
  non-file uri, a non-boolean `wait`) are InvalidParams.
- [x] Session advertisement: unit tests in
  `crates/quarto-preview/src/static_mode/advert.rs` (camelCase JSON, no
  temporary file left, replace, remove only our own, an unreadable file is
  not ours); a running session writes it with its pid, host, port, URL and
  root and removes it on a clean stop.
- [x] End to end through the binaries:
  `preview_static_e2e::a_tool_finds_the_session_and_resolves_pages_through_it`
  (read `session.json`, resolve an existing page, `wait` on a file written
  after boot and fetch it, refuse `_quarto.yml`) and
  `lsp_preview::resolve_preview_page_finds_renders_and_refuses` (the same
  through `q2 lsp`, plus `no-session` before any `previewStart`).
- Not written: a separate `PageIndex` unit test. The session tests above
  exercise it through the lookup (canonical keys, pages added by a
  re-render).

### Phase 2: render-on-request in the session loop

- [x] `run_session` owns a `PageRequest` channel beside the watcher arm.
  `lookup_step` answers from the page index, refuses what can never be a
  page, answers `no-page` without `wait` (or in a `--no-watch` session),
  and otherwise merges the action `classify` gives the path into the
  pending render, so a lookup takes the render path an edit takes. A new
  file classifies as a full render, as its watcher event would.
- [x] `LookupWaiters` keeps two lists: lookups waiting for the next render,
  and lookups riding the render in flight. A lookup only rides a render
  that started after it arrived. When the render finishes, the index
  answers; otherwise a failed render answers `render-failed` and a clean
  one `not-an-input` (the file did not become a page of the project).
- [x] Both hosts get the channel's sending end: `SessionReady::page_lookup`
  for `q2 lsp`, `StaticServerConfig::page_lookup` for the HTTP route.

### Phase 3: `PageIndex` as a lookup the server can call

- [x] Not needed. The route asks the session loop over the channel instead
  of reading the index itself, so `PageIndex` stays in the binary crate.
  The loop canonicalizes the path, as `StaticSession::url_for` does.

### Phase 4: static-server route

- [x] `GET /__q2-preview/page?path=<absolute source path>[&wait=true]`,
  under the static server's reserved prefix (`/api/preview/*` belongs to the
  live preview's server). It answers
  `{ "status": ..., "path": "/plans/foo.html" }` with `Cache-Control:
  no-store`: 200 `rendered`, 404 `no-page` / `not-an-input`, 422
  `render-failed`, 400 for a missing or relative `path` or an unknown
  `wait`, 503 `session-stopped`, 504 `timeout` after 60 s (the render goes
  on).
- [x] A path outside the project is `not-an-input` (404), not 400 as first
  planned: only the session knows where its project ends.
- [x] `--host 0.0.0.0` keeps the route. It answers only for files that
  are pages of the project, and the server already serves those pages to
  anyone who can reach it. It can trigger a render of a project input,
  which a page view already can (lazy execution).

### Phase 5: LSP method

- [x] `quarto/resolvePreviewPage { textDocument: { uri }, wait? }` →
  `{ status, root, previewId, url, sessionUrl }`, as specified under
  Decisions, Q1. `root` comes from `PreviewLauncher::session_key` and is
  set even with no session.
- [x] `PreviewRegistry::resolve` answers at once with no session, or while
  booting without `wait`. Otherwise it hands the session a ticket through
  `PreviewSession::resolve_page`; the session answers with
  `PreviewEvent::PageResolved` through its event sink, and the event arm
  turns that into the response. Requests that `wait` while the session
  boots are parked and handed over on `Ready`. A stop fails them all.
- [x] `StaticSession::resolve_page` asks the session loop on the preview
  runtime, with no time limit (the registry fails the request if the
  session stops), and makes the page path a full URL.
- [x] `PREVIEW_PROTOCOL_VERSION` is 2. The VS Code extension only checks
  that the version is a number.

### Phase 6: make `previewStart` say when it fell back

- [x] `exact: bool` in the `previewStart` result.
- [x] Protocol description updated in
  `claude-notes/plans/2026-11-17-q2-vscode-extension.md` (D-C). The
  extension (`editors/vscode/src/preview.ts`) does not read the new field.

### Phase 7: session advertisement (Q3)

- [x] Location and the open questions settled; see Decisions, Q3.
- [x] Written from `run_session` once the server listens, so
  `q2 preview --static` and LSP-hosted sessions both advertise; atomic
  (temporary file, then rename); removed on a clean stop only if it is
  still ours.
- [x] Format noted on bd-43pywabl.
- [x] End to end: the `preview_static_e2e` test above.

### Phase 8: finish

- [x] `cargo nextest run -p quarto-preview -p quarto-lsp -p quarto` (1590
  passed before the advertisement commit) and `cargo clippy` with
  `-D warnings` on each.
- [x] Manual end-to-end runs, recorded below.
- [x] User-facing docs: "Opening a page from another tool" in
  `docs/guides/projects/preview.qmd`, covering the advertisement and the
  route. The LSP methods have no user page; their contract is the
  doc comment in `crates/quarto-lsp/src/preview.rs`.
- [ ] Set `status: done` once the PR merges.

## Manual end-to-end runs (2026-12-15)

`./target/debug/q2 preview --static --no-browser claude-notes`; the
advertisement appeared after the boot render (about 16 s):

```json
{ "version": 1, "pid": 76486, "host": "127.0.0.1", "port": 64560,
  "url": "http://127.0.0.1:64560/",
  "root": "/Users/cscheid/rooms/room-3/q2/claude-notes",
  "format": null, "pageLookup": "/__q2-preview/page" }
```

Querying the route with `curl` (path percent-encoded with `jq @uri`):

```text
this plan          -> 200 {"path":"/plans/2026-12-15-resolve-preview-page.html","status":"rendered"}
                      the page's <title> is "Resolve a source file to its preview page (bd-0eu69rf6) – q2 claude-notes"
_quarto.yml, wait  -> 404 {"path":null,"status":"not-an-input"}
plans%2Fx.md       -> 400 {"error":"`path` must be absolute","status":"bad-request"}
new scratch plan   -> 404 {"path":null,"status":"no-page"}
  same, wait=true  -> 200 {"path":"/plans/zz-scratch-lookup-check.html","status":"rendered"}
                      after 8.5 s (a full-site render, as the file's watcher event causes);
                      the page held the file's marker text
```

SIGINT stopped the preview and removed `session.json`. The scratch file was
deleted afterwards.

Over stdio against `q2 lsp` (a Python driver, on a two-file website):

```text
preview protocol: 2
resolve before start: {"status": "no-session", "root": ".../lspproj", "previewId": null, "url": null, "sessionUrl": null}
previewStart:         {"exact": true, "previewId": "preview-1", "url": "http://127.0.0.1:64572/index.html", ...}
resolve new, no wait: {"status": "no-page", "previewId": "preview-1", "url": null, "sessionUrl": "http://127.0.0.1:64572/", ...}
resolve new, wait:    {"status": "rendered", "url": "http://127.0.0.1:64572/plans/new.html", ...}
advertisement after exit exists: False
```

## Decisions

### Q1. A page the session has not rendered: `wait`

For the motivating case, "not rendered" is the common outcome, not the rare
one: an agent writes a new plan, and the user asks for it right away. So
both surfaces take a `wait` flag (LSP param `wait`, HTTP query `wait=true`):

- **`wait: false` (default):** answer at once from the page index.
  `status` says why `url` is null (`no-session`, `no-page`,
  `not-an-input`).
- **`wait: true`:** if the file is an input the session has not rendered,
  ask the session to render it, through the same subset-render path a file
  change takes (Phase 2), and answer when that render finishes with
  `rendered` or `render-failed`.

A few cases still answer at once even with `wait: true`:

- **No session for the root:** `no-session`. Resolving never starts a
  session; a caller that wants one calls `previewStart`, or starts
  `q2 preview --static` and finds it through the advertisement (Q3).
- **Not an input of the project** (excluded, `_`-prefixed, unknown
  extension): `not-an-input`. Rendering would not produce a page.
- **A `--no-watch` session:** `no-page`. Such a session promises never
  to re-render.

Rendering on request is a side effect, which `wait` makes explicit; the
default call stays read-only.

### Q2. `previewStart` and the fallback: additive `exact`

`previewStart` keeps returning the start page when it has no exact page,
and adds `exact: false` (option (a) of the review). It is additive, so old
clients keep working. Later `previewStart` could reuse the `wait` machinery
to wait for the exact page instead.

### Q3. Finding a running session from outside the LSP: build the advertisement here

The HTTP route answers only once a caller knows the session's port.
bd-43pywabl (F3) planned for this: a running preview advertises its session
at `.quarto/preview/session.json` under the root, with
`{ pid, port, host, url, format }`. A caller walks up from the file until it
finds that file, checks that the pid is alive, and queries the route.

This strand builds the advertisement, for both `q2 preview --static` and
LSP-hosted sessions, since both run `run_session`. bd-43pywabl has a
comment saying F3 should reuse the format. The questions, as settled:

- **Location.** `<project dir>/.quarto/preview/session.json`; for a lone
  document, the document's directory. Nothing cleans `.quarto/preview/`
  (the sweep covers `.quarto/preview-out/` only), and the watch policy
  ignores dot-directories, so writing it never triggers a render.
- **Stale files.** A clean stop removes the file; a killed session leaves
  it. Readers check that `pid` is alive (and may check that the port
  answers). q2 itself has no reader yet, so it carries no pid check.
- **Two sessions for one root** (another `--to`, or two lone documents in
  one directory): the last one started owns the file. A stopping session
  removes it only if it still names that session's pid and port, so it
  never removes a newer session's advertisement.
- **Format.** `{version, pid, host, port, url, root, format, pageLookup}`,
  `version` 1; `root` uses forward slashes, and `format` is `--to` or null.

## Notes

- `session_root()` takes a `profile` argument, and the LSP passes `&[]`. A
  tool that previews with a profile gets a different root only if profiles
  move the project root. They do not today, so this is noted but not acted
  on.
- Use a URL path, not a full URL, in the HTTP answer. The same session can
  be reached at more than one origin (a forwarded port, `localhost` vs
  `127.0.0.1`), and the caller knows which one it used.
- The page index is already shared (`Arc<RwLock<..>>`) and merges subset
  re-renders without dropping pages, so concurrent lookups during a render
  are safe and return the last finished render's answer.
