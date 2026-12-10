---
title: "`q2 publish posit-connect`: get credentials from the posit CLI"
date: 2026-12-10
description: "Publishes with the posit CLI's login through `posit connect token`, and stops reading rsconnect-python's `servers.json`, so q2 depends only on the CLI's interface, not its files."
status: done
---

**GitHub issue:** quarto-dev/q2#1570 (follow-up to #1555).
**Replaces:** the `servers.json` reader from
`claude-notes/plans/2026-12-09-connect-rsconnect-python-credentials.md`.
**Upstream request:** posit-dev/rsconnect-python#1013.

## Overview

The [posit CLI](https://github.com/posit-dev/posit-cli) wraps rsconnect-python.
#1555 read rsconnect-python's `servers.json` directly. That ties q2 to the
file's format and per-platform location, and it skipped OAuth logins. This
plan asks the CLI instead:

- `posit connect token --format json [--server URL] [--refresh]` prints
  `{"access_token", "token_type", "server"}`. With no `--server`, it uses the
  CLI's default server and reports which one it is. Exit status 4 means there
  is no login to use.
- Connect takes the token as `Authorization: Bearer <token>`. `q2 hub
  --connect` (#1494) gets its tokens the same way.

## Credential order

1. `--api-key` (+ `--server`, or the recorded content's server);
2. `CONNECT_SERVER` + `CONNECT_API_KEY`;
3. the posit CLI's login: for the target server when the publish has one
   (from `--server`, or the recorded content URL `{server}content/{guid}/`,
   which keeps a path prefix), else for the CLI's default server;
4. Quarto 1's `accounts.json`.

If `posit` is missing or has no login, step 3 passes silently. What the CLI
said goes into the final "no credentials" error. When the server refuses the
token (`GET user` returns 401 or 403), q2 asks once more with `--refresh`.
`QUARTO_NO_POSIT_CLI=1` skips step 3.

## Decisions

- **Ask the CLI, never read its files.** posit 0.3.0 has no machine-readable
  `list`, and `token` won't print saved API keys. Parsing `list`'s text would
  be a worse coupling than reading the file, and q2 doesn't need a listing:
  `token` already picks the server.
- **API keys saved with `posit connect add` / `rsconnect add` are not used.**
  Users pass them with `--api-key` or `CONNECT_API_KEY`. If
  posit-dev/rsconnect-python#1013 lands (`token` also prints saved API keys,
  with `token_type: Key`), step 3 covers them with no new coupling.
- **Q-29-2 and Q-29-3 are removed.** Both described reading `servers.json`
  ("unreadable", "TLS settings ignored"). #1555 added them after v2.0.51, so
  no release has them. Q-29-1 stays as the info that names the server.
- **`QUARTO_NO_RSCONNECT_PYTHON` became `QUARTO_NO_POSIT_CLI`**, with no
  alias, because it is unreleased too.
- **The posit login comes before Quarto 1's accounts.** It is the identity the
  user signed in with, and the CLI's default settles which server to use when
  there is no target. Saved accounts no longer form a pool with posit entries.
- **No `posit connect api`.** q2's typed client goes through `PublishHost`,
  which the tests rely on.
- **Refresh only at `whoami`.** A publish that outlives a fresh token is not
  handled.
- **Both spellings of `--server`.** posit 0.3.0 matches `--server` against the
  saved URL as an exact string: `https://c.example/` misses a login saved as
  `https://c.example`, and the other way round. q2 asks with the URL as given,
  then with the slash added or dropped (`posit_cli::with_each_spelling`), as
  `q2 hub`'s `posit_token_source` does. The refresh uses the `server` the CLI
  reported, which is its saved spelling, so its first answer is the right one.

## Checklist

- [x] `posit_cli`: run `posit connect token --format json`, parse it, map exit
      4 and a missing program; unit tests.
- [x] `accounts`: new order; `server_of` for recorded content URLs; tests
      with a fake CLI.
- [x] Provider: Bearer auth through `ConnectAuth`, one refresh, Q-29-1; flow
      tests against the fake Connect.
- [x] Remove `rsconnect_python.rs`, Q-29-2/3 (catalog, pages, sidebar), and
      the `dirs` dependency.
- [x] Docs: Q-29-1 page, publishing guide, `q2 publish --help`.
- [x] End to end against a real Connect.

## Verification

`cargo nextest run -p quarto-publish -p quarto-error-catalog` (222 pass) and
`cargo nextest run -p quarto -E 'test(publish)'` (12 pass); clippy with
`-D warnings` is clean for all three crates.

End to end with `target/debug/q2 publish posit-connect --dry-run --no-prompt`
in a two-file website, against real servers with logins saved by `posit
connect login` (output inspected by hand):

- **No flags:** used the CLI's default login. Output:
  `Publishing to https://dogfood.team.pct.posit.it/ with the login the posit
  CLI keeps for it.`, then the dry-run plan.
- **`--server https://dogfood.team.pct.posit.it`** (saved with a slash): the
  same.
- **`--server https://connect.posit.it/`** (saved without a slash, stored
  token expired): q2 found the login, Connect refused the token, and the
  refresh failed. Output: `https://connect.posit.it refused the posit CLI's
  access token, and it could not get a new one (https://connect.posit.it
  rejected the stored OAuth credentials. …); run posit connect login --server
  https://connect.posit.it`.
- **`--server https://nowhere.example`:** the "no credentials" error, quoting
  `posit connect token`'s "No saved credentials for …".
- **`QUARTO_NO_POSIT_CLI=1`, and `posit` not on `PATH`:** the "no
  credentials" error, which names `posit connect login --server <url>`.

Not checked: Windows. The cross-check can't run from macOS because of
`ring`, but the new code uses no platform-specific API.

## Follow-ups

- When posit-dev/rsconnect-python#1013 lands, accept `token_type: Key`.
- Upstream: `--server` could ignore a trailing slash. Then q2 and `q2 hub`
  could drop the second spelling.
- `q2 hub`'s `posit_token_source` and `posit_cli` each run `posit connect
  token` and try both spellings. They could share one implementation of that
  contract.
