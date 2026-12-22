---
title: 'Dedupe resource copies that many pages send to the same destination (bd-7fvkqpwe)'
date: 2026-12-22
description: 'A website copied a shared image or stylesheet once per page; a per-render ledger now copies it once.'
status: done
braid:
  strand: bd-7fvkqpwe
---

**Branch:** `braid/bd-7fvkqpwe-render-dedupe-resource-copies` in the main checkout, based on `main` @ `7f60e0641`

## Triage verdict

**Ready to design.** Both redundant-copy paths exist at HEAD, and the design questions are settled (see Design decisions).

## Issue context

Task, priority 2, filed 2026-12-22 from the review of PR #1657. A site-wide resource is copied to one destination once per page. There are two separate paths:

1. **Page-emitted copies.** Transforms push a `ResourceCopyIntent` per page, and each page flushes its own `OutputSink`. Since #1657, copies to one destination also hold a lock, so they run one at a time.
2. **Document-level `resources:`**, including entries inherited from `_metadata.yml`. The orchestrator copies these serially after the render.

## Dependency graph

- **discovered-from** `bd-unt6ichy` (in progress; its PR #1657 is merged): two pages copying one image at the same time failed on Windows with os error 32 (GH #1638). Its fix serialized the copies but kept all of them.
- No strand blocks this one, and none is blocked by it.
- Not linked, but the same symptom on Windows:
  - `bd-ylayy1su`: `format_css` tests flake on resource copy with os error 32. Its suspects are two copies racing on one destination, or Defender holding a just-written file.
  - `bd-i67sz7b0`: `website_social_meta` `site_two` fails copying `other.png` with the same error.

  #1657 may already have fixed both. If the cause is an overwrite of a just-closed file, only a dedupe would. Neither has been re-run on Windows since the merge.

## What the code looked like before

### Path 1: page-emitted copies

Producers are the transforms `resource_collector`, `format_css`, `title_banner`, `website_social_meta`, `listing_generate` and `components_resolve`, plus `revealjs/footer_logo` and `dashboard`. They all push to `ctx.resource_copies`, which is drained in three places:

| Drain site | When it runs | Used by |
| --- | --- | --- |
| `finalize_rendered_output` (`render_to_file.rs`) | end of each page, inside the pass-2 fan-out | native renders, and books (called directly) |
| `ResourceCopyFlushStage` | mid-pipeline, before the Typst or TeX compile reads the files | `typst`, `pdf`, `beamer` |
| `flush_resource_copies` (`pass2_renderer.rs`) | end of each page | WASM and preview renderers |

All three go through `enqueue_resource_copies` and then `OutputSink::flush`, which is where the copy happens.

### Path 2: `resources:`

`collect_static_resources_with_diagnostics` expands the globs of every document profile, and `resolve_reported_resources` adds engine, Lua and linked-file entries. `copy_resources_to_output_dir` (`project_resources.rs`) then copies the whole list with no dedupe. It has three callers in `orchestrator.rs`.

The same list becomes `.quarto/render-manifest.json`, where each entry records its `origin`. `quarto publish` already dedupes the file names it reads from there.

### Measurements

`dedupe-shared-resource-copies-investigation/measure.py`, 100 pages, macOS debug build:

| | Before | After |
| --- | --- | --- |
| Extra render time for a shared 20 MB image, against a 100 B one | 0.25 s | 0.00 s |

One `resources: [file.txt]` in `_metadata.yml` gave 100 manifest entries, and the copy loop ran once per entry.

## Options for path 1

**A. Per-render copy ledger.** A shared map, created once per render, records each finished `(src, dest)`. The first page to ask performs the copy. Later pages wait for it if it is in flight, and skip it if it succeeded. A failed copy is not recorded, so the next page tries again and reports its own error, as today.

- Covers all three drain sites, because the check sits in the sink.
- Each page still finishes with its files in place, and a failure still belongs to a page.
- Replaces the static lock array from #1657.
- Needs plumbing. `StageContext` owns a clone of `ProjectContext`, so an `Arc` on the project would reach the mid-pipeline stage. But a long-lived `ProjectContext` would then carry stale entries into the next render, so the ledger must be reset per render.

**B. Collect and flush once.** Pages return their intents, and the reduce step in `render_batch_parallel` merges and flushes them. This is what the strand suggested.

- No shared state, and it mirrors how project artifacts are handled.
- Cannot cover `ResourceCopyFlushStage`: Typst and TeX need the files on disk before the page finishes. The lock from #1657 would have to stay for them.
- A copy failure surfaces after the pages are written, so it must be mapped back to a page, and `--fail-fast` stops later than it does now.
- The book path calls `finalize_rendered_output` directly and needs its own merge step.

**C. Skip when the destination already matches.** Under the existing lock, compare size and modification time and skip the copy.

- Smallest change, with no plumbing, and it also helps repeat renders.
- Size and time are a heuristic: a same-size edit with a preserved old timestamp would leave a stale file in `_site`. The other options cannot do that.

**Recommendation: A.** It is the only option that covers every drain site without a heuristic. This differs from the strand's suggestion (B), because B cannot cover the Typst and TeX stage.

For path 2, skip a destination already copied from the same source, inside `copy_resources_to_output_dir`. This covers all three callers and leaves the manifest unchanged.

## Work items

- [x] Tests that failed first: a website whose pages share a stylesheet, an image and a `resources:` entry copies each once, rendered in parallel and serially. Before the fix, 7 pages made 7 copies.
- [x] Path 2: `copy_resources_to_output_dir` skips a destination that already got the same source.
- [x] Path 1: `CopyLedger` (`crates/quarto-core/src/copy_ledger.rs`), consulted by `OutputSink::flush`. The orchestrator sets it on `ProjectContext::copy_ledger` for each pass 2 and clears it afterwards.
- [x] Remove the lock array from #1657. The ledger gives exclusive access per destination. The other multi-page or concurrent renders do not need it: the preview server renders each request into its own temp directory.
- [ ] On Windows: re-run the #1638 repro and the tests in `bd-ylayy1su` and `bd-i67sz7b0`.

## Found during implementation

- **A source can change during a render.** A page's code can regenerate an image that another page already copied. The ledger records the source's size and modification time just before each copy, and copies again when they differ.
- **The slot remembers its last source**, so two sources for one destination still end with the last copy winning.
- **A write to the destination clears the slot**, so a later copy to it still runs.
- **The browser's virtual filesystem reports no modification times**, so there every copy still runs. The browser renders one page at a time, so little is lost.

## Design decisions (agreed with the user, 2026-12-22)

1. **Path 1 uses option A**, the per-render copy ledger.
2. **The render manifest keeps one entry per declaring document.** This is what it does today. Its size is pages × resources matched per page, and the in-memory list it is written from already has that size, so this work adds nothing. A broad glob inherited by many pages is the case where it gets large.
3. **Two different sources for one destination: keep today's behavior** (last copy wins) and a warning is filed as `bd-hzj8psws`.

## Risks / tradeoffs

- A ledger that outlives a render would serve stale files in `q2 preview`. The pipeline tests render the same project twice to guard against this.
- Under A, a worker can still wait for the first copy of a large file, but only once per file rather than once per page.
- The Windows benefit cannot be confirmed from this machine, and the Windows test suite is not in CI.
