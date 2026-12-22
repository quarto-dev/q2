---
title: '`q2 preview --static`: time to first page'
date: 2026-12-22
description: 'Restructures the static preview boot and the project render tail so the requested page is served as soon as it is complete, instead of after the whole project render.'
status: in-progress  # approved 2026-12-22; Phases 0-3 done and measured; Phase 4 awaits a decision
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

### Phase 1 result

Release build of this branch, `claude-notes`, 2026-12-22.

| | baseline | after Phase 1 |
|---|---:|---:|
| `ready_ms`, warm | 7692, 7707 | 2195, 2183 |
| wall to the first successful GET, warm | 7.70 s | 2.20 s |
| `ready_ms`, cold cache and empty output directory | not measured | 3162, 3235 |
| search job, behind the pages | in the render | 5.1–5.4 s |

With an index already on disk the manifest answered 200 throughout, except
for a 250 ms 503 window while the new bundle was written (9.79 s to 10.04 s
after start).

Checked in Chromium (Playwright, headless) against a copy of `claude-notes`
with no index and no caches, one page open throughout:

1. Search 0.5 s after the page loaded: the card "The search index is being
   built", with 503s for `pagefind.js` and `manifest.json` in the network log.
2. After the `search-index` event, with no reload: "pagefind" returned 10
   matching documents.
3. A unique word appended to the page's source: the page reloaded with the
   new text 1.2 s later; a search for the word then answered from the old
   index; after the next `search-index` event, with no reload, it returned
   the one edited document.

The devtools and extension browsers were unavailable in this session, so
the check was scripted; nobody has looked at the card's appearance.

### Phases 2 and 3 result

Release build of this branch, `claude-notes`, 2026-12-22. "First page" is
the wall time from spawning `q2` to the last byte of the page a browser
sent to the open URL receives.

| | baseline | Phase 1 | Phases 2 and 3 |
|---|---:|---:|---:|
| first page, warm, directory argument | 7.70 s | 2.20 s | 0.43, 0.44 s |
| first page, warm, file argument | not measured | not measured | 0.39, 0.42 s |
| first page, no caches and no output directory | not measured | 3.2 s | 1.33 s |
| whole project rendered (`settled_ms`), warm | 7.7 s | 2.2 s | 2.49–2.68 s |
| search index written, warm | 7.7 s | 7.3–7.6 s | 7.9–8.2 s |

Where the 0.4 s goes (one run, 373 ms to ready): 145 ms before the port
opens, 190 ms for the one-page render and the watcher, 37 ms hashing every
input for the change tracker. The one-page render is classify 49, discovery
41, Pass 1 74 and Pass 2 47 ms. With no caches Pass 1 is about 850 ms, which
is the floor of the cold figure.

Two things were found by measuring and are part of the figures above:

- Planning the search index took 261 ms of a 470 ms one-page render (it
  reads every page's cached capture). A first-page render no longer plans
  it; the full render behind it does. That moved the first page from 0.85 s
  to 0.43 s.
- The first measurement of a new binary on macOS includes seconds of
  first-exec overhead. Every figure here is from a second or later run.

Checked in Chromium (Playwright, headless), the browser sent to the open URL
as soon as the port accepted a connection:

1. `claude-notes`, file argument: the page was loaded and styled 0.43 s
   after the spawn, with no failed request.
2. The same on a copy with an empty output directory: the same, and a
   navigation made at once to another page waited 2.04 s (until the project
   was rendered) and then loaded with no failed request.
3. In both, nothing reloaded the page in the four seconds after the project
   had finished rendering.

Not checked in a browser: a save made while the rest of the project is
rendering, a listing landing page, and a page with executable code. The
first is covered by the session and e2e tests; the lazy-execution e2e test
needs Jupyter and passed here.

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

### Phase 1: take search off the critical path

The original design split the whole tail into a page-critical and a
site-global part. The baseline made that unnecessary: apart from search,
every site-global step is under 3 ms on `claude-notes` and at most 25 ms on
`docs/`. So Phase 1 defers the search build and nothing else, which leaves
`q2 render` untouched by construction (Decision 3).

- The search writer is two steps. `plan_search_index` runs inside the
  render: it refreshes the per-page capture cache and returns a `SearchJob`
  that owns every page's capture. `SearchJob::build` makes the Pagefind
  bundle in memory; `BuiltSearch::write` replaces the bundle on disk.
- `ProjectPipeline::with_deferred_search(slot)` makes a website render
  leave the job in `slot` instead of running it. `q2 render` never sets it.
- The static session gives every render the same slot and runs the jobs on
  one background thread (`preview_static/search_indexer.rs`): one job at a
  time, the newest waiting job wins, and a job whose render changed no
  capture is dropped once a job of this session has completed.
- The first job of a session always runs. An earlier session may have been
  stopped with its job unfinished, leaving the capture cache ahead of the
  index on disk; only a job the session ran itself proves they agree.
- A re-render that reports errors leaves the index alone, as it leaves the
  pages alone: its job, which no longer covers the pages that failed, is
  dropped. (Found by `preview_static_e2e`, which saw a `search-index` event
  after a failed save.) The boot render's job runs even with page failures:
  there is no earlier index of this session to keep.
- The job runs on a plain thread, not `spawn_blocking`, so Ctrl-C does not
  wait for an index nobody will read.

#### Search while the index is not ready

The output directory stays a plain rendered site; nothing in it marks a
half-built preview (Decision 2). The server carries the state instead, in a
`SearchGate` the session drives:

- An index from an earlier render is served as is while the new one is
  built in memory. Stale results for a few seconds are acceptable.
- When no index exists yet, and for the moment the new one is being written
  (its files are then a mix of old and new), a GET for
  `<lib_dir>/quarto-search/manifest.json` or anything under
  `<lib_dir>/quarto-search/pagefind/` is answered `503 Service Unavailable`
  with `Retry-After: 2` and `X-Quarto-Preview: search-building`. The search
  UI scripts in the same directory are page dependencies and are never held
  back.
- `resources/search/quarto-search.js` loads Pagefind with a dynamic
  `import()`, which hides the HTTP status. When a load fails it fetches the
  manifest; a 503 with the header becomes a "The search index is being
  built" card, and the next search retries. A site whose index loads never
  makes the extra request, and no other server sends that answer.
- A loaded Pagefind instance describes the chunks of the index it read, so
  an index replaced after the page loaded would break later searches. The
  session sends a `search-index` SSE event when a job completes; the
  injected client turns it into a `quarto:search-index-changed` DOM event
  and the search script drops its instance. No page reloads.
- Not done: an automatic retry timer in the search box. The reader searches
  again. `Retry-After` is there for other clients.

Two things this phase found and fixed in passing:

- A search that could not run rejected the autocomplete source's promise,
  which showed "No results" and an unhandled error. That also hid the
  existing `file://` error card. Failures now become the error card.
- A module URL whose import failed can stay failed in the browser, so every
  Pagefind load after the first uses a new URL (`pagefind.js?load=N`).

One behaviour change to know about: in the static preview a post-render
script runs before that render's search index is written.

### Phase 2: bind before rendering; hold requests (as built)

The session binds its port and starts the server before anything renders,
and tells its host so with a new event, `SessionEvent::Listening`. The
terminal host opens the browser on it, at `/__q2-preview/open`: before the
render nobody knows which file the requested page becomes, so that URL
waits and then redirects there. `SessionEvent::Ready` still means "pages
are served" and still carries the page's URL; the banner prints on it, and
`q2 lsp` keeps using it.

What the server serves is decided by a `SiteGate` the session holds
(`quarto-preview/src/static_mode/site_gate.rs`):

- **Booting**: nothing to serve. Every request waits.
- **Settling** (Phase 3): one page is up and the rest of the project is
  rendering. Files that exist are served. A request that would be answered
  404 waits for that render and is then answered.
- **Open**: the ordinary static server.
- **Closed**: the session is ending. Waiting requests are released (503);
  when the first render aborted, with a page that carries the error, for the
  browser tab that was opened ahead of the render.

Differences from the draft of this phase:

- Requests are not answered 404 early for paths that are not inputs. That
  needed the Pass 1 index in the server; holding every request is simpler
  and costs nothing, since nothing can be served before the first render
  anyway.
- The watcher and the tracker seed still come after the first render (they
  need its report) and before the gate opens. The guarantee the old
  ordering comments recorded is kept in the form "nothing is served before
  the watcher exists and the baseline is taken", rather than "nothing can
  connect".
- A `Serving` guard closes the gate, ends the SSE streams and stops the
  server on every way out of `run_session`. Before, the port did not exist
  until start-up could no longer fail; now a session that fails early inside
  a long-lived host (`q2 lsp`) would otherwise leave it open.

### Phase 3: prioritized boot (as built)

A project session's first render is of one page: the file the session was
started on, else the project's root `index`, else its first file (the page
`/` leads to). The render chooses it (`RenderArgs::first_page`,
`first_page_of` in `render.rs`), because it can only be chosen once the
project is discovered, and it renders that page alone
(`ProjectPipeline::with_exact_subset`: no always-render dependents, no
search planning). The gate opens on it, and the whole project renders
behind it as the first pass of the session loop.

The render falls back to the whole project, and the session then starts as
it did before, when one page first is not safe or no gain:

- render scripts would run (they run once per render, and the full render
  would run them again);
- the project is a book or a manuscript;
- the requested file is not an input of the project;
- the project has one page;
- the one page failed to render (the session renders the project and lets
  that render report why).

What the second render changes for the browser:

- Nothing, usually. A page rendered alone is byte-for-byte the page of the
  full render (checked on a listing page of `docs/` as well), so no reload
  is sent. The session hashes each page it serves while the project
  settles and reloads only if one of them came out different, which
  happens for a stale page left by an earlier session.
- The first render is not printed in the terminal: the full render reports
  the same page again with everything else. So diagnostics now appear after
  the banner rather than before it.
- A page viewed while the project settles executes its code afterwards, as
  a first view always does.
- A page lookup (`q2 lsp`, `q2 preview-page`) that arrives while the project
  settles waits for it, instead of answering from one page.
- `--no-watch`: an edit made before a page is first rendered is what gets
  rendered. Once a page is rendered it is never re-rendered, as before.

Cost: Pass 1 runs twice and the first page renders twice, 0.2 s on
`claude-notes`. The whole project is ready about 0.3 s later than after
Phase 1, and so is the search index.

Not done, from the draft: a request for an unrendered page during the
second render does not queue its own prioritized render. It waits for the
render in flight, at most the 2 s that render takes on `claude-notes`.
Jumping the queue needs renders that can be reordered while running, which
is Phase 4.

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
   previews and reload when its siblings finish. (As built, the first paint
   has not been seen to differ from the final page; the reload exists for
   the cases where it does.)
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

### Phase 1: search off the critical path

- [x] Test first: a deferred render writes every page and its `site_libs`
      but no index, and hands back the job
      (`website_search.rs`, four `deferred` tests).
- [x] Test first: running the deferred job writes byte-for-byte what an
      undeferred render writes.
- [x] Test first: the job reports whether its render changed what the index
      covers (unchanged page, edited text, page leaving the index).
- [x] Test first: the queue runs one job at a time, keeps only the newest
      waiting job, always runs a session's first job, and reruns after a
      failure (`search_indexer.rs`, seven tests).
- [x] Test first: the gate answers 503 with the header for the manifest and
      the bundle only, and nothing before it knows where the index lives
      (`static_mode.rs`, four tests).
- [x] Test first: a website session serves its pages, builds the index
      behind them, skips the rebuild for an edit that changes no indexed
      text, and rebuilds for one that does
      (`a_website_session_builds_its_search_index_behind_the_pages`).
- [x] Implement: writer split, `with_deferred_search`, `SearchIndexer`,
      `SearchGate`, `ReloadEvent::SearchIndex`, client changes.
- [x] `q2 render` unchanged: the existing search tests (82) pass against
      the split writer with no edits.
- [x] Browser check and measurement (§ Phase 1 result).
- [x] User docs: `docs/guides/projects/preview.qmd`, § Static preview.

### Phase 2: early bind and held requests

- [x] Test first: a request made before the first render reports waits and
      is then answered with the page (`static_mode.rs`,
      `a_request_made_before_the_first_render_waits_for_it`).
- [x] Test first: the open URL redirects to the requested page once it is
      known, relative so that it survives a path-stripping proxy.
- [x] Test first: closing the gate releases waiting requests; a first
      render that aborted tells them why.
- [x] Test first: a session sends `Listening` before `Ready`, and a request
      to the open URL made on `Listening` lands on the session's page.
- [x] Test first: a session whose first render aborts ends with the same
      error as before and closes its port.
- [x] Implement `SiteGate`, `OPEN_PATH`, `SessionEvent::Listening`, the
      `Serving` guard; reorder `run_session`.
- [x] Dropped: 404 without waiting for a path that is not an input, and
      `PageIndex` from the Pass 1 index (§ Phase 2, differences).
- [x] The bd-tp0yym04 scenario under the new order: covered by the existing
      e2e tests, which edit immediately after the banner (78 of 78, three
      runs).

### Phase 3: prioritized boot

- [x] Test first: an exact subset renders its target without its
      always-render dependents (`incremental_rebuild.rs`), and leaves the
      search index to the render that follows (`website_search.rs`).
- [x] Test first: a first-page render writes the root index, or the
      requested page, and nothing else; without a root index the first page
      is the project's first file; scripts, books, a file outside the
      project and a one-page project render whole (`render.rs`).
- [x] Test first: a project session serves its first page, serves a page
      of the rest once it exists, answers 404 only once the project is
      rendered, sends the browser nothing for the second render, and then
      re-renders on an edit as before.
- [x] Test first: a lookup made while the project renders is answered from
      the whole project.
- [x] Test first: the reload decision compares bytes shown with bytes now
      (`SettleViews`).
- [x] Implement the first-page render and the settling pass of the loop.
- [x] Not done: request-driven prioritized renders during the second
      render (§ Phase 3, not done).
- [x] E2e expectations that changed with the behaviour: the project is not
      wholly on disk when the banner prints; boot diagnostics follow the
      banner; a quiet-channel check ignores `search-index`; the `--no-watch`
      test edits after the page is first rendered.
- [x] Measure and record (§ Phases 2 and 3 result).
- [ ] Decide on Phase 4 (§ What is left).

### Phase 4: streaming Pass 2 (only if needed)

- [ ] Write the detailed design as an addendum here before starting.

### Verification and close

- [x] End-to-end in a browser on `claude-notes`: file argument, empty output
      directory, navigation while the project settles (§ Phases 2 and 3
      result). A listing landing page and a save during the second render
      were not driven in a browser.
- [ ] `cargo xtask verify`; cross-check `quarto` and `quarto-preview` for
      `x86_64-pc-windows-msvc`.
- [x] Update `2026-09-22-q2-preview-static.md` where it says startup always
      renders fully before serving.
- [ ] Set `status: done`.

## What is left

Measured after Phase 3, in order of size:

1. **Project discovery runs three times before the port opens** (145 ms of
   the 373 ms to the first page): the servable-format gate classifies and
   discovers the project, the engine-policy and preview-defaults readers
   read it again, and the render then does all of it once more. Discovering
   once and handing the result to the gate and the render would take the
   first page to roughly 0.25 s. Strand bd-preview-one-discovery-wyyrsen8.
2. **A page other than the first, asked for in the first 2.5 s, waits for
   the whole second render.** That is the case Phase 4 exists for. It is
   now a 2 s wait that happens only to someone who navigates within 2 s of
   the first page appearing, on a 2169-page site.
3. **Pass 1 with no caches** (about 850 ms) is the floor of a cold start. It
   parses every file to build the project index; nothing in this plan
   shortens it.

Recommendation: do item 1, and leave Phase 4 until someone reports the
wait in item 2. Phase 4 changes how Pass 2 schedules and flushes every
page, for a window of 2 s.

Found on the way and filed, not fixed here:

- bd-preview-lost-reload-2jry8640: a reload sent before a freshly loaded
  page has connected its event stream is lost. It predates this work; the
  second render makes the window more likely to matter on a small site
  whose first page does change.
- bd-preview-last-render-subset-hddd3tt5: after a subset re-render the
  session remembers only that render's pages, so the first view of another
  page with code no longer executes it. Read from the code, not reproduced.

## Expected result (as projected before the work)


Projections from the timeline above, not measurements:

- After Phases 1 and 2: first page when Pass 2 and the page-critical tail
  finish, about 2.5 s warm on `claude-notes`, down from 7–18 s. A one-page
  re-render on save drops from about 10 s to under 1 s in the preview;
  `q2 render <file>` is unchanged.
- After Phase 3: about 0.5–1 s warm, bounded by the head, Pass 1 and one page;
  about 1.5–2 s with a cold profile cache.
