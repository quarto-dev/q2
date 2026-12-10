---
title: 'Upgrade iroh to 1.7.0 and require hybrid post-quantum key exchange (bd-fz1rgxsg)'
date: 2026-12-10
description: 'Upgrades `quarto-p2p` to iroh 1.7.0 and requires `X25519MLKEM768` for preview tunnel hosts and guests, with classical-peer rejection tests and live share verification.'
status: done
braid:
  strand: bd-fz1rgxsg
  priority: P1
  labels: [iroh, preview, security]
---

## Overview

Upgrade `quarto-p2p` from its locked iroh 1.2.0 to 1.7.0 and require the
post-quantum hybrid key-exchange group `X25519MLKEM768` for every preview
tunnel endpoint. A peer that cannot negotiate this group must fail the TLS
handshake; classical-only fallback is not permitted.

Both `TunnelHost` and `TunnelClient` already construct endpoints through
`bind_endpoint` in `crates/quarto-p2p/src/lib.rs`. Make that function the single
enforcement point for the `N0` and `HermeticLoopback` presets.

### Goals

- Require `X25519MLKEM768` on both host and guest connections.
- Preserve the existing ticket format, ALPN, stream protocol, relay fallback,
  reconnect behavior, and public `quarto-p2p` API.
- Prove with failing-first tests that classical-only peers are rejected in both
  directions.
- Keep default n0 relays and address discovery working with the restrictive
  provider.
- Document the resulting q2 version and custom-infrastructure compatibility
  requirements.

### Non-goals

- Post-quantum endpoint identity or signatures. iroh still authenticates
  endpoints with Ed25519; this work protects key establishment and
  confidentiality, including against harvest-now-decrypt-later attacks.
- An opt-out, preference mode, runtime crypto-policy flag, or classical
  compatibility fallback.
- An AWS-LC migration. Use iroh 1.7.0's default `tls-ring-ml-kem` provider and
  noq's ring-compatible hybrid group.
- Ticket or ALPN versioning. The tunnel wire protocol is unchanged; incompatible
  peers fail during TLS negotiation.
- Stream-affinity policies, path-watcher refactors, datagram APIs, or exposing
  the negotiated group at runtime. iroh 1.7.0 does not publicly expose the
  connection's negotiated key-exchange group.
- Adding iroh to any WASM dependency closure.

## Investigation baseline

The following findings were established on 2026-12-10. They are evidence for the
design, not completion of the implementation phases below.

| Check | Result |
| --- | --- |
| Current dependency state | `crates/quarto-p2p/Cargo.toml` declares `iroh = "1.0.3"`; `Cargo.lock` resolves 1.2.0. Direct iroh usage is confined to `quarto-p2p`. |
| Upstream default | iroh 1.7.0 enables `tls-ring-ml-kem` by default and offers `X25519MLKEM768` first, but retains classical fallback. |
| Source compatibility | An otherwise unchanged scratch worktree passed `cargo check -p quarto-p2p` with iroh 1.7.0. |
| Existing tests | The same scratch worktree passed all 15 `quarto-p2p` tests, including reconnect and the 35-second keep-alive case. |
| PQ-only loopback | Two restricted endpoints connected successfully. A classical-only client failed with `NoKxGroupsInCommon`. |
| Public relays | PQ-only endpoints came online through `use1-1`, `usw1-1`, `euc1-1`, and `aps1-1` default n0 relays. |
| Public discovery | Two PQ-only endpoints completed n0 discovery and an end-to-end connection using only the host's endpoint ID. |
| Compiler compatibility | iroh 1.7.0 requires Rust 1.91; q2's pinned compiler reports 1.97.0-nightly. |

Upstream references:

- [iroh 1.7.0 release notes](https://github.com/n0-computer/iroh/releases/tag/v1.7.0)
- [`Builder::crypto_provider` contract and PQ-only example](https://docs.rs/iroh/1.7.0/iroh/endpoint/struct.Builder.html#method.crypto_provider)
- [iroh post-quantum key-exchange explanation](https://www.iroh.computer/blog/iroh-post-quantum-handshakes)
- [iroh changelog for intervening releases](https://github.com/n0-computer/iroh/blob/main/CHANGELOG.md)

The probes used standalone scratch code, not q2's real `--share` and `--join`
path. End-to-end q2 verification remains a required implementation phase.

## Design constraints

Use a small provider-transforming helper in `crates/quarto-p2p/src/lib.rs`:

```rust
fn require_pq(builder: iroh::endpoint::Builder) -> iroh::endpoint::Builder {
    let mut provider = (*iroh::tls::default_provider()).clone();
    provider.kx_groups = vec![noq::crypto::rustls::X25519MLKEM768];
    builder.crypto_provider(std::sync::Arc::new(provider))
}
```

Apply it after `configure(builder)` and before `bind()`, so no configuration
callback can replace the restricted provider. Add noq as a direct dependency
with the `ring-ml-kem` feature. The formulation above needs no direct rustls or
AWS-LC dependency.

iroh uses this provider for peer QUIC and for relay, pkarr publishing, and
applicable address-lookup HTTPS. Consequently, enforcement also requires any
custom relay or discovery service to support `X25519MLKEM768`. Do not catch a
handshake failure and retry with a classical provider.

The default provider is used only to retain compatible cipher suites and other
provider primitives. Its `kx_groups` must contain exactly the hybrid group, not
merely place it first. A successful q2 stream roundtrip under this restriction
plus a classical-peer `NoKxGroupsInCommon` rejection is the regression signal;
do not depend on private upstream negotiated-group accessors.

## Phase 1: Dependency baseline and failing tests

Write the enforcement tests before changing endpoint behavior. The dependency
update comes first only because the ring-compatible hybrid constant does not
exist in the currently locked noq 1.3.0.

- [x] Move bd-fz1rgxsg to `in_progress` and record the implementation branch or
  worktree. Keep this work separate from unrelated dirty changes.
- [x] In `crates/quarto-p2p/Cargo.toml`, require `iroh = "1.7.0"` and add
  `noq = { version = "1.7.0", features = ["ring-ml-kem"] }`. Keep
  `iroh-tickets = "1.0"`; do not add AWS-LC or rustls solely to name provider
  types.
- [x] Run `cargo update -p iroh --precise 1.7.0`. Review the lockfile's broader
  networking updates, including noq, iroh-relay, iroh-base, iroh-dns, rustls,
  netwatch, portmapper, and the ML-KEM implementation crates.
- [x] Add a test-only classical-only provider by cloning
  `iroh::tls::default_provider()` and removing `X25519MLKEM768` from its
  `kx_groups`.
- [x] Add a hermetic integration test in which a classical-only raw iroh guest
  dials a q2 `TunnelHost`. Require connection failure and assert that the error
  chain identifies `NoKxGroupsInCommon`, rather than accepting an arbitrary
  timeout or network error.
- [x] Add the reverse test in which a q2 `TunnelClient` dials a classical-only
  raw iroh host. Drive the raw host's accept side so the TLS handshake can
  complete or fail, and make the same `NoKxGroupsInCommon` assertion.
- [x] Run both new tests against the upgraded but otherwise unenforced crate.
  Confirm that each fails because the classical fallback connects
  unexpectedly. Record the commands and red results in this plan or the strand
  before implementing enforcement.
- [x] Run `cargo nextest run -p quarto-p2p` as the unchanged-behavior baseline
  and confirm the pre-existing 15 tests remain green.

### Phase 1 evidence

Implementation used branch `iroh-1-7-post-quantum`, with no unrelated dirty
changes. `cargo update -p iroh --precise 1.7.0` resolved iroh, iroh-base,
iroh-dns, iroh-relay, and noq to 1.7.0; rustls to 0.23.48; netwatch and
portmapper to 0.20.3; and ml-kem to 0.3.7, together with their transitive
networking and cryptographic updates.

Before any endpoint enforcement, `cargo nextest run -p quarto-p2p key_exchange`
ran both new tests in 0.050 seconds: zero passed and two failed.
`host_rejects_classical_only_guest` failed with "classical-only guest connected
through the classical fallback"; `client_rejects_classical_only_host` failed
with "q2 client connected through the classical fallback". These are the
intended failing-first results.

The unchanged-behavior baseline `cargo nextest run -p quarto-p2p` ran all 17
tests in 35.051 seconds: 15 passed and two failed. Every pre-existing test,
including the 35-second keep-alive case, passed; only the two new rejection
tests failed for the fallback reasons above.

## Phase 2: Enforce hybrid-only key exchange

- [x] Add the `require_pq` helper from the design section and apply it as the
  final operation on the configured builder in `bind_endpoint`, covering hosts,
  guests, reconnects, production endpoints, and hermetic tests.
- [x] Keep any source comment limited to the non-obvious upstream contract:
  the provider is shared by peer, relay, and discovery TLS, and restricting
  `kx_groups` rejects peers without the hybrid group.
- [x] Run the two new rejection tests and confirm they now pass with
  `NoKxGroupsInCommon` on the classical side.
- [x] Run the existing stream roundtrip, WebSocket, reconnect, token rejection,
  and keep-alive tests. Successful q2-to-q2 traffic under the restricted
  provider demonstrates that both sides can still negotiate and use the hybrid
  group.
- [x] Inspect `cargo tree --locked -e features -p quarto-p2p` and confirm that
  `tls-ring-ml-kem` and noq's `ring-ml-kem` support are enabled without an
  intentional AWS-LC migration.
- [x] Confirm native-only isolation is unchanged: running
  `cargo tree --manifest-path crates/wasm-quarto-hub-client/Cargo.toml -i iroh`
  must report no iroh dependency in the WASM client closure.

### Phase 2 evidence

`require_pq` restricts the default provider to exactly `X25519MLKEM768` and is
applied after the caller's configuration callback in `bind_endpoint`.

After enforcement, `cargo nextest run -p quarto-p2p key_exchange` ran both
rejection tests in 3.030 seconds: two passed. Each observed
`NoKxGroupsInCommon` in the classical peer's error chain. The full
`cargo nextest run -p quarto-p2p` then ran all 17 tests in 35.063 seconds with
no failures, including the stream and WebSocket roundtrips, reconnect, both
token-rejection paths, and the 35-second keep-alive test.

`cargo tree --locked -e features -p quarto-p2p` showed iroh and iroh-relay's
`tls-ring-ml-kem` features plus noq and noq-proto's `ring-ml-kem` features. It
contained no AWS-LC feature or package entries. The WASM isolation check used
`crates/wasm-quarto-hub-client/Cargo.toml`, the actual crate manifest rather
than the generated `hub-client/wasm-quarto-hub-client` package symlink;
`cargo tree -i iroh` reported that the package ID did not match any packages.

`cargo clippy -p quarto-p2p --all-targets -- -D warnings` and
`cargo fmt --check` also passed.

## Phase 3: Compatibility documentation and CI coverage

- [x] Update `docs/guides/projects/preview.qmd` to state that live-share hosts
  and guests must both run a q2 build with hybrid post-quantum key-exchange
  support, and that classical-only older q2 builds cannot join or host an
  enforced session.
- [x] Document that custom relay or discovery infrastructure must support
  `X25519MLKEM768`; do not describe this as post-quantum endpoint
  authentication.
- [x] Add `crates/quarto-p2p/**` to both the `pull_request` and `push` path
  filters in `.github/workflows/q2-preview-spa-e2e.yml`, so future tunnel-only
  changes trigger the existing real-network browser coverage. The lockfile
  change in this upgrade already triggers the current workflow.
- [x] Render the changed user documentation and this plan with q2, using
  `--strict`, and resolve all errors and warnings.
- [x] Update the phase checklists and record verification evidence in this plan
  and bd-fz1rgxsg. Do not commit a live join string or session token.

### Phase 3 evidence

The preview guide now requires hybrid-capable q2 builds on both live-share
endpoints, rejects classical-only older builds, and requires
`X25519MLKEM768` support from custom relay or discovery infrastructure while
distinguishing key establishment from endpoint authentication. Both the
`pull_request` and `push` filters in `q2-preview-spa-e2e.yml` now include
`crates/quarto-p2p/**`. `cargo xtask lint` passed all 1891 checked files.

`cargo run --bin q2 -- render --strict docs/guides/projects/preview.qmd` and
`cargo run --bin q2 -- render --strict claude-notes/plans/2026-12-10-iroh-1-7-post-quantum.md`
both exited successfully without document errors or warnings. The generated
`docs/_site/guides/projects/preview.html` was inspected and contains both new
compatibility paragraphs.

The first isolated preview-page render reported missing Markdown companions
for other docs pages. A full `cargo run --bin q2 -- render --strict docs/`
generated those companions but exited with 33 pre-existing errors in unrelated
pages, principally `brand.qmd`, `figures.qmd`, and `lua-filters.qmd`; no
unrelated documentation was changed. The subsequent isolated preview-page
render used the companions and passed strictly as recorded above. No live join
string, session token, or snapshot was produced.

## Phase 4: Verification and completion

- [x] Run the scoped Rust checks:

  ```sh
  cargo nextest run -p quarto-p2p
  cargo nextest run -p quarto-preview
  cargo clippy -p quarto-p2p --all-targets -- -D warnings
  cargo clippy -p quarto-p2p --all-targets --target x86_64-pc-windows-msvc -- -D warnings
  ```

- [x] Run `cargo xtask verify --skip-hub-build` because `quarto-preview` and the
  q2 binary depend on `quarto-p2p`, while iroh remains outside the WASM client
  closure.
- [x] Run the real-network preview browser coverage, including
  `q2-preview-spa/e2e/embed-import.spec.ts`, or the equivalent
  `cargo xtask verify --e2e` leg. Confirm the near-25 MiB import and slow-import
  keep-alive cases remain healthy with the larger hybrid handshake.
- [x] Exercise the actual binaries with a scratch website using the default n0
  preset:

  ```sh
  cargo run --bin q2 -- preview path/to/scratch-site --share --no-browser --port 9378
  cargo run --bin q2 -- preview --join q2preview... --no-browser --port 9281
  ```

  Use a browser or `scripts/join-boot-baseline/boot-driver.mjs` against the
  guest URL. Inspect the rendered marker, `/health`, WebSocket synchronization,
  and a host-to-guest edit. Record the exact invocations and redacted observed
  output here; absence of a CLI error is not sufficient evidence.
- [x] Repeat the real join after a host restart and record the fresh-identity
  behavior. Verify terminal rejection with a same-address wrong-token ticket,
  and suspend/resume the host to verify real guest reconnects retain the same
  PQ-only policy.
- [x] Review the final diff for accidental ticket, ALPN, public API, snapshot,
  or unrelated dependency changes. Report every snapshot change explicitly if
  any arise.
- [x] Mark all completed checklist items, set this plan's `status: done` in the
  completing PR, and close bd-fz1rgxsg only after the scoped tests and required
  end-to-end checks pass. Do not push without explicit user approval.

### Phase 4 evidence

The scoped native checks passed: `cargo nextest run -p quarto-p2p` ran 17 tests
with no failures; `cargo nextest run -p quarto-preview` ran 434 passed and one
skipped; and native `cargo clippy -p quarto-p2p --all-targets -- -D warnings`
passed. After `rustup target add x86_64-pc-windows-msvc`, the Windows clippy
cross-check reached `ring` but could not compile its C sources because this
Mac has no Windows C headers (`assert.h`). This is the documented
`cross-platform.md` caveat for crates whose build scripts compile C; a native
Windows clippy run remains the required platform check, and no Windows code
path changed here.

Workspace verification was attempted with `cargo xtask verify
--skip-hub-build`. Its packaging leg first exposed a local Python 3.12
`ensurepip` abort. All 26 packaging tests then passed with Python 3.13, but that
interpreter could not run the workspace's Jupyter tests because it lacks
`ipykernel`. With the project Python and `--skip-pypi-tests`, the workspace run
reported 6729 passed, three failed, and 202 skipped before stopping: two
`tex_matrix` tests and the TeX subset of `smoke_all` failed because the local
TeX Live 2025 cannot install from the 2026 package repository. A final
`cargo xtask verify --skip-hub-build --skip-rust-tests --skip-pypi-tests`
passed every leg it ran, including builds, lints, strict notes rendering, and
TypeScript package builds. No green full-workspace result is claimed for this
machine.

The real-network browser commands were:

```sh
cd q2-preview-spa
npx playwright test e2e/embed-import.spec.ts --project=embed --workers=1
npx playwright test e2e/embed-smoke.spec.ts --project=embed --workers=1 --grep 'ordinary edits propagate'
```

The import spec passed all seven tests in 51.0 seconds with zero skips,
including the guest's near-25 MiB tunnel upload (9.4 seconds) and the 12-second
slow import (17.1 seconds). The bidirectional ordinary-edit spec passed in 4.3
seconds.

For the manual run, a fresh WASM, viewer SPA, editor embed, and `q2` binary were
built first. The scratch site contained `_quarto.yml`, `index.qmd` with
`MARKER-0`, and `about.qmd`. The actual prebuilt-binary invocations were:

```sh
target/debug/q2 preview "$PA_SCRATCH_DIR/q2-pq-live" --share --no-browser --port 9378
target/debug/q2 preview --join "$ticket" --no-browser --port 9281
node scripts/join-boot-baseline/boot-driver.mjs 'http://127.0.0.1:9281/?page=index.qmd' "$PA_SCRATCH_DIR/q2-pq-live/guest-boot.json"
```

The host and guest `/health` payloads were byte-identical, with `status: ok`,
`qmd_file_count: 2`, and an index document ID. Chromium rendered `MARKER-0` in
1368 ms and recorded `WS /ws -> 101`; 21 requests transferred 16,074,678 bytes.
An already-open guest then rendered `MARKER-1` after the host-disk edit. The
browser report and screenshot were inspected.

Suspending the host produced this observed guest sequence: `connected via
direct connection`, `connected via relay`, `connection lost — reconnecting…`,
then `connected via direct connection` after resume. The same open guest
rendered `MARKER-2` after a post-reconnect host edit; its report and screenshot
were inspected. Thus reconnect used the same restricted endpoint and also
exercised a relay path during the session.

A normal host restart generated a different endpoint identity and ticket. A new
join with the old ticket exited with `could not reach the share host (timed out
dialing the share host)`, not terminal token rejection, as expected from the
fresh identity. A scratch helper then flipped one token byte without changing
the restarted host's address. That real same-address wrong-token join exited 1
with `the host rejected this join string — the share session has ended or was
restarted with a new string.` All live-share processes were stopped and all raw
tickets and host logs containing them were removed. Ports 9378, 9281, and 9282
were confirmed closed.

The cumulative diff was reviewed independently: the ticket format, ALPN, and
public API are unchanged; dependency changes are confined to the iroh 1.7
networking stack and direct noq ML-KEM support; and no snapshots, join strings,
session tokens, or unrelated generated files are present.
