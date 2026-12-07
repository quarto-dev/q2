---
title: 'Keep a local project directory in sync with a Quarto Hub project on Posit Connect'
date: 2026-12-07
description: 'Lets `q2 hub` sync a local directory with a Quarto Hub project hosted on Posit Connect, authenticating to Connect with an OAuth bearer token.'
status: draft  # proposal; not yet approved for execution
---

## Goal

A user who has a Quarto Hub project on Posit Connect runs one `q2` process
on their machine. The process keeps a local directory in sync with that
project. Local tools, such as an editor, Positron, or a coding agent, edit
files on disk as usual. The process pushes their changes to the project on
Connect and writes changes from collaborators back to disk.

Positron's target UX is a single button. This plan builds the CLI that the
button would run.

There is no q2 issue or strand for this yet. Create a strand before starting,
and reference this plan from it.

Related:

- posit-dev/connect#51026, the Connect side. Its findings comment is the
  source of the section on what Connect already does.
- quarto-dev/q2#323 (remote MCP server).
- `2026-11-13-preview-against-remote-hub.md` (bd-yq3awhmw). It built
  upstream mirroring for `q2 preview --hub-url`. That is the mechanism this
  plan reuses.
- `2026-12-02-connect-interactive-login.md` (bd-uww8gfzs). It covers
  Connect's OAuth server and how q2 might log in. This plan delegates login
  to posit-cli instead.

## What Connect already does

Validated by reading Connect's source on 2026-12-07 (posit-dev/connect#51026).
Nothing here needs a Connect change.

- **The sync endpoint** is `wss://<connect>/__sat__/quartohub/sync/ws`. It is
  served by the `quartohub` satellite (posit-dev/connect-satellites,
  `quartohub/`), behind Connect's `/__sat__/` proxy.
- **Bearer tokens work on the WebSocket upgrade.** Connect authenticates the
  HTTP handshake before the proxy forwards it. It accepts
  `Authorization: Bearer <token>` for an OAuth access token, and
  `Authorization: Key <key>` for an API key. The proxy then adds a signed
  `RStudio-Connect-Credentials` header for that user. The satellite trusts
  only that header.
- **Getting a token.** The token is an ephemeral Connect API key with the
  user's full role. posit-cli 0.3.0 or later issues it (`uv tool upgrade
  posit-cli`):
  - `posit connect login` signs in with OAuth and stores the tokens in the OS
    keyring.
  - `posit connect token` prints the stored access token as is, **without
    contacting the server**, so it may print an expired token.
  - `posit connect token --refresh` gets a new one. Use it after a 401.
    Concurrent refreshes are safe.
  - Select the server with `--server <url>` or `--name <nickname>`.
    `--format json` prints `access_token`, `token_type` and `server` instead
    of the bare token.
  - Exit status 0 means success. 4 means the user must log in again: there
    are no stored credentials, or the server refused the refresh. 1 means
    any other error, such as an unreachable server. On failure nothing is
    printed on stdout.
  - It never prompts, and never prints an API key.
- **Tokens last one hour.** Connect checks the token only on the handshake.
  An open socket outlives its token, so every reconnect needs a fresh token.
- **An expired or invalid token gets an HTTP 401 on the handshake.** The
  response body is Connect's HTML error page, not JSON. Act on the status
  alone. There is no `WWW-Authenticate` challenge on this path.
- **API keys** work the same way. They suit headless use, but an admin can
  turn them off (`Authentication.APIKeyAuth = false`). OAuth access tokens
  work even then, so bearer tokens are the default.
- **The satellite's `DocumentGate`** checks every sync frame. The caller may
  sync only documents of projects they own or were granted, and those
  the files of those projects. It also lets through a `sync` frame for a document the hub
  does not have yet, because that is a client creating a new file. Anything
  else closes the socket with code `1008`. A grant revoked while connected
  takes effect on the next connection.
- **A grant is created when a user opens the content.** The first time a
  non-owner opens it (`POST /__sat__/quartohub/open-content`), the satellite
  records a grant. Until then `DocumentGate` refuses that user the project's
  documents, even if Connect lets them see the content. The owner has no
  such gap.
- **Document ids are bearer tokens** to the satellite (its README, "Design
  rules"). Anyone holding one can sync that document through the hub, subject
  to `DocumentGate`. Never log one. `upstream.rs` currently logs
  `index_doc_id` at `info`, which is fine for a local hub but not here.

## What q2 already has

- **Upstream mirroring** (`crates/quarto-hub/src/upstream.rs`).
  `UpstreamConfig { url, index_doc_id }`, `connect_upstream`,
  `load_upstream_index`, `prefetch_files`, and `HubSharePolicy`, which turns
  `announce` on only for the upstream peer.
  - In `HubContext` startup (`context.rs`, around the `config.upstream`
    branch), an upstream index replaces `load_or_create_index`. File
    reconciliation and the initial filesystem sync then run when there is a
    project root.
  - So the two already compose in the library. Only `q2 preview --hub-url`
    sets `upstream`, and it forces standalone mode. `q2 hub` sets
    `upstream: None` (`crates/quarto/src/commands/hub.rs`).
- **Authenticated dialing** (`crates/quarto-hub-provider/src/dialer.rs`).
  - `BearerDialer` asks a `TokenSource` for a fresh token on every connect
    and reconnect, and sends `Authorization: Bearer`.
  - `HeaderDialer` sends fixed headers.
  - samod's own `dial_websocket` cannot send headers, which is why these
    exist.
  - `quarto-hub-provider` depends on `quarto-hub`, so `quarto-hub` cannot
    use them where they are.
- **`--peer`** on `q2 hub` (`peer.rs`) dials with samod's plain
  `dial_websocket`: no headers, and the default announce-off share policy.
  It is not usable for this. Leave it alone.

## Proposed design

### Command line

`q2 hub --project <dir>` already means the project directory, so the issue's
`--project <id>` sketch cannot be used as written. Proposal:

```sh
# Connect-aware: resolve the project from the content, get tokens from posit-cli
q2 hub --project . --connect https://connect.example.com --content <content-guid>

# Low-level: any authenticated upstream
q2 hub --project . \
  --upstream wss://connect.example.com/__sat__/quartohub/sync/ws \
  --upstream-index <index-doc-id> \
  --token-command 'posit connect token'
```

- The Connect form builds the sync URL from the server address, resolves the
  index document from the content GUID (see "Resolving the project"), and
  uses `posit connect token --server <server>` as the token command, with
  `--refresh` after a 401.
- `--token-command` runs a command for each connection attempt and uses its
  trimmed stdout as the bearer token. Also accept a static token, such as
  `--token` or a `Q2_HUB_UPSTREAM_TOKEN` environment variable, for tests and
  CI.
- Persist the upstream URL, index id and content GUID in `hub.json`, so that
  a bare `q2 hub` in that directory resumes the sync. Never persist a token.
- `--upstream` conflicts with `--no-project` and `--peer`. Keep the
  mutual-exclusion style `preview.rs` uses for `--hub-url`.

### Authenticated upstream

1. Move `TokenSource`, `StaticTokenSource`, `BearerDialer` and the shared
   transport helpers from `quarto-hub-provider` down into `quarto-hub` (for
   example `quarto-hub/src/dialer.rs`), and re-export them from
   `quarto-hub-provider`, so it keeps working unchanged.
2. Add an optional token source to `UpstreamConfig`. With one,
   `connect_upstream` dials with `repo.dial(backoff, BearerDialer::new(...))`,
   as `quarto-hub-provider/src/join.rs` does. Without one, it keeps
   `dial_websocket`, so `q2 preview --hub-url` is unchanged.
3. Add a `CommandTokenSource` that runs the token command.
   - Report a failure of the command as a transient dial error, with the
     command's stderr.
   - `posit connect token` does not check expiry, so a 401 on the handshake
     is the normal way to find out a token expired. After a 401, the next
     attempt must ask for a new token. For the Connect form that means
     running the command with `--refresh` appended. Model this in the token
     source, for example `fresh_bearer(after_unauthorized: bool)`, or a
     second "refresh command".
   - The token command exiting with status 4 is permanent: stop dialing and
     tell the user to run `posit connect login --server <server>`. A 401
     right after `--refresh` succeeded means the same thing.
4. `CONNECT_TIMEOUT` (15 s) also covers the first token fetch. Check that
   this is enough when posit-cli has to refresh.

### Resolving the project from Connect content

The satellite has no JSON route that maps a content GUID to the project's
index document. Today the only way, for browsers, is:

- `POST /__sat__/quartohub/open-content` with form field
  `content_guid=<guid>` (an htmx request).
- It checks the caller and creates the project the first time.
- For a non-owner, it records the grant `DocumentGate` needs.
- It answers the editor link in the `HX-Redirect` header,
  `{mount}/editor/index.html#/share/<docId>?server=...&content_guid=...`.

A CLI can send the same request with the bearer token, and parse `<docId>`
out of `HX-Redirect`. That works today, but it depends on an htmx response
meant for a page, and has these cases:

- When the owner has to choose whether to import a newer Connect version, the
  answer is that choice as an HTML partial, not a redirect. The choice's
  buttons post the same request with `action=keep` or `action=sync`. The CLI
  could post `action=keep`, or stop and tell the user to open the project in
  the browser once.
- A caller without Reviewer access gets the request-access dialog, as HTML.
  Report it as "you do not have access to this content".
- Any other refusal is an HTML partial with a heading and a message.

**Recommendation:** ask connect-satellites for a small JSON route, for example
`POST /__sat__/quartohub/open-content` with `Accept: application/json`
answering `{"index_doc_id": ..., "sync_url": ...}`, with the same checks and
grant. Use the `HX-Redirect` parse only as a fallback until the route exists.
Either way, step 1 of the Connect form is this call, because it creates the
grant.

Also confirm which Connect content role may edit through sync. Reviewers open
the editor to comment. Check whether `DocumentGate` lets them write file
documents. If it does, a reviewer's local edits would land in the project.

### First attach: the local directory against an existing project

This is the main open design question, and the part to test first.

At startup, `HubContext` loads the upstream index and then runs
`reconcile_files_with_index` and `sync_all_documents` against the local
files. Find out exactly what those do in each case below. Then decide on a
rule and test it.

| Local directory | Upstream project | Wanted |
|---|---|---|
| Empty, or does not exist | Has files | Clone: write every upstream file to disk. |
| Has files, no `hub.json` | Has files | Refuse unless the files match, or require an explicit flag. Silently merging two unrelated projects, or pushing a local `.git/`, build output or secrets to Connect, is the failure to avoid. |
| Has files, `hub.json` for this upstream | Has files | Resume: ordinary two-way sync. |
| Has files, `hub.json` for a different project | Any | Refuse. |
| Has files | Empty (new content) | Push: upload the local files as the project. |

Things to check in the code:

- Which ignore rules `reconcile_files_with_index` applies. It decides what
  becomes a document and is then pushed to Connect.
- What `sync_all_documents` does when a file exists both on disk and
  upstream with different content: which side wins, or whether it merges.
- Whether `DiskWritePolicy` needs a value for this mode.
- What happens to a file deleted locally while offline, and to one deleted
  upstream.

### The local listener

`q2 hub` always serves its own sync endpoint (`127.0.0.1:3000` by default)
with no authentication. With an authenticated upstream, a local process can
ask the local hub for any document id, and the local hub will fetch it from
Connect with the user's token. Because document ids are bearer tokens, that
gives nothing a process holding the id couldn't already get. Still, decide on
purpose whether this mode should:

- listen at all;
- listen only on a unix socket (`--socket`);
- keep TCP, for a local hub-client or Positron.

Note also the warning in `upstream.rs` that peer ids are self-asserted: a
local client that claims the peer id of the upstream gets announcements.

## Plan

Follow the repository's TDD workflow: write the tests in each phase before
the code.

### Phase 1: an authenticated upstream (library)

- \[x\] Tests:
  - two in-process hubs, the upstream requiring a bearer header, as
    `quarto-hub-provider/tests/integration/auth_bridge.rs` does for its
    server (`quarto-hub/tests/integration/upstream_auth.rs`; a TCP proxy in
    front of the upstream lets a test drop the connection);
  - the local hub syncs with a valid token;
  - a 401 on the first connect fails `connect_upstream` with a clear error
    (fast when the token source gives up, else at the connect timeout,
    naming the 401);
  - a 401 after a reconnect fetches a new token and recovers.
- \[x\] Move the dialer and token types into `quarto-hub`
  (`quarto-hub/src/dialer.rs`), and re-export them from
  `quarto-hub-provider`. Their error type is `quarto_hub::dialer::TransportError`;
  `ProviderError` converts from it.
- \[x\] Add the optional token source to `UpstreamConfig` and use it in
  `connect_upstream`.
- \[x\] Add `CommandTokenSource`. A 401 reaches the token source through a
  new `TokenSource::note_unauthorized` (default: nothing), and a source
  returns `TransportError::LoginRequired` to stop dialing for good.
  `StaticTokenSource::strict` treats its first 401 as final.
- \[x\] Stop logging the upstream index id at `info`. File document ids
  are still logged at `debug` and `warn` by the sync code; see "Follow-ups".

### Phase 2: `q2 hub` with an upstream (project mode)

- \[ \] Tests for the first-attach table above, against an in-process
  upstream. Settle the rule for each row first (see "First attach").
- \[ \] Add the `--upstream`, `--upstream-index`, `--token-command` and
  `--token` options to `q2 hub`, persist the upstream in `hub.json`, and add
  the mutual exclusions.
- \[ \] Test a round trip: a file edited on disk reaches the upstream, an
  upstream edit is written to disk, and a file created on either side
  appears on the other.

### Phase 3: the Connect form

- \[ \] Resolve the content: `open-content` (JSON route if connect-satellites
  adds one, else the `HX-Redirect` parse), including the owner's
  sync-choice answer and the no-access answer.
- \[ \] Add `--connect` and `--content`, building the sync URL and the
  `posit connect token` command.
- \[ \] Unit-test the response parsing against recorded responses. The
  satellite's `fakeconnect` (connect-satellites) may help for an
  integration test.

### Phase 4: manual end-to-end test on a real Connect

This needs a Connect server running the quartohub satellite with OAuth
clients enabled, and posit-cli 0.3.0 or later.

- \[ \] `posit connect login`, then
  `q2 hub -vv --project ./demo --connect <server> --content <guid>` on a
  project you own.
- \[ \] Edit a `.qmd` on disk. It appears in the Quarto Hub editor in the
  browser.
- \[ \] Edit in the browser. The file changes on disk.
- \[ \] Have a coding agent edit and create files in the directory. They
  reach the browser.
- \[ \] Use content you cannot open. Expect a clear "no access" error, not a
  hang.
- \[ \] Use content you were just given Reviewer access to, never opened in
  the browser. The CLI's `open-content` call creates the grant, so the sync
  works.
- \[ \] Keep it running past one hour, then break the connection, for
  example by turning Wi-Fi off and on. The first redial gets a 401, then
  `--refresh` supplies a new token and it reconnects.
- \[ \] `posit connect logout`, then break the connection. The token command
  exits with status 4, and `q2 hub` stops redialing and tells you to log in
  again.
- \[ \] `--token` with a Connect API key in place of OAuth
  (`Authorization: Key` is the alternative if `Bearer` with a key ever
  fails).

## Out of scope

- Logging in to Connect from q2. posit-cli owns it; see
  `2026-12-02-connect-interactive-login.md` for the q2-native alternative.
- Listing or discovering projects. The user supplies the content GUID or URL.
  The MCP tool `list_quartohub_content` exists if this is needed later.
- The Positron button itself.
- Changes to Connect. None are needed.
- Changes to connect-satellites, apart from asking for the JSON
  `open-content` answer recommended above.
