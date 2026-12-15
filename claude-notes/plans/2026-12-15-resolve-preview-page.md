---
title: 'Resolve a source file to its preview page (bd-0eu69rf6)'
date: 2026-12-15
description: 'Adds `quarto/resolvePreviewPage` to `q2 lsp` and a page-lookup endpoint to the static-preview server, so a tool can map a source file to its project root and its page URL in a running preview.'
status: approved  # Q1–Q3 decided 2026-12-15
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

- [ ] `PageIndex`: a page known after a render, unknown before, replaced on
  re-render, and keyed by canonical path (a symlinked or `..` path finds the
  same entry).
- [ ] `PreviewRegistry` (`crates/quarto-lsp/src/preview.rs`, the fake
  launcher in its test module):
  - [ ] `resolve` with no session: `root` set, `previewId`/`url` null, and
    the launcher's `start` never called.
  - [ ] `resolve` with a ready session and a known page: page URL returned.
  - [ ] `resolve` with a ready session and an unknown page: `url` null,
    `previewId` and `sessionUrl` set.
  - [ ] `resolve` while the session is booting, `wait: false`: answered at
    once as `no-page`.
  - [ ] `wait: true`, unknown page: the session is asked to render the file,
    and the request is answered after that render with `rendered`.
  - [ ] `wait: true`, booting session: answered after the boot render, and
    triggers a render of the file only if the boot render did not include it.
  - [ ] `wait: true`, the file is not an input of the project (excluded,
    `_`-prefixed, wrong extension): answered at once with `not-an-input`,
    no render.
  - [ ] `wait: true`, the render fails: answered with `render-failed`,
    `url` null.
  - [ ] `wait: true`, `--no-watch` session: answered at once with
    `no-page` (that session never re-renders).
  - [ ] `wait: true`, the session stops mid-wait: the waiter is answered
    with an error, like a `previewStart` waiter.
  - [ ] `wait: true` with no session: answered at once with `no-session`.
    `resolve` never starts a session; that is `previewStart`'s job.
  - [ ] `previewStart` for an unknown page sets `exact: false`; a known page
    sets `exact: true`.
- [ ] Server dispatch (`crates/quarto-lsp/src/server.rs`): a request for
  `quarto/resolvePreviewPage` on a server without `HostServices.previews`
  answers MethodNotFound, like `previewStart`.
- [ ] Static server route (`crates/quarto-preview/src/static_mode/server.rs`):
  - [ ] known path: 200 with the URL path;
  - [ ] path inside the root but not rendered: 404;
  - [ ] path outside the root, or relative: 400;
  - [ ] missing `path` parameter: 400;
  - [ ] `wait=true` on an unrendered input: 200 once the render finishes;
  - [ ] `wait=true` past the server's time limit: 504, and the render
    continues.
- [ ] Session advertisement: `run_session` writes
  `.quarto/preview/session.json` under the root once the server listens,
  removes it on a clean stop, and a reader treats a file whose pid is dead
  as absent.
- [ ] End-to-end (`crates/quarto/tests/integration/`): start
  `q2 preview --static --no-browser` on a fixture project with `output-dir`
  set, query the route for a nested page, and fetch the returned URL (200,
  and the HTML holds the page's title).

### Phase 2: render-on-request in the session loop

- [ ] Add a request channel to `run_session`'s select loop
  (`crates/quarto/src/commands/preview_static.rs`, beside the watcher arm).
  A request carries a source path and a reply sender. The loop treats the
  path as a changed input: `classify` it, then queue the same subset render
  a watcher event would cause, so there is one render path, not two. A
  request for a path the last render already covers is answered from the
  page index without rendering.
- [ ] Replies go out when the render that includes the path finishes,
  through the same `finish_render` step that updates `PageIndex`. Several
  waiters on one path share one render.
- [ ] Expose the channel to both hosts: the static HTTP server (Phase 4) and
  `StaticSession` in `crates/quarto/src/commands/lsp.rs` (Phase 5).

### Phase 3: `PageIndex` as a lookup the server can call

- [ ] `PageIndex` lives in the `quarto` binary crate; the static server lives
  in `quarto-preview`, which cannot depend on it. Give the server a lookup
  seam: a `PageLookup` trait or `Arc<dyn Fn(&Path) -> Option<String>>` passed
  in the server's config, implemented by `PageIndex`. Alternative: move
  `PageIndex` into `quarto-preview::static_mode`. It depends only on
  `RenderReport` and `output_url`, so the move may be the cleaner option;
  decide while implementing and record the choice here.
- [ ] Canonicalize the queried path once, at the seam, the same way
  `StaticSession::url_for` does.

### Phase 4: static-server route

- [ ] `GET /api/preview/page?path=<absolute source path>[&wait=true]`
  answers `{ "status": ..., "path": "/plans/foo.html" }`, a URL path
  relative to the server's origin. The caller already has the origin.
  Status codes: 200 `rendered`, 404 `no-page` / `not-an-input`, 422
  `render-failed`, 400 for a bad `path`, 504 when `wait` hits the time
  limit (60 s; the render goes on, so a retry finds the page).
- [ ] The route is read-only, so the server's usual host checks are enough
  (it binds `127.0.0.1` by default). Check whether `--host 0.0.0.0` should
  hide the route, since it reveals absolute source paths.

### Phase 5: LSP method

- [ ] Request `quarto/resolvePreviewPage { textDocument: { uri }, wait? }` →
  `{ status, root, previewId, url, sessionUrl }`:
  - `wait` (default false): if the session has not rendered the file,
    render it first and answer afterwards (Decisions, Q1).
  - `status`: `rendered`, `no-session`, `no-page`, `not-an-input` or
    `render-failed`.
  - `root`: always set, from `PreviewLauncher::session_key`, which needs no
    session. Forward slashes on the wire (`quarto_util::to_forward_slashes`),
    like `previewStart`.
  - `previewId`: the running session for that root, or null.
  - `url`: the file's page in that session, or null when there is no
    session or the session has not rendered the file.
  - `sessionUrl`: the session's start page, or null with no session, so a
    caller can still offer something when `url` is null.
- [ ] `PreviewRegistry::resolve`. With `wait: false` it answers at once from
  the registry. With `wait: true` it parks the request as a waiter, the way
  `previewStart` parks requests while a session boots, and answers it from
  the event arm. It never starts a session.
- [ ] `PreviewSession` gets a method to request a render of one path
  (Phase 2's channel); `StaticSession` implements it, and the fake launcher
  in the tests records the calls.
- [ ] Advertise it under the existing `experimental.quarto.preview`. Bump
  `PREVIEW_PROTOCOL_VERSION` to 2, since clients gate features on it.

### Phase 6: make `previewStart` say when it fell back

- [ ] Add `exact: bool` to the `previewStart` result (per Q2). Callers that
  ignore it see no change.
- [ ] Update the protocol description in
  `claude-notes/plans/2026-11-17-q2-vscode-extension.md` (D-C) and any
  extension code that reads the result.

### Phase 7: session advertisement (Q3)

- [ ] Settle the location and the stale-file and multi-format questions
  listed under Decisions, Q3, and record the answers there.
- [ ] Write the file from `run_session` once the server listens, so both
  `q2 preview --static` and LSP-hosted sessions advertise. Write it
  atomically (temp file + rename) and remove it on a clean stop.
- [ ] Note the final format on bd-43pywabl.
- [ ] End-to-end: start `q2 preview --static`, read `session.json`, query
  the page route on the advertised port with `wait=true` for a file created
  after the session started, and fetch the page.

### Phase 8: finish

- [ ] `cargo nextest run -p quarto-lsp -p quarto-preview -p quarto`,
  `cargo clippy` with `-D warnings` on each.
- [ ] Manual end-to-end run: `cargo run --bin q2 -- preview --static
  --no-browser claude-notes`, then `curl` the route for a plan file, then
  open the URL. Record the invocation and output here.
- [ ] Manual LSP run: send `initialize` + `quarto/resolvePreviewPage` over
  stdio, before and after `previewStart`. Record the responses here.
- [ ] User-facing docs, if the route or method gets a page (decide in
  review; the LSP's custom methods may not be documented for users yet).
- [ ] Set `status: done`.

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
comment saying F3 should reuse the format. Questions to settle while
building it:

- stale files after a crash (check the pid; on Windows also check that the
  port answers);
- two sessions for one root with different `--to` values;
- whether the file belongs under `.quarto/`, which `q2 render` may clean.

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
