---
title: 'Git epochs: pull request summary (draft)'
date: 2026-11-26
description: 'Draft pull request text for the git epochs epic: what changed per plan, snapshot changes, end-to-end evidence, Windows results, known gaps, the demos, and the pre-push recommendation.'
---

This draft is for Gordon. Nothing is pushed. The contributor orientation is
[the overview](../../designs/git-epochs-overview.md), and the epic is
[its plan](../2026-11-18-git-epochs-epic.md).

## Summary

Git-aware sync keeps a shared session correct when someone runs `git switch`, `git pull`,
`git rebase`, or `git reset` in a synced directory. The preview hub (`q2 preview --git track`)
and the VS Code extension now treat a git rewrite as a switch of versions, not as an author edit.
The extension can also join a project and publish a folder as a new one.

Users get a new docs page, "Sharing a git project" (`docs/guides/projects/sharing-git-projects.qmd`),
and a rewritten extension README. Both mark the feature experimental.

## What changed, by plan

| Plan | Change |
|---|---|
| GE-1 | The contract and the Gate 0 measurements |
| GE-2 | Rust crate `quarto-git-epochs`: classifier, arrival and startup rules, registry, git probe, gate controller |
| GE-3 | Hub integration: gate, registry, arrival, flips, unlist and relist |
| GE-4 | Hub surface: `--git track\|ignore`, the `/api/preview/git-status` route, the startup warning |
| GE-5 | TypeScript twin of GE-2, reading the same fixtures |
| GE-6 | The swap module, the notice texts, and the "moved" message |
| GE-7 | Browser clients, MCP, and the "paused for git" indicator |
| GE-8 | Extension foundation: ignore fixes, a vscode-free core, a headless peer |
| GE-9 | Extension mirror and editor-only modes |
| GE-10 | Extension clone mode: attach, arrival, detach, startup, rebind |
| GE-11 | The Join session command |
| GE-12 | Share this folder (origination) |
| GE-13, GE-14 | End-to-end tests: hub with browsers, and cross-client |
| GE-15 to GE-17, GE-16a | Windows runs and the defects they found |
| GE-18 | Docs, the design overview, this summary |
| GE-18a | A commit no longer deletes the registry entry of an unchanged file (found by the GE-18 review; Rust, TypeScript, shared fixture) |
| GE-19 | The demo and playground (`npm run demo -w quarto-hub-vscode`) |
| Simplification epic (GS-1 to GS-26) | One per-file decision replaces the batch classifier and the retire step; a reset, stash, or restore is a discard with a notice; the extension and the shared package gain the baseline, the discard notice, the revert flow, and the `quartoHub.git.autoRevertDiscardedBuffers` setting; docs follow |

## Snapshot files

No `.snap` file is added, modified, or removed relative to the merge base with `main`
(`git diff --name-status <merge-base> HEAD` lists none). Nothing surprising to review there.

## End-to-end evidence

The feature was verified through real binaries in earlier plans. Their transcripts are in these notes:

- **GE-4:** the hub surface, in [ge-04-hub-surface.md](ge-04-hub-surface.md), "Notes from the run".
- **GE-13:** the hub with browser guests, in [ge-13-hub-e2e.md](ge-13-hub-e2e.md), "Notes from the run".
- **GE-14:** the hub demo and the hub-less demo, in [ge-14-cross-client-e2e.md](ge-14-cross-client-e2e.md), "Notes from the run".
- **GE-17:** the Windows scenario `c1`, in [ge-17-windows-run-c.md](ge-17-windows-run-c.md), "End-to-end record".

## Windows

On one Windows 11 machine with the real `q2.exe`, `git.exe`, and Node, the epic's tests pass and the
`c1` scenario passes end to end with 4,005 tracked files. The runs found and fixed three defects:
backslash index keys, a transient `realpath` failure read as "outside the project", and an
unhandled rejection at mirror teardown. GitHub CI on `windows-latest` confirmed the hub-client,
extension, and `quarto-git-epochs` suites.

Windows does not prove: `jj` on Windows, other Git builds or Windows versions, antivirus or
OneDrive effects, long paths, a long soak, VS Code beyond the permanent subset, the cross-client
scenarios (`hub-demo.e2e.ts` fails on Windows; see the GE-17 notes), the public server, the iroh
tunnel across real networks, the `annotated-qmd` and later TypeScript steps (a CRLF failure GE-17
skipped), and `first-run.spec.ts:60`. After the final rebase, `c1` was not rerun on Windows.
The full statement is in [ge-17-windows-run-c.md](ge-17-windows-run-c.md).

## Known gaps

The docs list them for users in plain language. In short: the hub restart gap, a stale pointer
while the owner is offline, older extension builds overwriting a working tree on a flip, two tips
when two peers commit different parts of one document, `git stash pop` after a stash with a collaborator's edit
pending, a checkout that joins a live document, `jj edit` under colocated jj, nested repositories and
submodules, two sync agents on one directory, unknown retention on the public server, and deleted files left on
older mirror folders. The simplification epic removed two earlier gaps: `git restore` now discards with a notice,
and a reset or stash no longer splits peers. Editor-only mode now starts only in the hub's own folder, so a folder
joined that way by an earlier build must rejoin. The guide lists every gap a user can meet.

## Demos

- **Hub demo and playground:** `npm run demo -w quarto-hub-vscode` (needs R, rv, uv, and VS Code; it
  opens real windows). `npm run test:demo -w quarto-hub-vscode` runs the rot check.
- **Hub-less demo:** a VS Code window shares a folder to a sync server, `q2 preview --hub-url <server>
  --project <id> --ui editor --allow-edit` shows it in a browser, and a second window joins. See GE-14.

## Before you push

`feature/git-epochs` is 86 commits behind `origin/main` at the time of writing. Rebase it before the
push, then re-run the checks below.

Run these, which this plan recommends and did not run unprompted:

- `cargo nextest run --workspace` (about 3 minutes), or on the direct dependents of each touched crate:
  `cargo tree -i quarto-hub`, `cargo tree -i quarto-preview`, `cargo tree -i quarto`, and
  `cargo tree -i quarto-git-epochs`, then `cargo nextest run -p <crate>` for each.
- `cargo xtask verify` (the full form, because the WASM leg is affected), then
  `cargo xtask check-noop-rebuild`.

When you run the workspace tests, compare the pass and skip counts against a baseline you measure on
`main` at that time, and account for the difference.
