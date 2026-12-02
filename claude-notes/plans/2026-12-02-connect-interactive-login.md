# Interactive login for `q2 publish posit-connect`

**Strand:** bd-uww8gfzs (follow-up to epic bd-5zl6k87e and PR #1451).
**Status:** design notes. **Blocked on product decisions** (see
§5): the goal is to match how other Posit products log in to Connect,
and those decisions are owned outside this repository.
**Context:** `claude-notes/plans/2026-12-01-publish-posit-connect.md`
(§4.3 credentials; this was phase P4 there).

## 1. Where things stand after #1451

`q2 publish posit-connect` takes credentials non-interactively, in this
order (`crates/quarto-publish/src/posit_connect/accounts.rs`):

1. `--server` + `--api-key` (`--token`), for this run only, never saved;
2. `CONNECT_SERVER` + `CONNECT_API_KEY`;
3. accounts saved by Quarto 1 in
   `<quarto data dir>/publish/accounts/connect/accounts.json`. q2 reads
   this file but never writes it.

When a publish has a target server (from `--server` or an existing
`_publish.yml` record), only a credential for that server is used.
Every key is checked with `GET /__api__/v1/user`, and viewer accounts
are refused.

There is no way to *obtain* or *save* a credential from q2, and no
account management. With no credentials, a publish fails with a message
naming the environment variables and flags.

## 2. What Connect offers clients

Read from `~/repos/github/posit-dev/connect`
(`src/connect/services/oauth_server/`) and confirmed against a dev
server's `/.well-known/oauth-authorization-server`, on 2026-12-01:

| Mechanism | Since | Notes |
|---|---|---|
| API key (`Authorization: Key …`) | always | Created by the user in the dashboard. This is what Quarto 1 prompts for. |
| OAuth 2.1 authorization code + PKCE (S256), with Dynamic Client Registration (`/oauth/v1/register`) | v2026.01.0 (#35211) | Loopback redirect URIs (`http://127.0.0.1:<port>/…`) are allowed. Client IDs are `mcp_<sha256(name, redirect URIs)>`, so registration is idempotent. Gated by `Server.OAuthClientsEnabled`, **default true**. |
| OAuth device authorization grant (`/oauth/v1/device/authorize`) | v2026.06.0 (#40019) | For machines without a browser. |
| Refresh tokens, revocation (`/oauth/v1/revoke`), RFC 8693 token exchange | with the above | |

**Token semantics** (`token.go`, `createAccessToken`):
- An OAuth access token is an **ephemeral API key for the user**, named
  `<AccessTokenKeyNamePrefix><client_id>`, with the user's role.
- It is returned as `Bearer`, and is valid wherever an API key is,
  including the publish API.
- Keys without a job are reaped after **1 hour**.
- Each refresh issues a **new refresh token** (rotation).

**No long-lived key from an OAuth login.** `POST /v1/users/:guid/keys`,
which creates API keys, is wrapped in `webSudoFactory`: it needs recent
password re-authentication. An OAuth-authenticated CLI therefore cannot
turn its login into a permanent API key. It has to keep and use the
refresh token.

Discovery is cheap: q2 can fetch
`GET <server>/.well-known/oauth-authorization-server`. If it is present,
check `grant_types_supported` and `device_authorization_endpoint`. If it
is absent, the server predates OAuth (or has it disabled), and only API
keys work.

## 3. Proposed design (pending §5)

### 3.1 Choosing a login method

1. If the server publishes OAuth metadata and a browser can be opened:
   - authorization code + PKCE;
   - register via DCR with a loopback redirect;
   - open the authorize URL;
   - receive the code on a one-shot `127.0.0.1` listener (random port,
     `state` checked);
   - exchange the code for tokens.
2. If OAuth is available but there is no browser (SSH, headless, or
   `--device`), and the server supports the device grant:
   - print the verification URL and user code;
   - poll the token endpoint.
3. Otherwise, or with `--api-key`, do Quarto 1's flow:
   - prompt for the server URL. Probe it: an unauthenticated
     `GET __api__/v1/user` answering 401 means it is a Connect.
   - prompt for the API key (hidden input);
   - validate with `GET user`, and refuse viewers.

### 3.2 Storing credentials

- **API keys go into Q1's `accounts.json`, in Q1's exact shape** (a JSON
  array of `{username, server, key}`, pretty-printed, mode 0600 on
  unix), deduplicated by (server, username). Quarto 1 and q2 then share
  logins.
  - *Do not copy Q1's `removeToken` bug.* At `rsconnect.ts:96`, its
    `&&` filter removes every account that matches the server *or* the
    username.
- **OAuth refresh tokens go into a separate q2 file**, for example
  `<data dir>/publish/accounts/connect/q2-oauth.json`, mode 0600,
  holding `{server, username, client_id, refresh_token}` per entry.
  - Quarto 1 cannot use them, and it rewrites `accounts.json` with only
    the fields it knows, so extra fields there would be lost.
  - Because tokens rotate, every publish that refreshes must persist the
    new token **atomically**: write a temp file, then rename it. Two
    concurrent publishes can race; the loser re-prompts rather than
    corrupting the file.
- **Alternative (§5, Q3):** the OS keychain (macOS Keychain, Windows
  Credential Manager, the Secret Service on Linux). It is more secure,
  but adds a dependency and is unavailable on headless Linux, so the
  file would remain the fallback there.

### 3.3 When q2 prompts

- **Only when prompting is allowed.** Under `--no-prompt` or `--json`
  there is never a prompt; the existing error explains how to supply
  credentials.
- **No credentials found** during an interactive publish: offer to log
  in, then continue the publish.
- **HTTP 401 mid-publish** (an expired or revoked credential): offer to
  log in again and retry, as Q1's `handleUnauthorized` does.
- **Several saved accounts match and nothing selects one:** ask the user
  to choose, instead of today's error.

### 3.4 Commands

```
q2 publish accounts                                   # list saved accounts (all providers)
q2 publish accounts login posit-connect --server URL [--browser | --device | --api-key]
q2 publish accounts logout posit-connect [--server URL] [--username U]   # also revokes OAuth tokens
```

`accounts` becomes a reserved name under `q2 publish`, next to the
provider subcommands (Q1 has `quarto publish accounts`).

### 3.5 Code layout

- **`PublishHost` gains prompt methods:** `prompt_text`,
  `prompt_secret`, `prompt_select` and `confirm`. They are implemented
  natively with `inquire`, which is already in the dependency tree, and
  refuse when prompting is off.
  - This keeps the host the only UI surface, as the 2026-05-03 plan
    requires.
- **The loopback redirect listener and browser launch** live in the
  native-only Connect provider, the same way gh-pages runs `git`
  directly. A future browser (WASM) host would implement login
  differently.
- **Credential resolution** (`accounts.rs`, today a pure function) gains
  an "OAuth session" origin. Using it means refreshing to get an access
  token, then `Authorization: Bearer`.

### 3.6 Testing

- **Unit tests:**
  - the `accounts.json` writer: round-trip with Q1's format,
    deduplication, mode 0600;
  - the refresh-token store: atomic rotation;
  - PKCE verifier/challenge generation;
  - `state` checking on the listener.
- **Flow tests against a fake Connect:** extend `posit_connect_flow.rs`'s
  `FakeConnect` with `/.well-known`, `register`, `authorize`, `token`
  and `device/*`. Cover:
  - first login, then publish;
  - refresh on the next publish;
  - a revoked refresh token, which re-prompts;
  - a server without OAuth, which falls back to an API key;
  - `--no-prompt`, which never prompts.
  - The "browser" is a test helper that sends the GET to the redirect.
- **Real Connect:** the dev Connect from the 2026-12-01 E2E. The consent
  page can be approved through the browser-automation tools or by a
  person, once per flow.

## 4. Things to check before building

- **Refresh-token lifetime and idle expiry** in `token.go` /
  `handleRefreshTokenGrant`. If refresh tokens expire after days, users
  will be asked to log in often, which bears on Q3 and Q4.
- **The consent screen.** What it shows for a DCR client (name, scopes),
  and whether `displayClientName` normalization affects a name like
  "Quarto 2".
- **Off by default?** Whether `OAuthClientsEnabled` is commonly turned
  off by admins (security-sensitive deployments). If so, the API-key
  path must stay first-class.
- **Connect Cloud.** Whether it offers the same endpoints; it is not
  covered here.

## 5. Open questions (owned outside this repository)

1. **Default login method.** OAuth (browser, then device) first, with API
   keys as the fallback? Or exact Quarto 1 parity (API keys only)? The
   recommendation is OAuth first, if it matches other Posit products
   (rsconnect, Positron's publisher, the Connect MCP clients).
2. **Client identity.** DCR, where each install registers itself (a
   `mcp_…` client ID, consent shows our chosen name), or a
   pre-registered first-party q2 client provided by Connect? This is a
   question for the Connect team.
3. **Credential storage.** A 0600 file, as Quarto 1 does for keys, or the
   OS keychain, falling back to a file where there is none?
4. **Session length.** How long a login should last before re-prompting.
   Depends on Connect's refresh-token policy (§4).
5. **Sharing with Quarto 1.** Should q2 write API keys into Q1's
   `accounts.json` so the tools share logins, or keep its own store? The
   proposal shares, since Q1's format is simple and stable.
