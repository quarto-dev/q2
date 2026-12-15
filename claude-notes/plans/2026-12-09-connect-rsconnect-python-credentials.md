# `q2 publish posit-connect`: read rsconnect-python's saved servers

**Strand:** bd-rsconnect-python-servers-a2zncyzk (related: bd-uww8gfzs, interactive login).
**Status:** superseded (verified 2026-12-15 against main 8a1eeafc2): implemented in #1555, then replaced by #1572, which removed the servers.json reader (rsconnect_python.rs) in favor of `posit connect token`; see `2026-12-10-connect-posit-cli.md`. All questions decided (§6).
**Context:** `claude-notes/plans/2026-12-01-publish-posit-connect.md` §4.3 (credentials);
`crates/quarto-publish/src/posit_connect/accounts.rs`.
**Source read:** `external-sources/rsconnect-python` at `7d06ebe8b` (2026-12-09),
mainly `rsconnect/metadata.py` (`config_dirname`, `ServerStore`, `ServerDataDict`).

## Goal

Many Connect users already ran `rsconnect add --server … --api-key … --name …`.
`q2 publish posit-connect` should find those saved servers too, with no extra
setup. It should read the same file in the same place rsconnect-python does.
q2 only reads that file and never writes it.

## 1. Where things stand

`resolve_credential` (`accounts.rs`) is a pure function over `CredentialSources`.
It tries these sources in order:

1. `--api-key` (+ `--server`, or the server of the `_publish.yml` record);
2. `CONNECT_SERVER` + `CONNECT_API_KEY`;
3. Quarto 1's `<quarto data dir>/publish/accounts/connect/accounts.json`, a JSON
   array of `{username, server, key}`.

When the publish has a target server (from `--server` or the URL of an existing
record), only a credential for that server is used. If several saved accounts
match, the publish fails and asks for `--server`.
`CredentialEnvironment::from_process()` (`posit_connect/mod.rs`) is the only part
that reads the environment or disk. Tests inject the paths.

Messages from publish are `PublishEvent`s. `NativeHost::emit`
(`quarto-publish/src/host.rs`) always writes them to stderr, as plain text or
NDJSON with `--json`. They have no severity and no code. `q2 publish` has no
`--quiet`, and it ignores the `diagnostics:` key (§3.6).

## 2. What rsconnect-python stores

### 2.1 Location (`metadata.config_dirname`)

| Platform (`sys.platform`) | Directory |
|---|---|
| `darwin` | `$HOME/Library/Application Support/rsconnect-python/` |
| `linux*` | `$XDG_CONFIG_HOME/rsconnect-python/` if set, else `$HOME/.rsconnect-python/` |
| `win32` | `%APPDATA%\rsconnect-python\` if set, else `$HOME\.rsconnect-python\` |
| anything else | `$HOME/.rsconnect-python/` |

The file is `servers.json` in that directory.

Some details to copy exactly:

- On Linux, an unset `XDG_CONFIG_HOME` gives **`~/.rsconnect-python`**, not
  `~/.config/rsconnect-python`. That is not what the XDG spec says, so we cannot
  use `dirs::config_dir()`. The same goes for macOS: `dirs::config_dir()` happens
  to return `~/Library/Application Support`, but we should not depend on that.
- The rule is "base dir == home → dot-directory". Python compares strings, so
  setting `XDG_CONFIG_HOME=$HOME` also gives `~/.rsconnect-python`. We copy that.
- `HOME` comes from the environment (on Windows too). Python falls back to a
  literal `"~"`. We fall back to `dirs::home_dir()` instead.
- rsconnect-python has no environment variable that moves the directory. q2 adds
  only an off switch (§3.5).
- rsconnect-python writes the file with mode 0600. We only read it.

### 2.2 Format (`ServerDataDict`)

The file is a JSON **object keyed by nickname**. Each entry repeats its key in
`name`:

```json
{
  "prod": {
    "name": "prod",
    "url": "https://connect.example.com",
    "api_key": "abc123",
    "insecure": false,
    "ca_cert": null,
    "default": true
  },
  "cloud": {
    "name": "cloud",
    "url": "https://api.connect.posit.cloud",
    "connect_cloud_account_name": "me",
    "connect_cloud_account_id": "…"
  }
}
```

One file holds several kinds of server. Python works out the kind from which keys
are present (`ServerStore.set`), checking in this order:

| Kind | Marker key(s) | q2 |
|---|---|---|
| Snowflake (SPCS) | `snowflake_connection_name` (may also carry `api_key`) | **skip** |
| Posit Connect Cloud | `connect_cloud_account_name` | **skip** (different API) |
| **Posit Connect, API key** | `api_key` (+ `insecure`, `ca_cert`) | **use** |
| Posit Connect, OAuth login | `oauth_client_id` (+ `oauth_*` tokens, usually in the system keyring keyed by server URL) | **skip** in v1 (§3.4) |
| shinyapps.io | `account_name` + `token` + `secret` | **skip** |

Other relevant fields:

- `url`: the server's base URL. rsconnect adds `/__api__` itself, so `url` should
  not end in it. It is usually stored without a trailing slash.
  `normalize_server` already handles both forms.
- `ca_cert`: the CA bundle's PEM **contents**, not a path.
- `default: true`: set on at most one entry (`rsconnect add --default`). Python
  uses it when neither `-n` nor `-s` is given. Otherwise it uses the only entry,
  if there is exactly one.
- There is no username. The nickname is the only label for an entry.

Python's own lookup (`ServerStore.resolve`) works like this:

- `-n nickname` → that entry, or an error;
- `-s url` → the first entry whose `url` matches;
- neither → the `default` entry, or the only entry.

## 3. Design

### 3.1 Path resolution (new module `posit_connect/rsconnect_python.rs`)

```rust
/// rsconnect-python's config dir, mirroring `metadata.config_dirname`.
pub fn config_dir_from(platform: Platform, env: &dyn Fn(&str) -> Option<String>,
                       home_fallback: Option<PathBuf>) -> Option<PathBuf>;
pub fn servers_path(config_dir: &Path) -> PathBuf; // config_dir/servers.json
```

`Platform` is `MacOs | Linux | Windows | Other`, chosen with `cfg!(target_os)` in
`from_process` and passed in, so every row of §2.1 can be unit-tested on any host.
Per `.claude/rules/cross-platform.md`, this needs no `#[cfg]` gating, and the
Windows branch's tests run everywhere.

### 3.2 Parsing

```rust
pub struct RsconnectServer { pub nickname: String, pub url: String, pub api_key: String,
                             pub insecure: bool, pub has_ca_cert: bool, pub default: bool }
pub struct RsconnectServers { pub servers: Vec<RsconnectServer>,
                              /// OAuth-login Connect entries (url, nickname): unusable, but
                              /// worth naming when nothing else matches (§3.4).
                              pub oauth_only: Vec<(String, String)> }
pub fn read_servers(path: &Path) -> Result<RsconnectServers, String>;
```

- Read the file as `serde_json::Map<String, Value>`, so unknown or future fields
  are ignored. Keep only API-key Connect entries: those with a non-empty
  `api_key`, no `snowflake_connection_name`, and no `connect_cloud_account_name`.
  Skip the other kinds without a message. OAuth entries are skipped too, but
  recorded in `oauth_only`.
- Sort by nickname so the order is deterministic (Python sorts by name in
  `get_all_servers`).
- A missing file means no servers.
- **Decided (Q2):** if the file can't be read, isn't valid JSON, or isn't an
  object, `read_servers` returns `Err`. The caller turns that into the warning
  **Q-29-2** (§3.6) and continues as if the file did not exist. A single entry
  with the wrong shape (for example, a non-string `api_key`) is skipped without
  failing the whole file.

### 3.3 Resolution

Add the rsconnect-python servers to `CredentialSources` and to the candidate pool
in step 3. The command-line and environment steps stay the same.

- `CredentialSources.saved` becomes a list of
  `SavedCredential { server, api_key, source: SavedSource, default, tls_overrides }`,
  where `SavedSource` is `Quarto1 { username }` or `RsconnectPython { nickname }`.
  `CredentialOrigin::Saved` carries the `SavedSource`. `AccountToken`'s name
  already comes from `GET user`, so it does not change.
- Remove duplicates by `(normalized server, api_key)`. If Q1 and rsconnect-python
  hold the same key for the same server, the publish should not fail as ambiguous.
  Keep the Quarto 1 entry, so no rsconnect-python info message is printed for a
  key Quarto 1 also has.
- Filter the pool with the existing `fits_target`. The record's content URL must
  start with the server, and `--server` must equal it.
- **Ties (decided, Q1 = (a)):** Q1 and rsconnect-python entries form one pool.
  - Exactly one candidate → use it.
  - Several candidates, one of them an rsconnect-python entry with
    `default: true` → use that entry. This applies whether the target came from
    `--server`, a record, or nowhere: when a server has several keys, the default
    one is the user's stated choice.
  - Otherwise, today's error, listing every candidate with its source, for
    example `ann on https://a/ (Quarto 1), prod on https://b/ (rsconnect-python)`.
- If there are no candidates and an OAuth-only rsconnect-python entry fits the
  target, the error says so (§3.4). Otherwise the no-credentials message gains
  "or save a server with `rsconnect add`".

### 3.4 Things we deliberately don't do in v1

- **OAuth entries** (`oauth_client_id`). Their tokens are one-hour ephemeral keys
  that need refresh, and they usually live in the OS keyring (service
  `rsconnect-python`). Supporting them belongs with interactive login
  (bd-uww8gfzs). When one would have matched and nothing else did, the error
  reads: "`<nickname>` (rsconnect-python) uses an OAuth login, which q2 can't use
  yet; pass --api-key or set CONNECT_API_KEY".
- **`insecure` / `ca_cert` (decided, Q3 = (a)).** q2's HTTP client (`ureq`, via
  `NativeHost::http`) has no option for either. When the chosen entry has
  `insecure: true` or a `ca_cert`, q2 uses the key anyway and prints the warning
  **Q-29-3**: "q2 ignores the `insecure`/`ca_cert` settings saved by
  rsconnect-python for `<nickname>`". If TLS then fails, the error explains
  itself.
- **Selecting by nickname** (an rsconnect-style `-n`). Skipped in v1 (decided,
  Q4).
- **Writing** `servers.json`, or touching the keyring.
- **rsconnect (R)** keeps its accounts in its own DCF files
  (`R_user_dir("rsconnect", "config")`). That would be a separate follow-up if
  wanted.

### 3.5 Off switch (decided, Q5)

**`QUARTO_NO_RSCONNECT_PYTHON`**: when it is set to any non-empty value, q2 does
not look for `servers.json` at all. The name follows `QUARTO_NO_NETWORK`.
`from_process()` leaves `rsconnect_servers_file` as `None`, so nothing is read and
no Q-29-x diagnostic can fire. This switch is for CI and for users who keep
rsconnect-python's servers apart on purpose. It is documented in the CLI help and
in the Connect section of the publishing guide.

### 3.6 Diagnostics: an info message when rsconnect-python credentials are used

**Answer to "does q2 have softer diagnostics than warnings?"** Yes, but not in
publish yet:

- `quarto_error_reporting::DiagnosticKind` has `Error | Warning | Info | Note`.
  The LSP maps `Info`/`Note` to Information/Hint, and render tallies only errors
  and warnings (`DiagnosticCounts`).
- The **`diagnostics:` key** (`quarto-core/src/diagnostic_policy.rs`,
  `DiagnosticPolicy::from_metadata` / `for_project`) turns off coded warnings and
  info messages by code, for example `diagnostics: { Q-2-49: off }`. It can't
  turn off errors. It works in `_quarto.yml`, `_metadata.yml`, and front matter,
  and is documented in `docs/guides/publishing/index.qmd` § "Suppressing
  diagnostics". Today only render and preview apply it.
- **Publish uses neither.** Its messages are uncoded `PublishEvent::Note`
  strings, printed unconditionally, and `q2 publish` has no `--quiet` flag. So
  the plumbing has to be added before "quiet it with the standard metadata or
  `--quiet`" can work.

**Proposed plumbing (small, and reusable by other providers):**

1. **Codes.** Add a new `publish` subsystem, `Q-29`, to
   `quarto-error-catalog/error_catalog.json`, with a docs page for each code:
   - **Q-29-1 (info):** "Using Posit Connect credentials saved by
     rsconnect-python (`<nickname>`, `<server>`)";
   - **Q-29-2 (warning):** "`<path>` could not be read as rsconnect-python's
     server list; ignoring it: `<reason>`";
   - **Q-29-3 (warning):** `insecure`/`ca_cert` ignored (§3.4).

2. **Event.** Add `PublishEvent::Diagnostic(DiagnosticMessage)`. Providers emit
   coded diagnostics through `host.emit` as usual. The human form is the usual
   one-line `kind [code]: message` rendering. In `--json` mode it is an NDJSON
   object with `kind` and `code`.
3. **Policy.** The CLI already reads the project's `_quarto.yml` for
   `publish.posit-connect` options. It builds `DiagnosticPolicy::for_project`
   from it and gives the policy to `NativeHost`, which drops diagnostics whose
   code is turned off.
4. **`--quiet` on `q2 publish`.** It suppresses progress events and
   `Info`/`Note` diagnostics. Warnings and errors still print, and the final
   outcome on stdout is unchanged (Q8).
5. **Where the info fires.** In `authorize_token`, once the credential is chosen
   and `GET user` has succeeded. That way a key that turns out to be invalid
   fails with the auth error only, not an info line followed by an error.

## 4. Work items

1. `rsconnect_python.rs`: `Platform`, `config_dir_from`, `servers_path`,
   `read_servers`, plus unit tests:
   - every platform row of §2.1, including `XDG_CONFIG_HOME == HOME` and unset
     `APPDATA`;
   - parsing a fixture that mixes Connect, Cloud, Snowflake, OAuth and shinyapps
     entries (only the Connect API-key entries survive, and the OAuth entries
     land in `oauth_only`);
   - unknown fields are ignored, and an entry with the wrong shape is skipped;
   - missing, empty and malformed files.
2. `accounts.rs`: `SavedCredential` / `SavedSource`, dedupe, the `default`
   tie-break, the OAuth-only error, the new messages. Update the existing tests
   and add new ones (Q1 vs rsconnect-python ambiguity, dedupe, default with and
   without a target, a record target under a path prefix).
3. Diagnostics plumbing (§3.6): catalog codes and docs pages,
   `PublishEvent::Diagnostic`, the policy filter in `NativeHost`, `--quiet`.
   Test the human and JSON renderings, and suppression by code.
4. `mod.rs`: the `CredentialEnvironment.rsconnect_servers_file` field,
   `from_process` (with `QUARTO_NO_RSCONNECT_PYTHON`), and in `authorize_token`
   reading both files and emitting Q-29-1/2/3.
5. Docs:
   - the CLI help (`crates/quarto/src/commands/publish.rs:40`) and the module doc
     in `accounts.rs`;
   - a Connect credentials paragraph in `docs/guides/publishing/` listing the
     sources in order, the off switch, and how to quiet Q-29-1;
   - the publishing guide's `diagnostics:` section, which today says it applies
     to "render and preview": add publish.
6. **Test isolation.** `crates/quarto/tests/integration/publish_connect_*` and
   `crates/quarto-publish/tests/integration/posit_connect_flow.rs` should set
   `QUARTO_NO_RSCONNECT_PYTHON=1` and a temp `QUARTO_DATA_DIR`, so a developer's
   real `servers.json` or `accounts.json` can't leak in. Add one integration test
   that points `HOME`/`XDG_CONFIG_HOME`/`APPDATA` at a temp dir holding a
   `servers.json` and checks that Q-29-1 appears and that
   `diagnostics: {Q-29-1: off}` and `--quiet` each hide it. Use the existing
   `posit_connect_flow` mock host if it can reach `authorize_token`.
7. Verify:
   - `cargo xtask verify --skip-hub-build` and `cargo fmt`;
   - Windows cross-clippy of `quarto-publish` and `quarto`
     (`--target x86_64-pc-windows-msvc`).
8. Manual check against a real Connect: run `rsconnect add`, then
   `q2 publish posit-connect` with no environment variables. Q-29-1 should
   appear.

## 5. Risks

- **Silent credential pickup.** A machine with an old `servers.json` entry now
  publishes without being asked. Q-29-1 makes this visible, and it is on by
  default.
- **Format drift.** rsconnect-python is still adding target kinds. Choosing
  entries by marker keys (rather than by matching a fixed schema) and skipping
  entries per-entry keeps us tolerant. The fixture in §4.1 is copied from the
  source at `7d06ebe8b`.
- **Scope creep from the diagnostics plumbing.** §3.6 is the larger half of this
  change. If it grows, it can land first as its own sub-task, since it is useful
  to gh-pages's notes too.

## 6. Decisions

- **Q1 (ties):** (a). One pool, with rsconnect's `default` as the only
  tie-break.
- **Q2 (unparseable `servers.json`):** warn (Q-29-2) and skip.
- **Q3 (`insecure`/`ca_cert`):** (a). Use the key and warn (Q-29-3).
- **Q4 (nickname selection):** not in v1.
- **Q5 (off switch):** the environment variable `QUARTO_NO_RSCONNECT_PYTHON`.
- **Q6 (code family):** a new `Q-29` "publish" subsystem.
- **Q7 (where publish reads `diagnostics:`):** `_quarto.yml` only.
- **Q8 (`--quiet`):** hide progress and Info/Note, keep warnings and errors.
  Finer levels of quietness are expected later; not in scope here.

## 8. Implementation notes (2026-12-09)

- Code: `posit_connect/rsconnect_python.rs` (paths, parsing, off switch),
  `posit_connect/accounts.rs` (`SavedCredential`/`SavedSource`, one pool,
  dedupe, default tie-break, OAuth-only error), `diagnostics.rs` (Q-29-1..3),
  `PublishEvent::Diagnostic` + `hidden_by_quiet` (`types.rs`), and the
  `NativeHost` filters `with_quiet` / `with_diagnostic_policy` (`host.rs`).
  The CLI adds `--quiet` to every provider and builds the policy with
  `DiagnosticPolicy::for_project`.
- **Deviation from §3.6:** `--quiet` hides free-form `PublishEvent::Note`s too.
  The two notes that report failures ("Could not open a browser" in
  `execute.rs`, gh-pages "Deploy poll failed") became uncoded warning
  diagnostics, so `--quiet` still shows them.
- Integration coverage is at the library level: `posit_connect_flow.rs` runs
  the full flow against its in-memory fake Connect with a `servers.json`
  (Q-29-1, Q-29-2, Q-29-3, and "environment wins, no info"). There's no
  CLI-level test against a mock server. The CLI was checked by hand with a
  temp `HOME` (valid, broken and disabled `servers.json`).
- The Windows cross-clippy can't run from macOS for these crates (C build
  scripts: `ring`, `tree-sitter`, `wasmtime`). The new code uses no
  platform-specific APIs, and the Windows path rules are unit-tested on every
  host via the injected `Platform`.

