---
title: 'GS-2: Rust pure core: decide, arrival_case, the line-ending comparison, relabel and repair rules'
date: 2026-12-01
description: Adds the per-file decision and its supporting pure functions (decide, plain_commits, arrival_case, disk_eq_synced, plan_relabel, plan_repair_attached, needs_reevaluation) to quarto-git-epochs beside the old classifier, tested against the GS-1 fixtures; builds no startup_inputs (decision BA).
status: done
depends-on: [gs-1]
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-2"
files: ["crates/quarto-git-epochs/Cargo.toml", "crates/quarto-hub/Cargo.toml", "crates/quarto-hub/src/sync_state.rs", "crates/quarto-git-epochs/tests/integration/scenarios.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** [GS-1](gs-01-fixtures.md) ·
**Branch:** `gs/2-rust-pure-core`.

## Goal

The pure functions of [the contract](../../designs/git-epoch-registry-contract.md) in `crates/quarto-git-epochs`, with
no I/O, taking and returning plain data. `classify` and the old `arrive` stay until GS-22, because the hub calls them
until GS-6a-3 and GS-7 move it off them.

**No startup function** (decision BA). The Rust crate has a `startup` module (`src/startup.rs`, `startup_decision`)
that nothing outside the crate calls (a search of `crates/` for `startup_decision` finds only the crate's own test),
and the hub runs no startup decision: it has no record, and its per-file `blobChanged` comes from the attachment map
that GS-6a-1 builds. This plan therefore adds no `startup_inputs`, and [GS-22](gs-22-rust-cleanup.md) deletes
`startup.rs` and its test. `startupInputs` exists only in TypeScript ([GS-3b](gs-03b-ts-pure-core.md)).

## Tests first

All in `crates/quarto-git-epochs/tests/integration/` (register each new file in `main.rs`, alphabetized). Each test
reads a fixture file from `ts-packages/quarto-git-epochs/fixtures/` through the existing
`support::read_fixture_json(rel)` (`tests/integration/support.rs`), which GS-1 filled:

| New test file | Reads | Fails first because |
|---|---|---|
| `decide.rs` | `decision-tables/decide.json` | `decide` is a `todo!()` stub |
| `plain_commits.rs` | `decision-tables/plain-commits.json` | the stub |
| `arrival_case.rs` | `decision-tables/arrival-cases.json` | the stub |
| `baseline.rs` | `decision-tables/baseline.json` | the stub |
| `registry_attach.rs` | `decision-tables/registry-attach.json` | the stubs |
| `decide_replay.rs` | `scenarios/*.json` | the stub (the replay of the last checklist item) |

Stub every new function with `todo!()` first, so the crate's single `integration` binary compiles and each test fails
by a panic or an assertion, not by a compile error. Run them and see them fail.

## Checklist

**Cut line.** Cut between the pure functions with their fixture tests (every item before the last one: `decide`,
`plain_commits`, `arrival_case`, `disk_eq_synced`, the registry additions) and the last item, the scenario replay
(`decide_replay.rs`). The replay is a new file plus a move of the git-driving loop into `support.rs` while the old
`scenarios.rs` keeps running through the old classifier, so stopping before it leaves the crate green. Land the first
part as one commit and the replay as a second commit on the branch.

- [x] `crates/quarto-git-epochs/Cargo.toml`: add `sha2 = "0.11"` and `hex = "0.4"` (the versions
  `crates/quarto-hub/Cargo.toml` uses, lines 91 and 100; the crate has neither, and `baseline.json` stores binary
  files as hex).
- [x] `src/decide.rs` (new; `pub mod decide;` in `lib.rs`), with serde renames to the fixtures' camelCase spelling.
  Role and row spelling come from `decide.json`; the names below are the Rust names:

  ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
  pub enum Role { #[serde(rename = "owner")] Owner, #[serde(rename = "clone")] ClonePeer }

  #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase", deny_unknown_fields)]
  pub struct DecideInput {
      pub peer: Peer,                 // crate::classify::Peer (Hub or Extension); moves in GS-22
      pub role: Role,
      pub policy: Option<Policy>,     // crate::arrival::Policy; hub only
      pub blob_changed: bool,
      pub plain_commits: bool,
      pub disk_eq_synced: bool,       // false when the file has no usable baseline
      pub disk_eq_blob: bool,
      pub jj: bool,
      #[serde(default)] pub stay_detached: bool,  // decision BN: a detached file with an unchanged blob; the hub always passes false
  }

  /// Serialized as the fixtures spell it: "1" to "6". A file that is not a candidate has no `Row` (`decide` returns
  /// `None`); the fixtures spell that "-", and the test maps `None` to it.
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
  pub enum Row {
      #[serde(rename = "1")] R1, #[serde(rename = "2")] R2, #[serde(rename = "3")] R3,
      #[serde(rename = "4")] R4, #[serde(rename = "5")] R5, #[serde(rename = "6")] R6,
  }   // Row::as_str() returns the same "1".."6" (the spelling of expect.rows)

  #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "kebab-case")]
  pub enum DecideAction { OrdinarySync, Relabel, Arrive, DetachNotice, CreateFlipSeeded, DetachAsk }

  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub struct DecideOutput {
      pub row: Row,
      pub action: DecideAction,
      pub event: Option<EventKind>,              // the per-row event of `decide.json` (GS-1's table); None where the row records none
      pub arrive_if_canonical_elsewhere: bool,   // row 4 only: true exactly when disk_eq_blob is true (decision N)
  }

  /// `None` when no row matches: the file is not a candidate (blob unchanged and disk equals the baseline).
  pub fn decide(input: &DecideInput) -> Option<DecideOutput>
  ```

  `DecideOutput` derives no serde traits: the test (`decide.rs`) reads the fixture's `expected` object into a private
  mirror (`{ row: String, action: Option<DecideAction>, event: Option<EventKind> }`, with `row` equal to `"-"` for a
  non-candidate) and compares the mirror with `decide`'s result mapped the same way (`None` to `"-"`). The test strips
  the keys that are not inputs (`id`, `expected`, and any other key GS-1's row shape names; read GS-1's file) from the
  row object, then deserializes the rest as `DecideInput`, whose `deny_unknown_fields` fails the test on a key the struct
  lacks. The attribute sits on the two input structs because only tests deserialize them; without it a fixture key the
  struct does not know would be ignored silently.

  `stay_detached: true` returns `None` before any row is tried (a detached file with an unchanged blob is not a
  candidate, decision BN). The hub has no detached state, so it passes `false` and its `decide.json` rows carry
  `stayDetached: false`; the field exists so the one fixture file drives both implementations. The caller, not
  `decide`, turns a detached file whose blob changed into "no usable baseline" (`disk_eq_synced: false`,
  `plain_commits: false`), so a relabel never applies to it.

  The first matching row wins, in the contract's order ([the table](../../designs/git-epoch-registry-contract.md#the-table)).
  Under colocated jj, `plain_commits` arrives false from the caller and rows 5 and 6 both take the row 6 action
  (`CreateFlipSeeded` for an owner, `DetachAsk` for a clone peer); the jj rows of `decide.json` pin the `row` field.
  A file with no baseline arrives with `blob_changed: true`, `disk_eq_synced: false`, and `plain_commits: false` (the
  caller's job; decisions H, U, and AK), so row 5 or 6 follows.
- [x] `src/decide.rs`: `pub fn plain_commits(reflog: Option<&[String]>) -> bool`: true when the span is non-empty and
  every subject starts with `commit:`, `commit (amend):`, or `commit (initial):`; false for `None` and for an empty
  span. Today the test is the private `is_plain_commit` in `src/classify.rs` (near line 40), which GS-22 deletes with
  the file, so this is a new function and does not call it. The hub (GS-6a-1) and the extension's twin pass it to
  `decide`.
- [x] `src/arrival.rs`: the decision-path arrival, read from `arrival-cases.json` (decision X). The old `arrive`,
  `ArrivalInput`, `ArrivalStep`, and `ArrivalAction` stay until GS-22; the new output reuses `ArrivalAction` for its
  action so the hub's existing `match` on the action keeps compiling (the test strips `id` and `expected` from a row
  and compares `expected` through a mirror, as `decide.rs` does):

  ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "lowercase")]
  pub enum ArrivalCaseKind { Create, Attach, Join }

  #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase", deny_unknown_fields)]
  pub struct ArrivalCaseInput {
      pub peer: Peer, pub role: Role, pub policy: Option<Policy>, pub kind: Kind,
      pub disk: String,                 // CRLF-normalized text, or the byte hash
      #[serde(default)] pub doc: Option<String>,   // the canonical document's content; absent when none is registered
      pub attached: Attached,
      #[serde(default)] pub canonical_unavailable: bool,
      #[serde(default)] pub live_under_other_path: bool,
      #[serde(default)] pub case_collision: bool,
  }

  pub struct ArrivalCaseOutput { pub case: ArrivalCaseKind, pub action: ArrivalAction, pub event: Option<EventKind> }

  pub fn arrival_case(input: &ArrivalCaseInput) -> ArrivalCaseOutput
  ```

  There is no `blob`, `retired_by_other`, or `jj` field: arrival never runs on a disk that differs from the blob, and
  it is unsupported under jj. A `ReadOnly` create leaves its document unregistered, so its row's `event` is none
  (the fixture says so). Take the field list from the rows of `arrival-cases.json`; if GS-1 wrote a key this struct
  lacks, the struct's `deny_unknown_fields` fails the test loudly.
- [x] `src/baseline.rs` (new): `pub fn disk_eq_synced(disk: &[u8], kind: Kind, checkpoint_hash: &str) -> bool`. For
  `Kind::Text` it hashes the text as read (`String::from_utf8_lossy`), with CRLF folded to LF, and with LF expanded to
  CRLF, each as `sha256:` plus the hex digest of the UTF-8 bytes, and compares each with the hub's raw checkpoint hash
  (`sha256_hash` in `crates/quarto-hub/src/sync_state.rs`, near line 139). For `Kind::Binary` it hashes the raw bytes
  (the document kind decides; no sniffing) and compares the bare hex digest after stripping an optional `sha256:`
  prefix from `checkpoint_hash`: the hub's binary checkpoints are bare hex (`compute_hash`,
  `crates/quarto-hub/src/resource.rs:58`) while `baseline.json` writes `sha256:<hex>`, and one function must accept
  both. There is no Rust `baselineKey`: that function is the extension's alone (decision T), because nothing compares
  the two peers' baselines.
- [x] `src/registry.rs`: three additions beside the old functions, which stay (`plan_move_forward` and `plan_repair`,
  near lines 134 and 177, until GS-22 and the hub callers move):

  ```rust
  pub struct RelabelPlan { pub ops: Vec<RegistryOp>, pub generation: Option<i64> }
  /// Decision AD. `generation` is the generation of the Put (None when old_blob == new_blob and nothing is planned).
  pub fn plan_relabel(v: &RegistryView, path: &str, old_blob: &str, new_blob: &str, doc: &str) -> RelabelPlan
  /// Decision P: nothing unless the key (path, attach_blob, doc) is gone AND attach_blob == current_blob.
  pub fn plan_repair_attached(v: &RegistryView, path: &str, attach_blob: &str, current_blob: &str,
                              doc: &str, generation: i64) -> Vec<RegistryOp>
  /// True only for `attached_doc` registered at (path, blob) that is not canonical there.
  pub fn needs_reevaluation(v: &RegistryView, path: &str, attached_doc: &str, blob: &str) -> bool
  ```

  `plan_relabel` carries decision AD: the new entry keeps the document's generation only when no **other**
  document is registered at `(path, new_blob)` (the relabeled document itself may already hold that key, and that does
  not count), otherwise `max + 1`; a document with no entry under the old blob (a row 6
  document) gets `max + 1`. `plan_move_forward` stays as a thin wrapper that returns `plan_relabel(..).ops`, so the
  hub's existing commit path picks the new rule up when this plan lands; [GS-22](gs-22-rust-cleanup.md) deletes the
  wrapper. The check that the wrapper keeps the old rows: after the change, run the crate's existing `registry.rs` and
  `golden.rs` integration tests unchanged. If an old row's expected generation differs under the new rule, stop and
  report it (the old fixtures are not edited until GS-24); do not bend the wrapper to match. **This plan owns the pure rule;**
  [GS-6b-1](gs-06b1-hub-relabel-rows.md) owns the hub effects (the attachment takes the generation `plan_relabel`
  reports). The relabel rows of `registry-attach.json` pin the three generation cases, plus the case where the relabeled
  document already holds the key at `new_blob` (it keeps its generation), and the attach entry's
  generation.
- [x] `src/vocabulary.rs`: GS-1 added `Discarded` and the constant `DISCARD_CHANGE_MESSAGE` (`"git:discarded"`);
  confirm both are there. This plan does not touch the file.
- [x] Last item, the heavy one: `tests/integration/decide_replay.rs`, a scenario replay that runs every scenario
  declaring no `peers` field through `decide` on a reflog-only simulated peer and checks each step's `expect.rows`
  (GS-1 added them to the 11 old scenarios). It reuses the git-driving loop of `scenarios.rs`'s `run_scenario` (move
  the shared part into `support.rs`) and keeps per file the blob at the last applied row, the last synced text, and
  the reflog span; `write` steps count as synced at once, as in the old runner. It has no hard-coded scenario count and
  skips every scenario that declares `peers` (GS-6a-1 and GS-13a add `peers` and `sync` steps to some of the existing
  scenarios, so a count written now goes stale, and this replay does not interpret those steps). The simulated
  trigger is "run `decide` after every git step", because the index trigger ([GS-19b](gs-19b-gate-triggers-rust.md))
  is outside this plan's closure and a `stash pop` leaves no reflog entry; the replay therefore checks the table, not
  the gate.
- [x] Gate: `cargo clippy -p quarto-git-epochs --all-targets -- -D warnings`, `cargo nextest run -p quarto-git-epochs`,
  and the Windows cross-check from `.claude/rules/cross-platform.md`.

## Out of scope

Calling any of it from the hub (GS-6a-1, GS-6a-2, GS-6b-1, and GS-6b-2). A Rust `startup_inputs` (decision BA;
GS-22 deletes `startup.rs`). Removing `classify` (GS-22).

## Notes from the run

- **End to end.** This plan adds pure functions that nothing in a binary calls yet (the hub wires them in GS-6a-1), so
  there is no user-visible path to run. Evidence: `cargo nextest run -p quarto-git-epochs` (104 passed) and
  `cargo nextest run -p quarto-hub` (548 passed, since `plan_move_forward` now applies the new generation rule); the
  output was inspected. Clippy is clean on the host and on `x86_64-pc-windows-msvc`; `cargo xtask lint` passes.
- **Decided (plan left open).**
  - `arrival_case` takes a `fork_syncs: Option<bool>` field, because `arrival-cases.json` carries `forkSyncs`
    (the plan's struct listing omitted it). Its `role` type is `decide::Role`.
  - A `ReadOnly` hub or extension that does not attach takes `CreateFromDiskUnregistered` with no event, also when no
    document is registered (the contract: it creates and leaves the document unregistered).
  - `plan_relabel` for a document with no old entry that already holds the new key (and no other document at it)
    plans nothing and reports that key's generation.
  - `needs_reevaluation` is true only when the attached document has an entry at `(path, blob)` and a different
    document is canonical there.
  - The replay drops the attachment of a file that left the tree, as the contract says; without that, a file that git
    removes and a later checkout re-adds read as "unchanged" instead of row 5.
- **Fixture fix (GS-1's file).** `registry-attach.json` rows `reevaluate-lost-tie` and `reevaluate-won-tie` had their
  generations inverted against the contract (the lowest generation is canonical, so `docA` at 0 beats `docB` at 3).
  This plan swapped the two generations in each row. GS-3b's TypeScript test reads the same rows.
- **Null `attachBlob`.** Row `repair-no-attach-blob` is a TypeScript-only state (an attachment with no key); the Rust
  test asserts that nothing is expected and does not call `plan_repair_attached`, whose `attach_blob` is a `&str`.
- Old `registry.rs` and `golden.rs` rows pass unchanged under the new relabel rule: no old row differs.
- Snapshots: none.

## Clears

[GS-6a-1](gs-06a1-hub-decision-wiring.md) can start once GS-5, GS-19a, and GS-19b are also done.
