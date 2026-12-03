---
title: 'GS-19a: Participation attributes in the Rust probe and the hub (R1)'
date: 2026-12-01
description: 'Excludes files with a filter, ident, or working-tree-encoding attribute from participation in the Rust probe and the hub (filter_attributes, TreeListing, Decision.tree_paths, SwitchInput.tree_paths), so Git LFS and similar files sync as ordinary files instead of being reseeded at every checkout, without unlisting a document whose file only gained such an attribute.'
status: done
depends-on: []
lane: B
epic: ../2026-11-30-git-epochs-simplification.md
id: "gs-19a"
files: ["crates/quarto-git-epochs/src/probe.rs", "crates/quarto-hub/tests/integration/git_epochs.rs", "crates/quarto-hub/src/git_epochs.rs"]
---

**Epic:** [simplification](../2026-11-30-git-epochs-simplification.md) · **Waits for:** nothing ·
**Branch:** `gs/19a-participation-rust`. **Split from the earlier GS-19** (decision AH): the gate triggers are
[GS-19b](gs-19b-gate-triggers-rust.md). **GS-19a and GS-19b run in parallel and both edit
`crates/quarto-git-epochs/src/probe.rs` and `controller.rs`** (this plan: `ls_tree`, the new `filter_attributes`,
`TreeListing`, and the `Decision` literal in `tick`; GS-19b: `CheapState`, `STATE_MARKERS`, `resolved()`, `observe`, and
every assignment of `seen_sig`, near `controller.rs` lines 190, 236, and 350). Whichever lands second rebases over the
other; the `tick` body near `controller.rs` lines 334 to 350 (this plan's `ls_tree_listing` call and `Decision` literal,
GS-19b's `seen_sig` assignment) is the likely conflict spot. Only the `CheapState` literal in
`tests/integration/controller.rs` near line 74 changes for GS-19b, so this plan edits no controller test.

## Goal

Blobs are read without filters (G4), so a file with a smudge filter never equals its blob: the hub seeds an unregistered
doc for it at every checkout (R1). `ident` (identifier expansion) and `working-tree-encoding` have the same effect.
The `eol` attribute needs no exclusion, because the comparisons already fold line endings
([contract, Participation](../../designs/git-epoch-registry-contract.md#participation)).

## Tests first

- Probe, in `crates/quarto-git-epochs/tests/integration/` (a new `participation.rs`, registered in `main.rs`): a temp
  repo with a fake filter configured in the repo (`filter.fake.clean` and `smudge` as small `sh` commands, so no LFS
  install is needed), an `ident` file, and a `working-tree-encoding` file. Assert that
  `SubprocessProbe::filter_attributes` marks them and that a plain file is not marked. Cover the contract's attribute
  rule with the four outputs `check-attr` can print: `unspecified` (a pattern that names no such attribute: not
  marked), `unset` (`-filter`: not marked), `set` (`ident`: marked), and a value (`filter=fake`,
  `working-tree-encoding=utf-16`: marked). Fails first because `filter_attributes` is a `todo!()` stub.
- Hub, in `crates/quarto-hub/tests/integration/git_epochs.rs`: a checkout across a version of a filtered file creates
  no seeded doc and no flip; the file syncs as an ordinary file.
- Hub, the removal trap: a commit adds `*.qmd filter=fake` to `.gitattributes`. Every file then drops out of the
  participating set, but none was removed from git, so the hub must not unlist any document. The second case (a file
  that gained the attribute and is later removed by git is still unlisted) cannot pass here: `last_tracked` is replaced
  wholesale with the participating-only map near line 835 of `git_epochs.rs`, so the removal is never seen. That test
  belongs to [GS-6a-1](gs-06a1-hub-decision-wiring.md), whose `HubAttachment` map keeps the entry.

## Checklist

- [x] Tests first, as above; see them fail.
- [x] `crates/quarto-git-epochs/src/probe.rs`, the attribute query, an inherent method of `SubprocessProbe` (the hub
  and the controller reach it through `ls_tree_listing`, not directly):

  ```rust
  /// One `git check-attr -z --stdin filter ident working-tree-encoding` call (reads .gitattributes, runs no
  /// filter, so G4's rule holds). Returns the paths for which any of the three attributes is set, meaning
  /// check-attr printed any value other than `unspecified` or `unset`.
  pub fn filter_attributes(&self, paths: &[String]) -> Result<BTreeSet<String>, ProbeError>
  ```

  It feeds the paths NUL-separated on stdin through the existing `self.ok(args, Some(input))` (`probe.rs`, near line
  250) and parses the NUL-separated `path, attribute, value` triples. GS-20a applies the same rule in TypeScript.
- [x] `probe.rs`, the listing: the participation filter is applied in one place. Add

  ```rust
  pub struct TreeListing { pub participating: Vec<TrackedFile>, pub all_paths: Vec<String> }
  // on ControllerProbe, with a default body so the controller tests' FakeProbe needs no change:
  fn ls_tree_listing(&self) -> Result<TreeListing, ProbeError> {
      let t = self.ls_tree()?;
      Ok(TreeListing { all_paths: t.iter().map(|f| f.path.clone()).collect(), participating: t })
  }
  ```

  `SubprocessProbe` overrides `ls_tree_listing`: the body of `ls_tree` today (near line 469; one `ls-tree -r -z HEAD`)
  moves into a private inherent helper, `SubprocessProbe::ls_tree_all`, and `ls_tree_listing` calls that helper (never
  `ls_tree`, so there is no recursion), then makes one `filter_attributes` call over every path: `all_paths` the
  unfiltered regular-file paths, `participating` the rest. The trait method `ls_tree` on `SubprocessProbe` becomes
  `self.ls_tree_listing().map(|l| l.participating)`, so every existing caller sees the filtered list without a change.
- [x] `controller.rs`: `Decision` (near line 58) gains `pub tree_paths: Vec<String>` (the unfiltered paths at the new
  HEAD), and `tick` fills it and `tracked` from one `self.probe.ls_tree_listing()` call in place of the
  `self.probe.ls_tree()` call near line 334; the only `Decision` literal is the one near line 338, and no test builds
  one.
- [x] Hub, `crates/quarto-hub/src/git_epochs.rs`: `startup` (near line 362) reads `self.probe.ls_tree_listing()`
  instead of `ls_tree()` and uses `participating`. `SwitchInput` (near line 1091) gains `tree_paths: BTreeSet<String>`
  (from `Decision.tree_paths`; the re-evaluation caller passes an empty set, because a `force` run computes no
  removals). The hub keeps **no** field of its own for the tree: the decision carries it.
- [x] The removal computation in `switch` (near lines 666 to 675) changes from "indexed files that were in `prev` and
  are not in `tracked`" to "indexed files that are not in `SwitchInput.tree_paths` (the unfiltered tree carried by the
  decision) and that were tracked before". Before [GS-6a-1](gs-06a1-hub-decision-wiring.md) the "tracked before" test is
  the existing `prev` map; GS-6a-1 turns it into "has an attachment" (until then a file that gained the attribute and is later removed by git is
  missed, because `prev` is participating-only; GS-6a-1 owns that test). A file that gained an excluding attribute is
  still in the tree, so it is not unlisted; a file git removed is not in the tree, so it is. (A file that carried the
  attribute from its first appearance has no previous record and is not unlisted when git removes it; it was never
  attached by a decision.)
- [x] Gate: `cargo clippy -p quarto-git-epochs -p quarto-hub --all-targets -- -D warnings` and
  `cargo nextest run -p quarto-git-epochs -p quarto-hub`, plus the Windows cross-check. The fake filter needs `sh`; on
  Windows it runs through Git for Windows, so flag it for GS-28.

## Out of scope

The gate triggers (GS-19b) and the TypeScript probe (GS-20a).

## Notes from the run

- Tests first: the probe tests and the hub removal test were written before the implementation. The hub removal
  test failed first (`a.qmd` unlisted, as the plan predicts). The probe tests failed to compile (no
  `filter_attributes`); the plan's `todo!()` stub did not exist in the tree, so the failure was a compile error.
- Decided: `filter_attributes` is an inherent method on `SubprocessProbe`, and `ls_tree_all` is private. The
  `working-tree-encoding` fixture is UTF-16 with a BOM, because git refuses `utf-16` without one.
- Decided: the "checkout across a filtered file" hub test waits 600 ms before `sync_all`, because the periodic pass
  skips a file written in the last 500 ms (G1).
- The hub test `a_checkout_across_a_filtered_file_creates_no_seeded_doc_and_no_flip` already passed once the probe
  filtered `ls_tree`, since startup and `tick` both read the filtered list; the removal test is the one the hub
  change (`SwitchInput.tree_paths`) turns green.
- Windows cross-check: `cargo clippy -p quarto-git-epochs --all-targets --target x86_64-pc-windows-msvc` is clean.
  `quarto-hub` cannot cross-check from macOS (aws-lc-sys C build); a Windows user should run
  `cargo clippy -p quarto-hub --all-targets -- -D warnings`. The fake-filter tests use `cat` as the clean and smudge
  command, which Git for Windows provides; flag for GS-28.
- No snapshot files changed.

## Clears

[GS-6a-1](gs-06a1-hub-decision-wiring.md) waits for this plan together with GS-2, GS-5, and GS-19b. GS-25a waits for it
together with GS-11, GS-19b, and GS-24.
