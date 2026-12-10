---
title: 'Address hub-client composition review findings'
date: 2026-12-10
description: 'Fixes session, selection, dialog, rendering, and accessibility findings from the hub-client componentization review.'
status: in-progress
braid:
  strand: bd-4v2pgycm
  priority: P1
---

## Overview

Address the requested follow-up to the componentization review without changing fullscreen exit behavior. Preserve the production component boundaries and public embedding contracts. Write each regression test before its fix and observe the expected failure first.

## Session and selection correctness

- [x] Add failing tests for project identity changes, replay navigation restoration, late controlled files, and path-scoped preview state.
- [x] Key the project session by project identity so selection and per-project state cannot cross project boundaries.
- [x] Restore replayed VFS content to the exact path overwritten by replay, independently of subsequent selection.
- [x] Keep controlled file targets pending until their files arrive.
- [x] Reset file-scoped preview output and status on file changes while retaining global WASM state.
- [x] Split slide state from other preview output to avoid feedback rerenders, with render-count coverage.

## File actions and workspace ownership

- [x] Add failing tests for unsupported binary selection and stale queued-dialog completion.
- [x] Prevent unsupported binary selection from clearing the current content mirror.
- [x] Make dialog dequeue request-specific and guard every pending close path, including asset upload.
- [x] Remove duplicate Workspace snapshot props and centralize complete connection-snapshot resets.
- [x] Narrow the public `ProjectDocument` props so provider-owned values cannot be supplied.

## UI and embedding polish

- [x] Add failing keyboard and semantics tests for modal focus/Escape, disabled sidebars, and inline failure announcements.
- [x] Establish modal initial focus and consume handled Escape events.
- [x] Make disabled project sidebars inert.
- [x] Add live-region semantics to asynchronous inline form errors.
- [x] Size dialogs against their containing backdrop and cover narrow embedded hosts.
- [x] Use instance-scoped drawer/main IDs without breaking the application skip link.
- [x] Fix placeholder sizing and use defined spacing tokens.

## Final review corrections

- [x] Restore `currentSlideIndex` on the public preview-output hook without reintroducing slide-driven renders in internal output consumers.
- [x] Key controlled sessions by Automerge document identity and restore replayed VFS content when a keyed session unmounts.
- [x] Cancel stale pending controlled selections when the route withdraws or rejects its target.
- [x] Restore focus to a nested dialog's invoker rather than the containing dialog.
- [x] Move the public `ProjectDocument` prop assertions into the typechecked source contract.

## Additional lifecycle review

- [x] Close replay sessions and playback timers on unmount.
- [x] Restore replayed VFS content before a controlled connection clears its live snapshot.
- [x] Exit replay before a late controlled selection can write historical content to a new path.
- [x] Reconcile controlled route withdrawal and file arrival atomically.
- [x] Preserve the original nested-dialog invoker across replacement dialogs.

## Replay document-state restoration

Monaco rejects `executeEdits()` while read-only, and the existing exit reconciliation ran before replay cleared that option. Exit and apply now synchronously restore current Automerge text to the model and VFS instead of relying on a later effect.

- [x] Add failing regression tests for latest-state restoration on exit, live edits during replay, and late editor registration.
- [x] Restore the actual latest document state before the editor or preview can render after replay.
- [x] Keep replay VFS content historical while live document updates arrive.
- [x] Reconcile an editor that mounts after replay content is already displayed.
- [x] Verify replay enter, scrub, exit, apply, navigation, and fullscreen editor/preview behavior.

## Verification

- [x] Run focused unit and integration tests, typecheck, embed-contract lint, and CSS lint.
- [x] Run hub-client unit and integration suites: 2,398 unit and 291 integration tests passed.
- [x] Run `build:all` and both Chromium scrub-earlier/exit browser cases; editor and preview showed current text in split and fullscreen modes.
- [x] Inspect the final diff for scope, public API compatibility, and unexpected generated changes.
- [x] Record verification limits: local `ensurepip` aborted in the PyPI packaging leg, so full verification was rerun with `--skip-pypi-tests`; TeX-specific tests also skip locally because `tectonic` and `context` are unavailable. No hub-client verification was skipped.
