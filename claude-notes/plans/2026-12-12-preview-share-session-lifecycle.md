---
title: 'Preview share: session lifecycle and guest visibility'
date: 2026-12-12
description: 'Review of the p2p preview share path, with a plan to end guest sessions cleanly when the host leaves, fail fast after detected outages, show guests to the host, and open viewer guests on the right page.'
status: done
braid:
  strand: bd-mdlozz80
  priority: P1
---

## Overview

This is a review of `q2 preview --share` / `--join` (the `quarto-p2p` tunnel, `quarto-preview`'s share glue and join frontend, and the CLI join path), followed by a plan for the improvements the review supports.

The transport itself is in good shape: setup is sub-second, the tunnel is far faster than any link it will run over, and the join string is close to its minimum size. The gaps are in the session lifecycle. A guest is never told that the host left, every guest request hangs 30 s while the tunnel is down, the host cannot see who has joined, and a viewer guest opens on an arbitrary page.

## Review

### Method

Code read: `crates/quarto-p2p/src/`, `crates/quarto-preview/src/{share,join_frontend,asset_manifest}.rs`, the share wiring in `crates/quarto-preview/src/lib.rs`, `run_join` in `crates/quarto/src/commands/preview.rs`, the viewer SPA's `bootController.ts`, and iroh 1.7.0's `Router` and `Endpoint::close`.

Measured on 2026-12-12 with the debug `target/debug/q2` built from `main` at `22ef9e49a`, host and guest on one machine (direct path), three-file website fixture:

```sh
q2 preview <fixture> --share --no-browser --port 9461
q2 preview --join <ticket> --no-browser --port 9462
```

The output of both processes was captured with timestamps and inspected.

### What needs no work

| Area | Measurement | Verdict |
|---|---|---|
| Host start to join string | 0.36 s | Fine |
| `--join` to printed URL (dial, health, config, bind) | 0.12 s | Fine |
| Tunnel throughput | 44.6 MB in 0.58 s, about 77 MB/s (debug build, loopback) | Not the bottleneck; the Gate 0 relay path measured about 3.7 MB/s |
| Join string length | 203 characters, 121 bytes | Near minimum, see below |
| First-join payload, matching builds | UI served locally, a few KB tunneled | Fine |

The join string holds 64 irreducible bytes (endpoint id and token) and 56 bytes of addresses (one relay URL, two IPs). Dropping the direct addresses would save about 30 characters and break joins on a LAN with no relay, so it is not worth doing.

The per-request costs (a 32-byte token per stream, one loopback connect per stream on the host, `Connection: close` on the guest frontend) were not isolated by these end-to-end measurements. This plan leaves them unchanged rather than claiming a measured optimization win.

### Findings

**1. A guest is never told the host ended the session.** After the host's Ctrl-C the guest printed `connection lost — reconnecting…` 0.4 s later and then nothing; it keeps re-dialing with backoff until the guest presses Ctrl-C. The re-dial cannot succeed: each host run generates a fresh endpoint identity and token, so the old join string names an endpoint that will never exist again.

- Cause: `Router::shutdown` closes the endpoint with QUIC application code 0, and `supervise_connection` in `client.rs` treats every close except `ERROR_CODE_UNAUTHORIZED` as a transient loss.

**2. Every guest request hangs 30 s while the tunnel is down.** With the host gone, `GET /health` through the guest proxy returned an empty reply after 30.4 s, and again after 30.0 s.

- Cause: `open_stream` waits a full `STREAM_WAIT_TIMEOUT` (30 s) per request for a reconnect, however long the outage has already lasted.
- Effect: both UIs decide liveness from `/health` (`bootController.ts` needs three failed probes, `ephemeralServerWatchdog.ts` likewise polls it), so a guest's browser shows "Reconnecting…" for at least 90 s before it reports the server gone. The viewer then says "Restart `q2 preview`", which a guest cannot do.

**3. The host cannot see its guests.** The host terminal printed nothing between the share banner and its own Ctrl-C while a guest joined, made requests and was cut off.

- Cause: `TunnelProtocol::accept` logs `peer connected` at `info`, and the CLI's default filter is `quarto=warn`.
- Why it matters: the join string lets its holder re-run code on the host. The original plan's security model asked for each joining peer to be logged for auditability; at default verbosity that log is invisible.

**4. A viewer guest opens on an arbitrary page** (existing strand bd-61ouzwmb). The host printed `http://127.0.0.1:9461/?page=index.qmd`; the guest printed `http://127.0.0.1:9462/`, and per the strand the SPA then falls back to the first `.qmd` in the index. The URLs were observed in this run; the landing page was not re-checked in a browser.

## Design

### Phase 1: a clean end, and fast failure after a detected outage

Add a close code to the tunnel protocol and a matching terminal status:

- `quarto-p2p` gains `ERROR_CODE_SESSION_ENDED`. `TunnelProtocol` owns a synchronized registry of live connections and implements `ProtocolHandler::shutdown`, which iroh awaits before it closes the endpoint. Shutdown atomically marks the registry closing and closes every registered connection with that code. Registration checks the same flag under the same lock: a connection accepted during or after shutdown is registered already closed, or immediately closed, with `ERROR_CODE_SESSION_ENDED`. An RAII guard removes each connection when its accept task exits. This prevents an accept/shutdown race from leaking iroh's later code-0 close to a late connection.
- `TunnelStatus` gains `Ended`, terminal like `Rejected`. `supervise_connection` maps the new code to it and stops re-dialing. `open_stream` already returns `None` quickly for any terminal status.
- `run_join` prints that the host ended the shared session and exits 0.

This is additive on the wire, so the ALPN and ticket kind stay as they are. An old guest treats the new code as a transient loss, which is today's behavior; a new guest joined to an old host sees code 0 and keeps today's behavior too.

For an outage that is not a clean exit (host crash, sleep, network loss), bound the reconnect wait by the age of the **detected** outage instead of per request. The guarantee starts when the supervisor observes connection closure and enters `Reconnecting`, not when the host crashes or the network changes. Transport-loss detection latency and deadlines for an HTTP exchange already in flight are unchanged and are not covered by the new bound.

Record the outage instant on every transition to `Reconnecting`. The effective deadline for `open_stream_with_budget` is the earlier of the caller's deadline and the outage grace deadline (about 5 s after the outage instant), recomputed as status changes so a request already waiting also expires on time. Existing shorter CLI preflight budgets therefore remain shorter. A request that arrives 20 s into a detected outage fails on the next retry poll, while a reconnect inside the grace period can still carry requests through. A second outage gets a fresh outage instant.

The grace period is a field of `TunnelClientConfig` so hermetic tests can shorten it. Replace the derived `Default` with a manual implementation carrying the production grace period; a derived `Duration` would default to zero. Update exhaustive config literals for the new field.

Both viewer failure surfaces need guest wording with no restart advice: the initial-boot `ServerGoneError` and the steady-state "server gone" banner should say that the host's session is not reachable. The SPA is the same bytes for host and guest, so the guest CLI marks the role in the boot URL it already builds, as the SPA already takes `page`, `richText` and similar switches from the query string. Capture this cosmetic role once at SPA initialization, independently of the mutable URL, and preserve the marker during in-SPA navigation so reloads and copied URLs retain it. It must never drive permissions or other security decisions. An older SPA ignores the marker and keeps its current wording. If bd-0lc6tqyq (the tunnel-injected guest marker) lands first, take the cosmetic role from the per-request config instead and drop the URL marker.

The editor watchdog currently tears down and reloads without restart-advice wording, so no `hub-client` change or changelog entry is planned.

Test impact: `client_redials_after_connection_loss` uses `first_host.shutdown()` to simulate a lost connection. Once a graceful shutdown says goodbye, rework that test to drop `first_host` without calling `shutdown`; dropping the router handle aborts the endpoint without a graceful connection close.

### Phase 2: the host sees its guests

- Reuse Phase 1's synchronized connection registry for authorization and event state, keyed internally by the full `EndpointId`. Assign human-readable labels `Guest 1`, `Guest 2`, and so on in first-join order. Keep each label associated with its endpoint for the life of the host and never reuse labels, so an automatic reconnect or later rejoin by the same endpoint keeps its identity. A guest means a unique endpoint with at least one authorized live connection, not a stream or browser tab. The first authorized stream on a connection marks that connection authorized exactly once. When a peer's authorized connection count rises from zero, emit one joined event; when its last authorized connection closes, emit one left event. Multiple streams on one connection do not change the count, and reconnect overlap does not produce duplicate joins or premature left events.
- Update authorization and closure under the same lock and emit their events in that order. Authorization completing after connection closure produces neither event; a left event can never precede its joined event. Connections that present a wrong token or no token produce no event.
- `TunnelHostHandle` exposes a stream of joined and left events, each with the peer's per-session label and current unique-guest count. `ShareSession` owns a reporter task and its receiver; `share.rs` prints one line per event through an injectable sink, for example `● Guest 1 joined (1 connected)` and `○ Guest 1 left (0 connected)`. Endpoint ids stay out of the default output; verbose logs retain the short id for diagnostic correlation. Shutdown explicitly stops and drains the reporter after host shutdown so queued final output is not scheduling-dependent.
- A left event means the peer's last authorized QUIC connection closed, not that its browser tab closed. An abrupt departure becomes visible only after transport detection.

The share banner's contract (the join line stays intact as the last thing printed at share time) is unaffected: the first event can only follow a join, which means the string was already copied.

### Phase 3: viewer guests open on the host's page (bd-61ouzwmb)

The host advertises its initial page in `GET /api/preview/config` as `initialPage`, set from the project-relative page the CLI already resolved for the host's own boot URL. This reproduces the page selected at startup; it does not track the host's later navigation.

Add `initial_page: Option<String>` to `PreviewConfig` and stash it in `run_with_on_ready` using the existing handler-state pattern. `preview_config_handler` emits `initialPage` only when `current_ui() == PreviewUi::Viewer` and the value is nonempty. `PreviewConfigWire` parses it as an optional field and treats an empty value as absent. A valid `editorBoot` continues to select the editor URL unchanged, even if `initialPage` is also present; its existing `file` parameter already carries the editor's initial page.

For a viewer guest, preserve the current `SocketAddr` formatting of `http://{bound}/` so IPv6 addresses remain bracketed, and reuse `percent_encode_path` for the page value; do not pass `bound.ip().to_string()` through `build_boot_url`. Slashes remain literal, while spaces, `&`, `#`, `+`, non-ASCII and other reserved bytes are percent-encoded. Construct the query once from the optional page and Phase 1's guest-role marker, joining multiple parameters with `&` rather than appending independent `?` strings. A missing, empty or malformed config, failed preflight, or absent page omits `page` but does not remove the Phase 1 role marker.

No additional Phase 3 viewer SPA page-selection change is needed: `pickInitialPage` already decodes and validates `page`, and the local-assets frontend strips the query when serving `index.html`. The field is additive, so when either side predates Phase 3 the page falls back as today. A Phase 1 guest still includes its role marker in these fallback cases.

### Considered and not planned

- **Shorter join string and tunnel buffer tuning.** Measured above; no meaningful gain.
- **Guest-side keep-alive.** This review made no new keep-alive measurement. Gate 0's 12-minute idle-session check passed, which does not support adding work here.
- **Keeping the host identity across restarts so guests reconnect automatically.** The capability would outlive the process that granted it. The current model, where the join string dies with the host process, is the safer one.
- **User-configurable relay and DNS endpoints.** Gate 0 recommended this for n0 outages and restricted networks and no strand exists. It is a reliability feature and deserves its own strand, not a phase here.
- **Resolver-only guest endpoint.** The guest binds with the n0 preset and so publishes its own address record, which nothing reads. The cost is one small periodic request; worth a small separate strand for privacy, with no user-visible effect.
- **Per-peer permissions** (bd-0lc6tqyq, bd-7zygxe1e). Tracked separately as security work.

## Work checklist

Tests come first in every phase. Run each new regression test and record its expected failure before implementing the corresponding fix.

### Phase 0: tracking

- [x] Get this plan approved; set `status: approved`.
- [x] File a feature strand under the epic bd-yyoyvx91 for Phases 1 and 2 and add it to the front matter (bd-mdlozz80).
- [x] Add this plan to bd-61ouzwmb, link the two work items as related, and mark each `in_progress` while it is being worked.

### Phase 1: clean end and fast failure after detection

- [x] `quarto-p2p` `tunnel.rs`: a graceful host shutdown flips the client status to `Ended`, never passes through `Reconnecting`, and stays terminal.
- [x] `quarto-p2p` `tunnel.rs`: a connection registering during or after shutdown receives `ERROR_CODE_SESSION_ENDED`, not the endpoint's code-0 close.
- [x] `quarto-p2p` `tunnel.rs`: after `Ended`, `open_stream` returns `None` in well under a second.
- [x] `quarto-p2p` `tunnel.rs`: after an abrupt loss has been detected, a stream opened after a short test grace period fails promptly, and one opened inside it succeeds once the host returns.
- [x] `quarto-p2p` `client.rs`: a second outage resets the grace instant, an already-waiting stream expires at the grace deadline, and a caller budget shorter than the grace period remains authoritative.
- [x] Rework `client_redials_after_connection_loss` to drop the host handle without graceful shutdown and assert the abrupt path reaches `Reconnecting`, not `Ended`.
- [x] `quarto-preview` `join_frontend.rs` integration test: after the host says goodbye, a request to the frontend closes promptly.
- [x] CLI unit test: the status reporter maps `Ended` to a clean exit with the "host ended" message.
- [x] Viewer SPA tests: both the initial-boot error and steady-state banner use guest wording when the role marker is present and today's wording without it; navigation and reload preserve the guest role.
- [x] Implement the close code, synchronized connection registry with closing flag and RAII removal, and `ProtocolHandler::shutdown` in `host.rs`.
- [x] Implement `TunnelStatus::Ended`, the supervisor mapping and detected-outage grace deadline in `client.rs`; add the manual config default and update exhaustive `TunnelClientConfig` literals.
- [x] Update `run_join`: the `Ended` message and exit, and the cosmetic role marker on the guest boot URL.
- [x] Update the viewer SPA's initial-boot error, steady-state banner and navigation handling. The editor watchdog needs no wording change; `hub-client` is unchanged.
- [x] Update `q2 preview --join --help` if it describes disconnect behavior (it does not).

### Phase 2: guest visibility

- [x] `quarto-p2p` test: one joined event after the first authorized stream, one left event after the client shuts down, unique-endpoint counts correct with two guests, labels assigned in first-join order, and the same label retained when an endpoint rejoins.
- [x] `quarto-p2p` test: wrong-token and idle no-token connections produce no event.
- [x] `quarto-p2p` test: multiple authorized streams produce one join; authorization racing disconnect cannot invert or orphan events; overlapping connections for one endpoint do not double-count or emit a premature left.
- [x] `quarto-preview` `share.rs` integration test: the injected output sink receives the joined and left lines in order, including queued output drained during shutdown.
- [x] Implement the shared authorization/event state and event channel in `host.rs`, plus the owned, drained reporter task and printing in `share.rs`.

### Phase 3: viewer initial page (bd-61ouzwmb)

- [x] Config endpoint tests: `initialPage` is present in viewer mode when a nonempty page was resolved, and absent for no page and for editor mode even when a page was resolved.
- [x] CLI tests: `parse_preview_config` with present, missing, empty and malformed fields; valid `editorBoot` plus `initialPage` leaves the editor URL unchanged; a nested page keeps literal `/` while spaces, `&`, `#`, `+` and non-ASCII are percent-encoded; an IPv6 guest address remains bracketed; and page plus role marker produce one query string with `&` between parameters.
- [x] CLI fallback tests: missing page, empty or malformed config, and failed preflight omit `page` but retain the guest role marker.
- [x] Join frontend regression test: `/?page=…&role=guest` serves `index.html` without forwarding the query as a filesystem path.
- [x] Carry the initial page in `PreviewConfig`, stash it in `run_with_on_ready`, serve it from `preview_config_handler` according to `current_ui()`, parse and validate it in `PreviewConfigWire`, and use it in `run_join` without changing the `editorBoot` path. Update the existing `PreviewConfig` fixtures and literals for the new field.

### Verification

- [x] Scoped gates (local toolchain limitations recorded below):

  ```sh
  cargo nextest run -p quarto-p2p -p quarto-preview -p quarto
  cargo clippy -p quarto-p2p -p quarto-preview -p quarto --all-targets -- -D warnings
  cargo clippy -p quarto-p2p -p quarto-preview -p quarto --all-targets --target x86_64-pc-windows-msvc -- -D warnings
  npm test -w q2-preview-spa
  npm run test:integration -w q2-preview-spa
  ```

- [x] Rebuild the viewer embed and binary so the end-to-end run uses the new SPA: `cargo xtask build-q2-preview-spa`, then `cargo build --bin q2`.
- [x] `cargo xtask verify --skip-rust-tests --skip-pypi-tests`, since the SPA changes (scoped Rust tests ran separately; local limitations recorded below).
- [x] Real host and guest pair, as in the Method section. Record the invocations and the inspected output in this plan:
  - host Ctrl-C: the guest prints the "host ended" line and exits 0 within about a second;
  - host killed with `SIGKILL`: wait until the guest reports `Reconnecting`, then start the grace-period assertion. Once that detected-outage grace period has passed, `curl` to the guest's `/health` fails in under a second instead of 30 s, and the browser banner appears after its health strikes with guest wording. Record detection latency separately; no detection-time bound is claimed;
  - the host terminal shows the joined and left lines in order, with the guest leaving before the host is stopped so the left event is observable;
  - start a viewer host with `q2 preview <fixture>/posts/intro.qmd --share --no-browser --port 9461`, where `<fixture>` has `_quarto.yml` at its root and another `.qmd` sorts before `posts/intro.qmd` in the SPA fallback order. Inspect both the guest's printed URL and the actual browser document: the guest at port 9462 must carry `page=posts/intro.qmd` and the role marker in its single query string and display `posts/intro.qmd`, not the fallback page. This case fails without Phase 3; checking only the printed URL or an already-first page is not sufficient.
- [x] Set `status: done` and close the strands with the verification summary.

## Verification record

On 2026-12-14, after `cargo xtask build-q2-preview-spa` and `cargo build --bin q2`, the real pair was run against a website fixture containing `about.qmd` before `posts/intro.qmd` in fallback order:

```sh
target/debug/q2 preview <fixture>/posts/intro.qmd --share --no-browser --port 9461
target/debug/q2 preview --join <ticket> --no-browser --port 9462
```

The guest printed `http://127.0.0.1:9462/?page=posts/intro.qmd&role=guest`. Chromium was used to inspect the actual document, not just the printed URL: the title was `Intro Target (Quarto Preview)` and the iframe body contained `The guest must open this host-selected page.`, not the `about.qmd` fallback. After the first guest left, the host log contained, in order:

```text
● Guest 1 joined (1 connected)
○ Guest 1 left (0 connected)
```

For the abrupt-outage leg the host was killed with `SIGKILL`. The guest reported `Reconnecting` after 33.886 s (detection latency, which has no claimed bound). After the 5 s detected-outage grace, `curl` to the guest's `/health` failed with status 52 in 0.033 s. The browser banner was inspected and read `The host preview session is not reachable. This page will reconnect if it becomes available.`

For the graceful leg the host received `SIGINT`. The guest printed `○ the host ended the shared session — this join string is no longer active` and exited 0 in 1.005 s. The host also printed its joined and left lines in order.

Native Clippy, the complete `quarto-p2p` and `quarto-preview` suites, the `quarto` binary tests, the remaining 727 `quarto` integration tests, and the viewer SPA's 106 unit plus 99 integration tests passed. `cargo xtask verify --skip-rust-tests --skip-pypi-tests` also passed, including the full hub builds and tests.

The unfiltered local Rust run is limited by TeX Live 2025: the two `tex_matrix` PDF-standard cases and 24 `smoke_all` PDF-standard cases require the 2026 package set. A disposable 2025-repository sandbox fixed package installation but could not provide the required newer LaTeX internals. The Windows-target Clippy attempt stopped in `ring`'s C build because the local cross-toolchain has no Windows `assert.h`. The unskipped verifier's PyPI leg stopped because the local Python's `ensurepip` aborts. These are local toolchain limitations, not failures in the changed code.

## Post-review simplifications and timing fixes (bd-g9nphhnu)

The follow-up review found four low-risk simplifications and two timing issues. All were completed test-first where they fixed bugs:

- [x] Remove the duplicate connection registration in `TunnelProtocol::accept`, retaining `on_accepting` registration and the RAII guard.
- [x] Replace the client's async connection `RwLock` with a short-held synchronous mutex.
- [x] Collapse peer initialization to one `HashMap::entry` lookup while preserving label order.
- [x] Remove the redundant empty-page filter from the config handler and add empty-page endpoint coverage.
- [x] Bound only `conn.open_bi()` by the effective deadline, before any token bytes are written.
- [x] Recheck path-watch generation when the status write is serialized.

The stream-credit regression failed before the fix: the 101st open remained pending past its 50 ms budget and the test's 2 s guard. The deterministic path-update regression also failed before the fix, returning `current = true` after the simulated stale write. Both pass after the fixes, including successful stream opening after credit is released.

`cargo nextest run -p quarto-p2p -p quarto-preview` passed 465 tests with 1 skipped. Strict Clippy passed for both crates. `cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-12-preview-share-session-lifecycle.md` rendered this plan successfully.

After `cargo build --bin q2`, a real pair was run with the join string redacted:

```sh
target/debug/q2 preview /tmp/pa-502/ec5e27d7-9a94-4f7d-81dd-72ad35fbdda9/q2-share-e2e.o80Qba/index.qmd --share --no-browser --port 9461
target/debug/q2 preview --join <ticket> --no-browser --port 9462
```

The guest URL assertion included `page=index.qmd&role=guest`. The inspected output was:

```text
Guest health: HTTP 200
Guest exit: 0; host exit: 0
○ the host ended the shared session — this join string is no longer active
● Guest 1 joined (1 connected)
```
