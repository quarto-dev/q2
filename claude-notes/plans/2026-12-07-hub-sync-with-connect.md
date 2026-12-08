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

- \[x\] Tests for the first-attach table above, against an in-process
  upstream (`quarto-hub/tests/integration/upstream_project.rs`). The rules
  are in "First attach: decisions" below.
- \[x\] Add the `--upstream`, `--upstream-index`, `--token-command` and
  `--token` options to `q2 hub`, persist the upstream in `hub.json`, and add
  the mutual exclusions.
- \[x\] Test a round trip: a file edited on disk reaches the upstream, an
  upstream edit is written to disk, and a file created on either side
  appears on the other.
- \[x\] Add files created on disk while the hub runs to the index (found
  while testing the round trip; see the decisions below).
- \[x\] End to end with two `q2 hub` processes (see "Verification").

### Phase 3: the Connect form

- \[x\] Resolve the content (`quarto-hub/src/connect.rs`): the
  `HX-Redirect` parse, the owner's sync-choice answer (an error sending
  them to the browser once; the CLI never posts `action=sync` or `keep`),
  and the no-access answer. No JSON route was asked for yet.
- \[x\] Check the caller's role first (`GET /__api__/v1/content/{guid}`)
  and refuse Reviewers and viewers; see "Connect: decisions".
- \[x\] Add `--connect` and `--content`, building the sync URL and the
  `posit connect token` command. `--content` also takes a Connect URL
  holding the GUID. `--token`, `$Q2_HUB_UPSTREAM_TOKEN` (for an API key)
  and `--token-command` override posit-cli.
- \[x\] Test the response handling against an in-process fake built from
  the satellite's handler (`quarto-hub/tests/integration/connect_content.rs`).
  `fakeconnect` accepts only `Authorization: Key` and cookie logins, so it
  cannot stand in for the bearer path without changing connect-satellites.
- \[x\] End to end through the binary against a stdlib fake Connect in
  front of a real `q2 hub` upstream (see "Verification").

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

## First attach: decisions

What the code did before this work, for a directory with no record of
the upstream: `reconcile_files_with_index` adds every local project file
the upstream index lacks, so it is uploaded, and `sync_all_documents`
treats a file present on both sides with no sync checkpoint as changed on
disk, so `update_text` replaces the upstream text with the local text. No
merge. That is the failure the table warns about, so:

- `upstream::check_attach` runs after the upstream index loads and before
  any reconciliation or sync.
- `hub.json` records the upstream (`upstream`: URL, index id, whether it
  was authenticated, Connect server and content), written only after the
  first sync succeeds, so a refused or failed attach is checked again next
  time. It never records a token or a token command (see "Security review
  fixes").
- Recorded with this index id: resume. Recorded with another: refuse,
  naming the recorded URL.
- Never recorded: allowed when the directory has no project files (clone),
  when the upstream index is empty (push), or when every local project
  file is in the upstream with identical content (upstream-only files are
  then cloned). Otherwise refuse, listing up to ten files. There is no
  override flag; clone into an empty directory instead.
- Only project files count, as `ProjectFiles::discover` classifies them:
  hidden directories (`.git/`), `_site/`, `node_modules/` and so on are
  skipped, and only known extensions are synced, so `.env` and the like are
  never uploaded. The same filter applies to the paths the upstream index
  names, so a collaborator cannot make the hub read or write anything else
  (`sync::IndexPaths::ProjectFiles`).
- `DiskWritePolicy::WriteBack` is right for this mode; no new value.
- A running `q2 hub` only synced files already in the index: a file
  created on disk reached the index only at the next start. With an
  upstream, `HubContext::sync_file` now adds a new project file (the
  watcher reports sources) and `sync_all` (the periodic sync) runs the
  reconciliation first, for images, `_quarto.yml` and the like. A plain
  `q2 hub` still has the gap; see "Follow-ups".

Deletion is not synced in either direction, as before this work:

- A file deleted locally (it has a sync checkpoint) is skipped and stays
  in the upstream index.
- A file deleted upstream (removed from the index) whose local copy
  remains is added back to the index by the reconciliation, as a new
  document. So a deletion in the browser is undone by a running local hub.

## Connect: decisions

From connect-satellites `quartohub/quartohub/app.py` (`POST
/open-content`), `sync.py` (`DocumentGate`) and `projects.py`, read on
2026-12-07 at e9f6ed7:

- `open-content` answers a 200 with `hx-redirect:
  {mount}/editor/index.html#/share/<docId>?server={mount}/sync/ws&file=&name=&content_guid=`.
  The CLI takes the sync URL from `server=`, resolved against the Connect
  server as the browser does, and falls back to
  `<server>/__sat__/quartohub/sync/ws`.
- Its other answers carry `qh-partial: 1`: the owner's sync choice (200,
  no redirect), the request-access dialog (403), and refusals (401, 403,
  409, 503) with a heading and a message. The CLI quotes their text.
- **`DocumentGate` does not separate reading from writing.** Anyone who
  may open the project (`OPEN_ROLES`: owner, editor, reviewer) may write
  its documents through sync. So the CLI looks up the caller's `app_role`
  first and syncs only for `owner` and `editor` (Collaborator). It does
  so before `open-content`, so a refused caller gets no grant. This is a
  client-side policy; the server would accept a Reviewer's edits.
- A 401 on either request runs the token command again with `--refresh`;
  a second 401 is "sign in again".
- A bare `q2 hub` in an attached directory asks Connect again, so the role
  check and the grant are fresh on every start, and the sync URL always
  comes from Connect.
- The sync URL must be on the Connect server and under the satellite's
  mount (`<server>/__sat__/quartohub/`). Connect serves published content
  on the same host, so the host alone is not enough.
- **posit-cli matches `--server` exactly.** It finds credentials by the
  URL as it was given to `posit connect login`, trailing slash included
  (posit-cli 0.3.0), so `posit_token_source` tries both spellings and
  keeps the first that has a token (`FirstSignedIn`). Found on dogfood,
  where the login was `https://dogfood.team.pct.posit.it/`.
- With `--connect`, the Connect lookup runs before the project directory
  or `.quarto/hub` is created, so a failed lookup leaves nothing on disk.
  A recorded Connect upstream is looked up after storage opens, since
  the record is in `hub.json`.

## Verification

The Phase 2 and Phase 3 runs below predate the security review fixes. Two
things they record have changed: `hub.json` no longer holds
`upstream.token_command`, and a share link whose `server=` is another host
or port is refused. The "End to end" run is current.

Phase 2, end to end with the real binary (2026-12-07):

```sh
q2 hub --project up --port 3101 --sync-interval 2
q2 hub --project local --port 3102 --sync-interval 2 \
  --upstream ws://127.0.0.1:3101/ws --upstream-index <id from up/.quarto/hub/hub.json> \
  --token-command 'echo dummy-token'
```

Observed, by reading the files:

- `local/` did not exist; it was created and holds `_quarto.yml` and
  `index.qmd` with the upstream content. `local/.quarto/hub/hub.json` has
  `upstream.url`, `upstream.index_document_id` and
  `upstream.token_command: ["echo", "dummy-token"]`. The index id does
  not appear in the log.
- Editing `local/index.qmd` and creating `local/agent.qmd` reached `up/`;
  an edit to `up/index.qmd` reached `local/index.qmd`.
- After stopping the local hub, a file created offline reached `up/` when
  `q2 hub --project local` restarted with no upstream options.
- `q2 hub --project other --upstream … --upstream-index …` with a
  different `other/index.qmd` exited with "refusing to sync … index.qmd:
  differs from the upstream copy", recorded nothing, and left
  `up/index.qmd` untouched.

Phase 3, end to end with the real binary and a fake Connect
(`fake_connect.py`, a stdlib HTTP server answering the content lookup and
`open-content` with a share link whose `server=` is a real `q2 hub`):

```sh
q2 hub --project local --connect http://127.0.0.1:3202 \
  --content 0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0 --token-command 'echo good'
```

- `local/` got the upstream's `index.qmd` and `_quarto.yml`; `hub.json`
  records `connect_server`, `connect_content_guid` and the token command;
  a local edit reached the upstream's disk.
- The fake saw one content lookup and one `open-content`.
- `--token bad` failed at once: "the server refused the token; supply a
  valid one and restart".
- With the fake answering `app_role: reviewer`, the CLI refused ("you have
  Reviewer access … needs Collaborator access") and never called
  `open-content`.

Not verified: a real Connect with the quartohub satellite and posit-cli
(Phase 4).

## Security review fixes (2026-12-08)

A security review of this branch found ten issues, each fixed test-first
in this commit. The fixes share one idea: **the upstream index and
`hub.json` are attacker-controlled input.** Remote collaborators write the
index, and `hub.json` sits in the project directory, which may arrive as
an archive or a clone. Neither is trusted.

### Files

- \[x\] **The upstream index could name any path.** An entry such as
  `.env` uploaded the local file; an entry such as `.Rprofile` was created
  on disk. A sync with an upstream now touches only paths that
  `discovery::classify` accepts as project files
  (`sync::IndexPaths::ProjectFiles`).
- \[x\] **A symlink could escape the project.** A link such as `secret.png
  -> ~/.ssh/id_rsa` was read into a document and pushed to the upstream.
  One rule now applies wherever a path is read, written or compared: it is
  synced only when it resolves inside the project root
  (`sync::resolves_inside`). A link to another project file still syncs.

### The token

- \[x\] **The bearer token went wherever the share link pointed.**
  `project_from_share_link` now refuses a `server=` that leaves the
  Connect server, downgrades https to cleartext, carries credentials, or
  sits outside the satellite's mount.
- \[x\] **`hub.json` could run a command or redirect a token.** It
  recorded the token command, so a planted command ran on the next start.
  The command is no longer recorded; a Connect upstream resumes by asking
  Connect again, and `$Q2_HUB_UPSTREAM_TOKEN` is sent only to an upstream
  named on the command line.
- \[x\] **A token could go over cleartext `ws://` or `http://`.** Refused
  beyond loopback unless `Q2_HUB_UPSTREAM_ALLOW_INSECURE=1`.
- \[x\] **Document ids leaked into logs and errors.** They are bearer
  tokens to the upstream, so they stay out of `info` and `warn` logs,
  error messages and `ConnectProject`'s `Debug`.
- \[x\] **`--token` is visible on the command line.** Its help now points
  to the environment variable.

### The local listener

- \[x\] **The listener served more than this machine.** With an
  authenticated upstream it could bind a non-loopback address, and it
  answered any `Host` or `Origin`. It must now bind loopback, and refuses
  a request whose `Host` is not loopback (DNS rebinding) or whose `Origin`
  is not loopback (a web page).

### Hardening

- \[x\] **A refusal from Connect could write terminal escapes.**
  `excerpt` turns control characters into spaces.
- \[x\] **The token command could hang forever.** It is killed after 30
  seconds and the attempt is retried.

Regression tests live in `tests/integration/upstream_project.rs`,
`tests/integration/upstream_auth.rs`, and the `plan_upstream` unit tests
in `crates/quarto/src/commands/hub.rs`.

### Decisions

- **`classify` decides which paths sync, in both directions.** A file the
  upstream holds under an extension it does not know is not cloned, and
  the hub warns once per path. A plain `q2 hub` and `q2 preview` keep
  `IndexPaths::Any`, because single-file preview indexes include targets
  that `classify` does not know.
- **Symlinks are resolved, not refused.** Refusing every symlink would be
  simpler to state, but checking only the last path component misses a
  symlinked directory, and skipping links at attach lets one that syncs
  later replace the upstream copy unseen. So the rule is the one
  `sync_all_documents` already had: resolve the path, and require it to
  stay inside the root.
- **`hub.json` holds no credentials.** Nothing in it runs a program, and
  nothing in it chooses where an ambient credential goes. The cost:
  resuming a sync that used `--token-command`, `--token` or the
  environment token needs the option again. Resuming a Connect sync with
  posit-cli needs nothing.
- **The listener stays on TCP** for local clients such as a hub-client
  dev server; the loopback and `Host`/`Origin` rules stand in for client
  authentication. A unix socket and an OIDC-authenticated hub are not
  restricted.
- **Not fixed: other users of a shared machine.** They can connect to a
  loopback port, and a client that claims the upstream's peer id gets the
  hub's documents announced. `--socket` keeps them out; samod cannot close
  one accepted connection, so the claim cannot be refused cleanly.

### End to end

With the real binary, an upstream `q2 hub --project up --port 3101`, and
`--token-command 'echo dummy-token'`. The output was read.

```sh
q2 hub --project c1 --upstream ws://192.0.2.10/ws --upstream-index <id> --token secret
# Error: Server error: refusing to send a token to 192.0.2.10 over ws://, which is
# not encrypted. Use wss://, or set Q2_HUB_UPSTREAM_ALLOW_INSECURE=1 to allow it

q2 hub --project c2 --host 0.0.0.0 --upstream ws://127.0.0.1:3101/ws \
  --upstream-index <id> --token-command 'echo dummy-token'
# Error: Server error: refusing to listen on 0.0.0.0 while syncing with an
# authenticated upstream: ...

q2 hub --project local --port 3102 --sync-interval 2 \
  --upstream ws://127.0.0.1:3101/ws --upstream-index <id> \
  --token-command 'echo dummy-token'
```

- `local/.quarto/hub/hub.json` has `upstream: {url, index_document_id,
  authenticated: true}` and no command. The index id is not in the log.
- Edits and a new `agent.qmd` went both ways. A `local/.env` created
  beside them did not reach `up/`.
- `curl` against the local hub: plain `GET /health` 200; `Origin:
  http://localhost:5173` 200; `Origin: https://evil.example.com` 403 on
  `/health`, `/api/documents` and the `/ws` upgrade; `Host:
  evil.example.com` 403; a `/ws` upgrade without `Origin` 101. The
  upstream hub, which has no token, still answers a foreign origin 200.
- A bare `q2 hub --project local` with `Q2_HUB_UPSTREAM_TOKEN` set warned
  that the variable is not used and exited: "this directory syncs with
  ws://127.0.0.1:3101/ws, which needs a token. Give --token-command or
  --token again".
- With `upstream.token_command: ["sh", "-c", "touch PWNED; echo x"]` added
  to `hub.json` by hand, a bare `q2 hub` exited the same way, and so did
  not create `PWNED`. Neither did a resume with `--token-command 'echo
  dummy-token'`, which synced a file created offline.

Not run end to end: the index-path filter and the symlink rule need a
client that writes the upstream index, so they are covered by
`tests/integration/upstream_project.rs` against a real in-process hub. The
sync URL pin, the document id redaction and the excerpt cleaning are
covered by unit tests. The Connect resume path is covered by unit tests of
`plan_upstream` and by `connect_content.rs`; a real Connect is still
Phase 4.

## Follow-ups

- A plain `q2 hub` (no upstream) does not add files created on disk while
  it runs, nor deleted ones. Same fix as the upstream mode, but it changes
  `q2 hub` and `q2 preview` behaviour, so it is left for its own change.
- Deletion sync, both directions (see "First attach: decisions").
- The sync code logs file document ids at `debug`, and `SyncError` carries
  them. They are bearer tokens to an upstream like Connect. (`info`,
  `warn` and error messages no longer name them.)
- Ask connect-satellites for a JSON `open-content` answer, and for
  `DocumentGate` to refuse writes from callers who may only review.
- The local listener: decided for web pages and other machines (see
  "Security review fixes"). Other users of a shared machine can still
  connect to the loopback port; refusing a client that claims the
  upstream's peer id needs samod support, or the hub reading the
  handshake itself.
- `q2 preview --allow-edit` with share guests has the index-path exposure
  this branch closed for upstream projects: a guest can name any path
  under the project root. It keeps `IndexPaths::Any` because single-file
  preview indexes include targets that `classify` does not know.
- An upstream file with an extension `classify` does not know is not
  cloned. Decide whether hub-client should refuse to create such files, or
  the list of extensions should grow.
- Windows: `quarto-hub` cannot be cross-checked from macOS (`ring` builds C
  for the target). The `CommandTokenSource` tests have `cmd /C` variants
  that need a native Windows run.

## Out of scope

- Logging in to Connect from q2. posit-cli owns it; see
  `2026-12-02-connect-interactive-login.md` for the q2-native alternative.
- Listing or discovering projects. The user supplies the content GUID or URL.
  The MCP tool `list_quartohub_content` exists if this is needed later.
- The Positron button itself.
- Changes to Connect. None are needed.
- Changes to connect-satellites, apart from asking for the JSON
  `open-content` answer recommended above.
