---
title: "`q2 publish posit-connect`: use the posit CLI's servers and logins"
date: 2026-12-10
description: "Publishes with OAuth logins saved by the posit CLI, through `posit connect token`, and points messages and docs at `posit connect` instead of `rsconnect`."
status: done
---

**GitHub issue:** quarto-dev/q2#1570 (follow-up to #1555).
**Builds on:** `claude-notes/plans/2026-12-09-connect-rsconnect-python-credentials.md`.

## Overview

The [posit CLI](https://github.com/posit-dev/posit-cli) wraps rsconnect-python.
`posit connect add`, `posit connect login` and `rsconnect add` all write the same
`servers.json`, so #1555's reader still finds them. Two things change:

1. **OAuth logins become usable.** #1555 skipped `servers.json` entries that
   hold an OAuth login and no API key. `posit connect token --name <nickname>`
   prints an access token for such an entry. Connect takes it as
   `Authorization: Bearer <token>`. `q2 hub --connect` (#1494) already gets its
   tokens this way.
2. **User-facing text names the posit CLI.** Commands in messages and docs
   change from `rsconnect …` to `posit connect …`. rsconnect-python is still
   mentioned as the same store.

## Checklist

- [x] Tests first
  - [x] `rsconnect_python`: an OAuth entry carries its `default`, `insecure`
        and `ca_cert` the same way an API-key entry does.
  - [x] `accounts`: an OAuth login enters the candidate pool and wins as the
        default; the "no credentials" error names `posit connect login`.
  - [x] Flow: publishing with an OAuth login sends `Bearer <token>`, emits
        Q-29-1, and never sends a `Key` header.
  - [x] Flow: a token the server refuses (401) is refreshed once
        (`--refresh`) and the publish goes on.
  - [x] Flow: "login required" (exit 4) fails with a `posit connect login`
        hint, and so does a missing posit CLI.
- [x] Implementation
  - [x] `ServerAuth::{ApiKey, OauthLogin}` on each parsed server and
        `Secret::{ApiKey, PositLogin}` on each credential, in place of
        `oauth_only`.
  - [x] `ConnectAuth` (`Key …` / `Bearer …`); `ConnectClient` takes it, and
        so does the prepared state.
  - [x] `PositTokenSource` trait in `CredentialEnvironment`; the native
        version runs `posit connect token --name <nickname> [--refresh]` with
        a timeout.
  - [x] Rename `QUARTO_NO_RSCONNECT_PYTHON` to `QUARTO_NO_POSIT_CLI`. #1555
        is unreleased (merged after v2.0.51), so there is no alias. The
        variable also stops q2 from running `posit`.
- [x] Text: diagnostics, catalog titles, Q-29-* pages, the publishing guide,
      `q2 publish --help`.
- [x] End-to-end: `q2 publish posit-connect --dry-run` with a real OAuth login.

## Decisions

- **`--name`, not `--server`.** q2 already knows the nickname from
  `servers.json`, and `--name` avoids the trailing-slash ambiguity that
  `q2 hub`'s `posit_token_source` has to try both ways.
- **Refresh only at `whoami`.** The token is checked first thing. A publish
  that outlives a fresh token is unlikely and is not handled.
- **No shelling out to `posit connect api`.** q2 has its own typed client,
  which goes through `PublishHost` for tests.
- **Hub consolidation is a follow-up.** `q2 hub`'s `CommandTokenSource`
  (async, tied to `TransportError`) and this synchronous runner share only
  the `posit connect token` contract (exit 4 = sign in again, `--refresh`).
  Moving that contract into one place is listed under Follow-ups.

## Verification

Tests: `cargo nextest run -p quarto-publish -p quarto-error-catalog` (238
pass) and `cargo nextest run -p quarto -E 'test(publish)'` (12 pass); clippy
with `-D warnings` is clean for the three crates. A Windows cross-check is not
possible from macOS (`ring`'s build script), but the new code uses no
platform-specific API. `Command::new("posit")` finds `posit.exe` on Windows.

End to end, with `target/debug/q2` in a two-file website, against real servers
saved by `posit connect login` (inspected by hand):

`q2 publish posit-connect --dry-run --no-prompt` picked the default OAuth
login, then printed the dry-run plan:

```text
Info [Q-29-1]: Using Posit Connect credentials saved by the posit CLI
Publishing to https://dogfood.team.pct.posit.it/ with the OAuth login the posit CLI saved as `dogfood.team.pct.posit.it`.
```

With `--server https://connect.posit.it`, whose stored login had expired:

```text
Error: authorization failed for posit-connect: you are not signed in to https://connect.posit.it (posit CLI login `connect.posit.it`): run `posit connect login --server https://connect.posit.it` (https://connect.posit.it rejected the stored OAuth credentials. Run 'posit connect login' to log in.)
```

With `QUARTO_NO_POSIT_CLI=1`:

```text
Error: authorization failed for posit-connect: no Posit Connect credentials found. Sign in with `posit connect login --server <url>`, set CONNECT_SERVER and CONNECT_API_KEY, or pass --server and --api-key
```

## Follow-ups

- Share the `posit connect token` contract between `quarto-hub` and
  `quarto-publish`.
