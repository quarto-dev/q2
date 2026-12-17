---
title: 'q2 render --output-dir on a website still writes site_libs/sitemap/favicon to the project output-dir (bd-uwcb34dn)'
date: 2026-12-01
description: 'Investigation finds the website --output-dir split already fixed on main by #1438; the remaining work is a website-level regression test, then close.'
status: draft  # Investigation — pending user decision; do not implement before the go-ahead
braid:
  strand: bd-uwcb34dn
---

**Checkout:** main checkout, branch `main` @ `1b9e26a02`
**Do not start implementation until the user gives the go-ahead.**

## Triage verdict

**Not ready / overtaken.** The bug is already fixed on `main` by `0c33dcd75`
(#1438/#1440). It does not reproduce at HEAD. The fix is not in any release yet:
no tag contains `0c33dcd75`, and v0.48.0 predates it. The remaining work is a
regression test that pins down the website case, then closing the strand.

## Issue context

P1 bug, filed 2026-12-01 16:55 UTC, labels `posit-connect`, `render`.
Repro on **q2 0.48.0**: a website with `project.output-dir: _site` rendered
with `q2 render --output-dir _output`. Pages land in `_output/`, but
`site_libs/`, `sitemap.xml`, `robots.txt`, the favicon and the search index
land in `_site/`, so `_output/index.html` has broken `site_libs/…` refs. The
strand blames #1382 (bd-ev07t8ws), which re-rooted only the fallback resource
resolver. It proposes applying the override to `project.output_dir` for the
whole render.

This blocks Posit Connect: `connect-quarto` runs `q2 render --output-dir
_output` and copies only `_output`.

## Dependency graph

- **discovered-from**: bd-5zl6k87e (q2 publish posit-connect, open, P2). The
  strand came out of reviewing Connect's `cscheid/quarto2-content` branch
  (comment c-abt0elbu, plan §2b of
  `claude-notes/plans/2026-12-01-publish-posit-connect.md`). The symptom was
  observed against the 0.48.0 binary.
- No `blocks`, `related` or children edges. The urgency comes entirely from
  the Connect work.

## What the code looks like today

**Timeline.** `0c33dcd75` "render: apply --output-dir at project discovery,
not per consumer (#1438)" merged at 15:52 UTC. That is about an hour *before*
this strand was filed, but *after* the 0.48.0 bump (`12161d124`). The commit
implements exactly the fix this strand proposes:
`ProjectContext::discover_with_output_dir`
(`crates/quarto-core/src/project/mod.rs:2082`) replaces `output_dir` and
`config.output_dir` before the input walk, and the CLI passes the flag only
there (`crates/quarto/src/commands/render.rs:1099,1222,1330`). The project-level
writers named in the strand (`website_post_render.rs` for the sitemap,
robots.txt and favicon, plus the `site_libs` artifact flush) read
`project.output_dir`, so they now follow the override.

**Repro at HEAD** (fixture: `output-dir-website-site-libs-investigation/repro/`,
captured output: `…/head-render-tree.txt`):

- `_site/` is never created.
- `_output/` contains `index.html`, `posts/p1.html` (nesting preserved),
  `site_libs/{anchor,bootstrap,quarto,quarto-nav,quarto-search}` (including the
  pagefind index), `sitemap.xml`, `robots.txt` and `favicon.svg`.
- `_output/index.html` references `site_libs/…`, and `posts/p1.html`
  references `../site_libs/…` and `../favicon.svg`. All of these resolve.

**Test coverage gap.** The only CLI test that passes `--output-dir` is
`crates/quarto/tests/integration/output_dir_images_e2e.rs`, which covers a
plain (non-website) project. The unit tests at
`crates/quarto-core/src/project/mod.rs:~3578` cover `ProjectContext` fields.
Nothing asserts that the website post-render outputs and `site_libs` follow
the flag end to end. A future writer that reads `config.output_dir` or
recomputes `_site` would bring the bug back silently.

## Proposed phases (draft)

- Phase 0: add a regression e2e test, e.g. in
  `crates/quarto/tests/integration/render_cli_e2e.rs` or a new
  `website_output_dir_e2e.rs` registered in `tests/integration/main.rs`.
  The fixture is a website with `output-dir: _site`, a nested page and a
  favicon, rendered with `--output-dir _output`. Assert that `_site/` is
  absent, that `_output/{site_libs,sitemap.xml,robots.txt,favicon}` exist,
  and that the nested page keeps its path. Confirm the test fails at
  `0c33dcd75^` and passes at HEAD.
- Phase 1: close bd-uwcb34dn, pointing at `0c33dcd75` and the new test.
  Add a note on bd-5zl6k87e that Connect needs a q2 release after 0.48.0
  (2.0.49, per bd-krrknrip).

## Open design questions for the user

1. **Test or close as-is?** Should I add the website `--output-dir`
   regression test (Phase 0) before closing, or close now with a pointer to
   `0c33dcd75`?
2. **Release gating.** Connect needs the fix in a shipped binary. Should the
   Connect plan (bd-5zl6k87e §2b) state a minimum q2 version (≥ 2.0.49) for
   source mode, or is "next release" good enough?
3. **Scope check.** The strand also mentions the search index. In the repro,
   pagefind lands under `_output/site_libs/quarto-search/`. Are there other
   website outputs you have seen go astray on Connect, such as listing feeds
   or `freeze` / `.quarto` state, that the test should also cover?

## Risks / tradeoffs (draft)

- The repro tests a minimal website. Listings, feeds, render scripts and
  `freeze` were covered by #1438's audit, but no website-level e2e test
  exercises them under the flag.
- If Connect is tested against 0.48.0, it will still show the bug until the
  next release.
