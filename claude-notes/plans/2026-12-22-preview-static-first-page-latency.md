---
title: '`q2 preview --static`: time to first page'
date: 2026-12-22
description: 'Restructures the static preview boot and the project render tail so the requested page is served as soon as it is complete, instead of after the whole project render.'
status: in-progress  # approved 2026-12-22; Phase 0 under way
braid:
  strand: bd-static-first-page-rgtdljr8
  priority: P2
  labels: [preview, perf]
---

**Related:** bd-sl79jjiq (`--static` mode, plan `2026-09-22-q2-preview-static.md`),
bd-3gj56 (parallel Pass 2, plan `2026-06-01-parallelize-pass-two.md`),
bd-eip0naf4 (website search), bd-qpnuafn0 (quiet listing fallbacks, plan
`2026-12-16-partial-listing-preview-fallback.md`), bd-0eu69rf6 (page lookup,
plan `2026-12-15-resolve-preview-page.md`), bd-tp0yym04 (tracker seed race),
bd-search-bundle-cost-vhqumkqj (follow-up: search bundle build time, and a
setting to skip search in the static preview).

## Overview

`q2 preview --static` is fast in throughput terms, but on a large website the
user still waits several seconds for the first page. This plan optimizes
latency: the time from starting the command until the requested page is
displayed, and the time from a save until that page reloads. Throughput of the
whole render is not a goal here, and may get slightly worse.

The 2026-09-22 design chose "boot renders fully, then serve" because a full
render of `docs/` (295 pages) took 0.73 s. That reasoning no longer holds for
`claude-notes` (2168 pages), and website search has since added a large serial
step at the end of every render.

## What happens today

- `run_session` (`crates/quarto/src/commands/preview_static.rs`, "Boot
  render") runs one full `render_once`. Only afterwards does it start the
  watcher, seed the content tracker, bind the port and open the browser.
- The render is a strict sequence (`ProjectPipeline::run_inner` in
  `crates/quarto-core/src/project/orchestrator.rs`): Pass 1 over every file,
  `pre_render`, Pass 2 over every file, then a serial tail (`run_tail`).
- Pass 2 fans out with rayon `par_iter` + `collect_into_vec`
  (`render_batch_parallel` in `pass2_renderer.rs`). Each worker fills its own
  `ArtifactStore`; the stores are merged after the parallel section.
- The tail runs `post_render` (artifact flush to `site_libs`, favicon and
  logo copies, sitemap, robots, alias stubs, listing placeholder
  substitution, feeds, root index redirect), then the resource copy and the
  render manifest, then `post_resources` (llms.txt, the Pagefind search
  bundle).
- So a page's CSS and JavaScript do not exist on disk until every page has
  rendered, and the server does not exist until the search index is written.

## Measurements

`claude-notes`, 2168 pages, installed release `q2 2.0.54`, 18 cores,
`QUARTO_PERF_STATS=1`, output to a scratch directory, 2026-12-22.

- Warm full render: 7.5 s, 8.3 s and 12.0 s wall in three runs. Pass 1 is
  72 ms; Pass 2 is 1.5–2.0 s.
- Timeline of the 12.0 s run, from output mtimes: first HTML at 0.25 s, median
  page at 1.1 s, last page at 2.4 s, `site_libs` at 2.2 s, search bundle
  (2509 files) written between 2.2 s and 11.9 s.
- Into an empty output directory: 18.5 s wall, 12.7 s of it the search bundle.
- Cold profile cache (`--clean-cache`): Pass 1 is 1.1 s, total 15.0 s.
- One page (`q2 render claude-notes/plans/<one>.md`): Pass 2 renders 2 pages
  in 0.39 s; the command takes 10.8 s.
- A stack sample of a warm run shows the main thread blocked in two places
  only: waiting for the Pass 2 pool, and joining the `quarto-search-index`
  thread.

Not measured: the split of the tail other than search (the installed binary is
stripped), and the same numbers on `docs/`.

### Baseline

Phase 0 build (release, this branch), 2026-12-22, same machine. Steps under
3 ms are omitted; the named steps sum to within 20 ms of the total, so
nothing in a render is unaccounted for.

`claude-notes`, wall time in ms:

| run | classify | discovery | Pass 1 | Pass 2 | listings | search | total |
|---|---:|---:|---:|---:|---:|---:|---:|
| warm, full | 66 | 22 | 71 | 1555 | 100 | 5546 | 7377 |
| warm, one page | 29 | 19 | 72 | 220 | 63 | 5338 | 5758 |
| cold profile cache | 44 | 23 | 853 | 1554 | 100 | 5458 | 8209 |
| empty output directory | 43 | 19 | 72 | 1513 | 102 | 5415 | 7181 |

`docs/` (about 300 pages), wall time in ms:

| run | Pass 1 | Pass 2 | resource copy | llms | search | total |
|---|---:|---:|---:|---:|---:|---:|
| warm, full | 16 | 433 | 166 | 19 | 256 | 926 |
| warm, one page | 16 | 36 | 109 | 25 | 238 | 574 |

Static session, `q2 preview --static claude-notes/plans/<one>.md`, two runs:
`ready_ms` 7692 and 7707, `first_page_ms` 7693 and 7708. The page is
available the moment the port opens, and the port opens when the render ends.

What the baseline adds to the assessment below:

- Search is 5.4 s on every run, full or one page. The 10–12 s figures in
  § Measurements came from the older installed binary and were not
  reproduced with this build; I did not find out why.
- Everything else in the tail is small on `claude-notes`: listing
  substitution 100 ms, artifact flush under 10 ms, resource copy 2 ms. The
  page-critical tail is cheap, so after Phase 1 the first page is bounded
  by Pass 2 (about 1.8 s from start).
- On `docs/` the resource copy (110–170 ms) is the largest tail step after
  search, and it does not shrink for a one-page render. It is page-critical,
  so Phase 3 has to scope it to the pages being served.

## Assessment

- The requested page is on disk within 0.3–2 s. The wait is 7–18 s because the
  port is not bound and the page's `site_libs` are not flushed.
- The search index is 60–80% of the wall time, and it is paid again on every
  save: a one-page subset re-render costs about 10 s for 0.4 s of rendering.
- Reordering Pass 2 by itself gains almost nothing. The requested page would
  be first instead of somewhere in the first 2 s, and would still be served
  after the tail.
- Request-driven prioritization is feasible with what exists:
  `RenderMode::Subset`, the server's `page_requests` channel, `PageLookup`
  with waiters, and the lazy-execution loop that already re-renders a page on
  first view. What is missing is a notion of "this page is complete" separate
  from "the render is complete".

### What a page needs in order to be complete

1. The project index from Pass 1 over every file (navigation, sidebars,
   cross-document links). 72 ms cached, 1.1 s cold. It stays a global barrier.
2. Its own Pass 2.
3. Its artifacts: the `site_libs` entries it references.
4. Its resources: images and declared `resources:`, including engine
   supporting files.
5. For a listing page only: the sibling outputs that
   `substitute_listing_placeholders` reads. The landing page is often a
   listing, so this is the hard case. bd-qpnuafn0 already gives a subset
   render a quiet fallback for siblings that were not rendered.

Not needed for display: sitemap, robots, alias stubs, feeds, llms.txt, the
render manifest and the search index.

## Design

Four changes, ordered by gain per unit of risk. Each phase stands on its own
and is measured before the next begins.

### Phase 1: split the tail; take search off the critical path

Divide `run_tail` into a **page-critical** part (artifact flush, favicon, logo
and footer copies, listing substitution, resource copy) and a **site-global**
part (sitemap, robots, alias stubs, feeds, root redirect, manifest, llms.txt,
search). The orchestrator reports "pages servable" between the two.

In the static preview the site-global part runs after the pages are servable.
Search is rebuilt only when the set of captured pages changed. `q2 render`
keeps today's order and output, for a full render and for `q2 render <file>`
alike (Decision 3): the split is an orchestrator option that only the static
preview turns on.

#### Search while the index is not ready

The output directory stays a plain rendered site; nothing in it marks a
half-built preview (Decision 2). The server carries the state instead:

- The session knows whether a search bundle from this or an earlier render is
  on disk, and whether one is being written.
- A bundle from an earlier render is served as is while the new one is built.
  `build_bundle` builds in memory, so the old files stay consistent until the
  write begins. Stale results for a few seconds are acceptable.
- When no bundle exists yet, or while the new one is being written (its files
  are a mix of old and new), a GET under `<lib_dir>/quarto-search/` is
  answered `503 Service Unavailable` with `Retry-After` and a header naming
  the reason (`X-Quarto-Preview: search-building`). 503 is the standard code
  for "not yet"; the header tells it apart from a real server failure.
- `resources/search/quarto-search.js` loads Pagefind with a dynamic
  `import()`, which hides the HTTP status. It already fetches
  `quarto-search/manifest.json` with `fetch`, so that request becomes the
  probe: on 503 with the header, the results panel shows "The search index
  is being built" in the existing error-card slot and retries after
  `Retry-After`, without caching the failure in `pagefindPromise`.
- The client change ships in the ordinary search script and is inert on any
  other server, which never sends that response.

### Phase 2: bind before rendering; hold requests

Bind the port, install signals, start the watcher and open the browser right
after config resolution. A request for a page that is not complete waits
instead of receiving 404. This needs the URL of every input before Pass 2;
Pass 1 knows it, so `PageIndex` is filled from the project index rather than
from the finished `RenderReport`.

The current ordering comments ("the port opens last", tracker seed) record
real races. The new order must keep both guarantees: the watcher exists
before a client can cause an edit, and the tracker baseline predates any edit.

### Phase 3: prioritized boot with the existing render modes

Boot with `Subset({requested page})` plus the page-critical tail and release
the held request. Then run `Full` in the background, and reload the browser
only if the served page's bytes changed. A request for an unrendered page
during the background render queues another prioritized subset through the
same `pending` / `in_flight` machinery an edit uses.

Cost: the priority page renders twice, and Pass 1 runs twice.

### Phase 4 (conditional): streaming, reorderable Pass 2

Only if Phase 3 leaves a measured gap. Replace `par_iter` +
`collect_into_vec` with workers that pull from a shared priority queue the
server can reorder during a render. Each finished page emits a completion
event and flushes its own artifacts and resources; input order is restored
only for the final summary (it feeds the sitemap). The `Pass2Renderer::render_batch`
seam keeps its serial default so the WASM path is untouched.

## Decisions

Answered by Carlos on 2026-12-22.

1. **The first paint may be provisional.** A listing may show fallback
   previews and reload when its siblings finish.
2. **Search may be unavailable or stale** for some seconds after the first
   page appears. The output directory carries no "half-built" marker; the
   server answers search requests with a distinguishable status and the
   search client handles it (§ Search while the index is not ready).
3. **`q2 render <file>` does not change.** It keeps the full tail. A faster
   subset render (something like `q2 render --fast <file>`) is a possible
   later feature, not part of this work.
4. **Stop after Phase 3 and measure** before committing to Phase 4.
5. **Search bundle build time is a separate strand**
   (bd-search-bundle-cost-vhqumkqj), which also covers a setting for the
   static preview to skip search indexing altogether.

## Work items

### Phase 0: instrumentation and baseline

- [x] Test first: `QUARTO_PERF_STATS=1` prints one line per head and tail
      step with wall time
      (`crates/quarto-core/tests/integration/perf_steps.rs` pins the names
      and their order).
- [x] Test first: a static session records time to `Ready` and time to the
      first page view, once each
      (`a_session_records_time_to_ready_and_to_the_first_page_view`).
- [x] Implement the counters: `quarto_core::project::perf_steps`
      (`perf.step name=… calls=… wall_ms=…`), `perf.render total_ms=…` from
      `q2 render`, and `perf.preview ready_ms=…` / `first_page_ms=…` from the
      static session.
- [x] Record baselines (§ Baseline).

### Phase 1: tail split

- [ ] Test first: after the page-critical part, a rendered page and every
      `site_libs` file and resource it references exist on disk, and the
      search bundle does not yet.
- [ ] Test first: `q2 render` output is byte-identical to today's for a
      website fixture with listings, feeds, aliases and search, for a full
      render and for a one-file render.
- [ ] Test first: with no bundle on disk, a GET under `quarto-search/` during
      the site-global part gets 503 with `Retry-After` and the
      `X-Quarto-Preview` header; after it finishes, the same GET gets 200.
- [ ] Test first: with a bundle from an earlier render on disk, the same GET
      gets that bundle until the new one is written.
- [ ] Test first (search client): a 503 with the header shows the "being
      built" card and a later query succeeds without a page reload.
- [ ] Test first: a subset re-render in a static session that changes no
      captured page does not rebuild the search bundle.
- [ ] Split `run_tail`; add the "pages servable" notification.
- [ ] Run the site-global part after `Ready` in `preview_static.rs`; report
      its failures through `ReloadHub` like any other render diagnostic.
- [ ] Track search-bundle state in the session; answer 503 from the static
      server; handle it in `resources/search/quarto-search.js`.
- [ ] Measure and record.

### Phase 2: early bind and held requests

- [ ] Test first: a request made before the boot render finishes is answered
      with the page, not 404, once the page is complete.
- [ ] Test first: a request for a path that is not an input gets 404 without
      waiting for the render.
- [ ] Test first: an edit made immediately after the port opens triggers a
      re-render (the bd-tp0yym04 scenario, under the new order).
- [ ] Fill `PageIndex` from the Pass 1 index; add a per-page readiness signal
      to the static server.
- [ ] Reorder boot: bind, signals, watcher, tracker seed, browser, render.
- [ ] Measure and record.

### Phase 3: prioritized boot

- [ ] Test first: with a file argument, the session serves that page before
      any other page has rendered.
- [ ] Test first: after the background full render, the served tree equals a
      plain `q2 render` of the project.
- [ ] Test first: a request for an unrendered page during the background
      render is served before that render finishes.
- [ ] Test first: the browser reloads after the background render only when
      the served page changed.
- [ ] Implement the subset-then-full boot and request-driven subset queueing.
- [ ] Measure and record; decide on Phase 4.

### Phase 4: streaming Pass 2 (only if needed)

- [ ] Write the detailed design as an addendum here before starting.

### Verification and close

- [ ] End-to-end in a real browser on `claude-notes`: file argument, directory
      argument, a listing landing page, a save during the background render.
- [ ] `cargo xtask verify`; cross-check `quarto` and `quarto-preview` for
      `x86_64-pc-windows-msvc`.
- [ ] Update `2026-09-22-q2-preview-static.md` where it says startup always
      renders fully before serving.
- [ ] Set `status: done`.

## Expected result

Projections from the timeline above, not measurements:

- After Phases 1 and 2: first page when Pass 2 and the page-critical tail
  finish, about 2.5 s warm on `claude-notes`, down from 7–18 s. A one-page
  re-render on save drops from about 10 s to under 1 s in the preview;
  `q2 render <file>` is unchanged.
- After Phase 3: about 0.5–1 s warm, bounded by the head, Pass 1 and one page;
  about 1.5–2 s with a cold profile cache.
