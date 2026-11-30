# Test-suite network audit (2026-11-30)

**Strand:** bd-dg0bgwif. **Goal:** no test makes a real outbound network
request by default.

## Background

`smoke_all` failed on `main` because
`typst/basic-blocks/url-image-mediabag.qmd` fetches `https://placehold.co/400`
into the pandoc mediabag, and DNS resolution failed during the run
(`getAddrInfo … nodename nor servname provided`). The service itself was up.

### Immediate fix (separate change; may not have landed on `main` yet)

- New `crates/quarto/tests/integration/smoke_all_remote.rs`: at the start of
  `smoke_all` it starts a loopback HTTP server on `127.0.0.1:0` and sets
  `http_proxy` (plus `no_proxy=localhost,127.0.0.1,::1`) for the test
  process. The pandoc subprocess inherits this. A request for
  `http://<name>.quarto-test.invalid/<path>` is served from
  `crates/quarto/tests/smoke-all-remote/<name>.quarto-test.invalid/<path>`.
  `.invalid` never resolves (RFC 2606), so any fixture that escapes the
  proxy fails fast. Confirmed: pandoc 3.13 honors `http_proxy` for
  `pandoc.mediabag.fetch`.
- `url-image-mediabag.qmd` and `brand-yaml/logo/online-logo.qmd` now use
  `.quarto-test.invalid` URLs.
- `margin-layout/crossref-grand-finale.qmd` now uses local SVGs; its remote
  images were incidental.

Limitation: the proxy handles plain `http://` only. It has no CONNECT
support, and in-process reqwest calls that go through `NativeRuntime` are
not routed by it unless reqwest's environment-proxy support picks up
`http_proxy` (only for `http://` URLs).

Check whether that change is on `main` before starting. If it isn't, ask
the user where it lives.

## Findings

| # | Where | Host | Code path | Runs by default? | Suggested fix |
|---|---|---|---|---|---|
| 1 | smoke-all typst fixtures: `typst/brand-yaml/typography/font-list.qmd`, `typography/title-inherit-base-family.qmd` (typst leg), `typography/kitchen-sink-1/_brand.yml`, `typography/kitchen-sink-2/_brand.yml`, `typst/syntax-highlighting/brand-monospace-inheritance/_brand.yml` | `fonts.googleapis.com` (CSS), `fonts.gstatic.com` (TTFs) | `PandocWriteStage` → `stage_typst_brand_fonts` (`crates/quarto-core/src/stage/stages/pandoc_write.rs` ~411-428, called ~809) → `typst_google_fonts::stage_brand_fonts` → `runtime.fetch_url` (in-process reqwest, `crates/quarto-system-runtime/src/native.rs`). URL built by `google_font_css_url` in `crates/quarto-sass/src/brand_layer.rs`. | **Yes, every `smoke_all` run, so every `cargo xtask verify`.** The CSS is fetched on every render; there is no cache yet (see bd-f48l642w). TTFs are skipped only when already in `<fixture>/.quarto/typst/fonts`, which is gitignored and not cached in CI, so CI downloads them every time. Offline, the fixtures get Q-21-4 warnings and then fail their regex checks. *Verified by hand.* | (a) Add a test-only override for the Google Fonts CSS base URL, point it at `http://fonts.quarto-test.invalid/css2`, and serve recorded CSS from `tests/smoke-all-remote/`, with the CSS `src:` URLs rewritten to `.invalid` hosts and the TTFs stored locally (they're OFL). (b) Add a runtime-injection hook in `quarto-test` (the runner builds its own `NativeRuntime` at `crates/quarto-test/src/runner.rs` ~456/627/651) and use a fake fetcher like `ScriptedNet`. (c) Pre-seed the font cache **and** land bd-f48l642w; both are needed. |
| 2 | `q2-preview-spa/e2e/embed-books.spec.ts` ~33-40 (used ~112) | `packages.typst.org` | `packagesReachable()` HEAD probe in the test | Only under `cargo xtask verify --e2e`. The probe is out of date: `@preview/orange-book` is now stored in `resources/typst-packages/`. | Delete the probe and the skip, and fix the header comment. |
| 3 | `ts-packages/quarto-hub-mcp/src/mcpb-pack.test.ts` ~69-85 (top-level await), all-platforms leg ~155-161 | `registry.npmjs.org` | The probe runs at module load; on success, `scripts/pack-mcpb.mjs` runs `npm pack` for 7 non-host `@napi-rs/keyring` addons | Yes (verify step 12) | Put the leg behind an opt-in variable (e.g. `QUARTO_NETWORK_TESTS=1`), or pre-seed the cache and use `npm pack --offline`. |
| 4 | `ts-packages/quarto-hub-mcp/src/npm-pack.test.ts` ~59-71 | `registry.npmjs.org` (on a cache miss) | `npm install --prefer-offline <tarball>` | Yes (verify step 12), but offline in practice once the cache is warm | Use `--offline`. |
| 5 | `hub-client/index.html` ~9-11 | `fonts.googleapis.com`, `fonts.gstatic.com` | The browser loads the stylesheet | Every hub-client Playwright spec; harmless if it fails, but still a real request | Add a context-level `route(...)` in the shared fixture, like `interceptMonacoCdn` in `hub-client/e2e/helpers/projectFactory.ts`, or self-host the fonts. |
| 6 | `scripts/fetch-pandoc-wasm.mjs` (~59 GitHub pandoc releases, ~138 static.crates.io typst-assets, ~249 GitHub pdf.js) | GitHub, crates.io | Node `fetch` | Cold cache only (SHA-pinned, checks `.cache/*` first; CI caches these). Verify's `build:all` uses `--require`, so verify fails offline on a cold cache. | Mostly fine. Document pre-seeding with `--from-wasm`, `--from-crate` and `--from-pdfjs`. |
| 7 (likely) | `hub-client/package.json` `build:sandboxed` / `postinstall`: `npm install --silent` in `quarto-hub-sandboxed-preview` | `registry.npmjs.org` (audit) | npm defaults; no `.npmrc` sets `audit=false` | Verify step 7. Inferred from npm's defaults, not observed. | `npm ci --offline --no-audit --no-fund`, or add an `.npmrc`. |
| 8 | Marimo engine fixture `crates/quarto-core/tests/fixtures/extensions/marimo/_extensions/marimo/marimo-engine.js` ~325 (`uv run --with marimo`). Callers: `crates/quarto-core/tests/integration/marimo_engine_e2e.rs`, `crates/quarto/tests/integration/execute_env_cli_e2e.rs` (`marimo_cells_see_the_execute_environment`), `engine-capture-splice-marimo.spec.ts` | PyPI via uv | uv resolving marimo | When `node` and `uv` are on PATH; network only on a cold uv cache | `UV_OFFLINE=1` once the cache is seeded, or a pinned pre-built environment. |
| gated | `crates/quarto-core/tests/integration/julia_engine_e2e.rs` ~15-20 (`ensure_environment.jl`) | Julia package registry | QuartoNotebookRunner setup | Skipped unless the environment is already set up; not checked whether a warm depot still contacts the registry | `JULIA_PKG_OFFLINE=true` |

**Lower confidence, not checked spec by spec:** Playwright specs that load
rendered HTML in a real browser fetch whatever CDN URLs the page contains,
e.g. MathJax/KaTeX from `cdn.jsdelivr.net` (`crates/quarto-core/src/stage/stages/math_js.rs`),
Google Fonts `@import` lines in Bootstrap themes, and YouTube iframes. The
nightly hub-client smoke-all run (`hub-client/playwright.smoke-all.config.ts`)
is the most likely to hit them. A context-level route that aborts and logs
every non-loopback request would both find and stop these.

## Typst `@preview` packages: no issue

"Skipping … (cached)" comes from typst-gather. Each render gets a fresh
temp package cache (`typst_compile.rs` ~114-143), filled first from the
packages stored in the repo (fontawesome 0.5.0, marginalia 0.3.1,
octique 0.1.1, orange-book 0.7.1, showybox 2.0.4, theorion 0.4.1). Every
`@preview` import in smoke-all fixtures is in that set, and
`test_vendored_packages_cover_orange_book_template_imports` asserts
`downloaded == 0`. A *new* package that isn't stored in the repo would be
downloaded on every render.

Out-of-date comments that still say a network fetch happens:
`crates/quarto-core/tests/integration/book_refactor_guard.rs` ~22-23,
`crates/quarto/tests/integration/preview_static_e2e.rs` ~890.

## Checked: these looked suspicious but don't touch the network

- `crates/quarto-core/tests/integration/pandoc_remote_images.rs`: uses the `ScriptedNet` fake runtime.
- `crates/quarto-core/tests/integration/pandoc_resource_refs.rs`: its stages exclude `PrefetchRemoteImagesStage`.
- `typst_google_fonts.rs` unit tests: they pass in fake fetch closures.
- `crates/quarto/tests/integration/{add,use_brand,archive_server}.rs`, `crates/quarto-source-fetch/tests/integration/network.rs`, and the `native.rs` `fetch_url` tests: fakes or `127.0.0.1:0` servers.
- `crates/quarto-publish/tests/gh_pages_e2e.rs`: mocked host.
- `crates/quarto-preview/tests/**` and the quarto-hub auth tests: loopback or a local JWKS mock.
- `#[ignore]` tests that need the network (fine as is): `bootstrap_sh.rs` ~1315/1331, `quarto-hub-provider/tests/integration/sync_probe.rs` (4 tests), `julia_engine_e2e.rs` ~1139.
- smoke-all `https://` links (example.com, doi.org, orcid, quarto.org, …): hrefs or assertion text only. The YouTube shortcode fixtures are HTML and only emit an iframe. No smoke-all fixture uses a remote bibliography, CSL, include or `embed-resources`. The R/Python fixtures use bundled datasets.
- hub-client `smokeAll.wasm.test.ts` (JSDOM doesn't load resources), and the wasm-js-bridge `fetch.test.ts`, `pandocRequest.wasm.test.ts` and typst-host `packages.test.ts` (all stub `fetch`). The Playwright harness specs route their external hosts.

## Pieces worth reusing

- `smoke_all_remote.rs`: the loopback proxy (http only).
- `crates/quarto-core/tests/integration/pandoc_typst_compile.rs` ~196-197 sets `HTTP_PROXY`/`HTTPS_PROXY=http://127.0.0.1:1` so any network fallback fails fast. Doing the same for `https_proxy` in `smoke_all` would catch regressions, but it will turn finding 1 red until that's fixed. Consider making it the last step, as a guard.
- `ScriptedNet` in `pandoc_remote_images.rs`.
- The fetch-closure and `RetrySchedule` parameters on `stage_brand_fonts`.
- Playwright route stubs: `fakeRegistry` in `hub-client/e2e/typst-worker.harness.spec.ts`, `interceptMonacoCdn` in `projectFactory.ts`.
- `crates/xtask/src/docs_offline_check.rs`: extracts external URLs from HTML/CSS; could be adapted to audit rendered fixture output.

## Suggested order

1. Finding 1 (runs on every verify; biggest flakiness risk).
2. A fail-fast `https_proxy` guard in `smoke_all`, so new network use shows up immediately.
3. Findings 2–5 (small, independent).
4. Findings 6–8: document cache pre-seeding and offline variables.

Empirical check worth doing: run `cargo xtask verify` under macOS
`sandbox-exec` with outbound traffic denied except loopback, to find
anything this static audit missed.
