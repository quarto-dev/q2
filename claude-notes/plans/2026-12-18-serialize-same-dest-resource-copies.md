---
title: "Serialize concurrent resource copies to the same destination"
date: 2026-12-18
description: "Website pages that share an image no longer fail on Windows with Q-5-7 (os error 32) when pass 2 renders them in parallel."
status: done
---

Strand: `bd-unt6ichy`. Issue: <https://github.com/quarto-dev/q2/issues/1638>.

## Overview

Pass 2 of a website render runs pages in parallel on a rayon pool
(`render_batch_parallel` in `crates/quarto-core/src/project/pass2_renderer.rs`).
Each page flushes its own `OutputSink`, so two pages that reference the same
image both run `runtime.file_copy` to the same `_site` path at the same time.
On Windows, `CopyFileExW` opens the destination exclusively, and the second
copy fails with a sharing violation (os error 32), reported as Q-5-7.

`OutputSink::flush` (`crates/quarto-core/src/output_sink.rs`) now holds a
process-wide lock on the canonical destination while a `Copy` runs. The locks
are a fixed array of 64 stripes keyed by a hash of the lowercased path, so
memory stays bounded; a collision only serializes two unrelated copies.

## Work items

- [x] Test: `concurrent_flushes_never_overlap_copies_to_same_dest` flushes four
  sinks from threads through a runtime whose `file_copy` sleeps and flags
  overlap. It failed before the fix on macOS.
- [x] Fix: per-destination striped lock in `OutputSink::flush`.
- [x] Checks: nextest, clippy (host and Windows cross), fmt, xtask lint, notes render.
