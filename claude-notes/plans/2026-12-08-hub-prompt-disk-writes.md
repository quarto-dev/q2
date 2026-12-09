---
title: "q2 hub: write edits from peers to disk promptly"
status: in-progress
---

## Overview

`q2 hub` in project mode writes edits that arrive from peers (a browser,
an upstream hub such as Connect) to the project directory only on the
periodic sync, every 30 seconds by default (`--sync-interval`). Edits made
on disk go the other way within half a second, through the file watcher.
So an edit typed in the browser takes up to 30 seconds to reach the file,
and with an upstream, a collaborator's edit takes as long to reach a local
editor or a coding agent.

The fix: watch the documents themselves. A task subscribes to the
`changes()` stream of the index document and of every file document, and
syncs a file to disk shortly after its document changes. The periodic
sync stays, as a fallback.

Found while trying `q2 hub --connect` against a real Connect (PR #1494);
independent of it.

## Checklist

### Phase 1: tests

- [x] Integration test: with the periodic sync off, an edit made through a
      connected client reaches the file on disk within a few seconds.
- [x] Integration test: a file a client adds to the index is created on
      disk within a few seconds, and later edits to it reach disk too.
- [x] Both fail before the fix.

### Phase 2: implementation

- [x] `crates/quarto-hub/src/disk_writer.rs`: subscribe to the index and
      file documents, debounce, then `sync_file` the changed paths; when
      the index's file set changes, refresh the subscriptions and
      `sync_all` (which creates new files).
- [x] Start it from `run_server_with` in project mode, stop it on
      shutdown.
- [x] Tests pass; clippy clean.

### Phase 3: verification

- [x] End to end with the binary: a `q2 hub` plus a client, edit on the
      client, time the write to disk (below).

## Design notes

- **Debounce.** A browser sends a change per keystroke or so. Writes wait
  for 200 ms without a change to the file, and at most 1 s from the first
  change, so a file being typed into is written about once a second.
- **Our own changes come back.** Syncing a file from disk into its
  document changes the document too, so its subscription fires; the
  following `sync_file` finds nothing to do. The file watcher sees our
  disk writes the same way. Neither loops.
- **The index changes for other reasons** (capture refs, in preview).
  Only a change to the set of files (`path → document id`) runs
  `sync_all`.
- **`on_file_changed` is not called** for these writes. The periodic sync
  never called it for edits from peers either; it exists for engine
  capture staleness in `q2 preview` and fires for changes made on disk.
  Calling it per browser keystroke batch would re-execute engines.
- The write itself is `sync_file`, unchanged: the same three-way merge
  with the last synced state, and the same `DiskWritePolicy`.

## Verification

The browser stand-in is a Node script using the client's automerge-repo
(`2.6.0-alpha.5`): it connects to `ws://127.0.0.1:<port>/ws`, appends a
line to `a.qmd`'s document, and polls the file until the line is there,
three times, 3 s apart. The hub ran with the default `--sync-interval 30`:

```text
$ q2 hub --project <dir> --port <port>     # build without this change
edit 1: on disk after 25839 ms
edit 2: on disk after 27003 ms
edit 3: on disk after 26996 ms

$ q2 hub --project <dir> --port <port>     # with it
edit 1: on disk after 223 ms
edit 2: on disk after 214 ms
edit 3: on disk after 215 ms
```

The file was read back after each run and held all three lines.

Without the 3 s gaps, the old build's second and third edits land in about
500 ms. That's not this fix: the hub's write of the first edit wakes the
file watcher 500 ms later, and its sync happens to carry the next edit.

`cargo nextest run -p quarto-hub -p quarto-preview -p quarto-hub-provider`:
all pass but five quarto-preview tests that need pandoc, which the machine
that ran them lacks (`render_download::*`, `book_downloads::a_docx_*`).
