---
title: 'Restore the hub auth gate and add a hosted local editor'
date: 2026-12-04
description: 'Restores the authenticated hub gate and adds a public static editor with browser storage and Pandoc/Typst WASM conversion.'
status: approved
---

## Overview

When authentication is configured, require authentication before mounting any project home, editor, collection, or collaboration state. Signed-out share and collection invites show only their sign-in landing. Remove the “continue offline” path from the authenticated hub.

Add a separate local editor delivered as a **public static website**, not a q2 command. A visitor opens `https://try.quarto.org/` in desktop Chrome/Edge 137+, Firefox 131+, or Safari 18.4+ and can create, import, edit, render, convert, and export a project without installing q2 or contacting an application backend. The first version does not claim mobile-browser support. Projects belong to the browser and use the existing IndexedDB persistence stack. There is no hub, authentication, sync, presence, remote execution, or collaboration in this mode.

Reuse the existing full hub-client browser conversion path: Pandoc WASM handles document import and non-HTML writers, Typst WASM handles PDF, and the existing Rust WASM handles QMD rendering. Share the editor source, UI, services, renderer WASM, sandbox, and common build machinery with `dist-preview-embed`; do not fork them. The final artifacts remain separate because the native embed and hosted editor need different runtime capabilities and payloads. Do not add a q2 CLI flag, loopback listener, or q2-embedded local-editor bundle.

The normal authenticated hub, auth-disabled local-prod hub, and hub-backed `q2 preview --ui editor` remain unchanged.

Use TDD at every phase: add regression/contract tests first, run them against the old code and confirm the expected failures, then implement.

Implementation ends with a locally verified static release candidate retained as a CI artifact. Provisioning `quarto-dev/q2-try`, deploying to `try.quarto.org`, and verifying the public deployment are post-plan follow-up, not completion gates for Phases 0–5. Public documentation and the docs-site CTA also wait for that follow-up so they never advertise an unavailable site.

## Product contract

- **Public entry point:** after the implementation plan, serve `https://try.quarto.org/` through GitHub Pages from the dedicated `quarto-dev/q2-try` repository. Provisioning that repository and hostname and performing the first deployment are post-plan follow-up. Changing the origin later requires users to export and re-import ZIP backups; there is no automatic storage migration.
- **No installation or application backend:** end users need only a supported browser. Rust, Node, WASM tooling, and q2 are CI build tools, never runtime prerequisites. The production site has no `/auth`, `/api`, `/health`, or `/ws` application services.
- **Backend-free does not mean network-free:** static assets may come from the editor and sandbox origins. Typst packages and user-authored remote resources may be fetched directly by the browser when a document requires them. These are static/CDN or user-content requests, not application APIs.
- **No sign-in:** the local-editor artifact never mounts authentication or collaboration state, including at its root provider and alternate HTML entry points. A query parameter must never select local mode or bypass authentication on the ordinary hosted hub.
- **Browser-only projects:** the site reads only files explicitly selected or dropped by the user. It has no current-directory access, disk watching, automatic disk write-back, or server-side project recovery.
- **Portable import/export:** ZIP remains the whole-project portability and rescue mechanism. Document import and generated downloads use the existing browser-side converters and browser file/download APIs.
- **Persistent across visits:** projects, collection metadata, branches, and local identity survive reloads, browser restarts, and static redeployments at the same origin once the relevant save operation has completed. Different origins and browser profiles expose different projects.
- **IndexedDB persistence:** reuse the existing Automerge IndexedDB adapter and hub metadata database on the dedicated origin, and store local-mode branch documents and metadata in IndexedDB as well.
- **Storage limitations remain explicit:** clearing site data, private browsing, quota exhaustion, browser eviction, or changing origins can make projects unavailable. ZIP export is the portable backup. Large or binary-heavy projects are not a goal even though the existing importer accepts source files up to 25 MiB.
- **No automatic migration:** existing hub data on other origins is neither deleted nor copied into the local editor. The dedicated origin provides database isolation without a new local-specific namespace.
- **Single-tab:** a second tab cannot independently overwrite the same local workspace documents or metadata.
- **Untrusted-content isolation:** the production editor and sandboxed renderer must have different origins. Hosting both under `quarto-dev.github.io` paths does not satisfy this requirement.

## Supported conversion contract

The hosted editor supports this conversion matrix:

| Operation | Formats | Browser implementation |
|---|---|---|
| Whole-project import/export | ZIP | Existing project ZIP services |
| Document import to QMD plus media | DOCX, ODT, RTF, EPUB, PPTX | Existing Pandoc WASM import worker and transactional import pipeline |
| Active-document or chapter export | DOCX, ODT, PPTX, EPUB | Existing Rust Pandoc-request pipeline plus Pandoc WASM writer worker |
| Source export | Typst source | Existing Pandoc WASM Typst writer |
| PDF export and PDF preview | PDF through Typst | Pandoc WASM Typst writer, Typst WASM compiler, and pdf.js viewer |
| Live document preview | Default/`html`, `q2-preview`, `revealjs`, `q2-dashboard`, and `q2-slides` | Existing `wasm-quarto-hub-client` renderer and cross-origin sandboxed preview |

RTF is import-only. DOCX, ODT, and PPTX export the active document or chapter; EPUB, Typst source, and Typst PDF additionally expose the existing whole-book versus chapter choice. ZIP is the only whole-project export for the other formats.

PDF is generated through Typst, not LaTeX. `format: pdf` and `format: latex` are unsupported. `format: typst` with default output or `output-ext: pdf` selects Typst-generated PDF preview/export; `output-ext: typ` or `typst` selects Typst source. This plan does not claim arbitrary Pandoc input/output formats.

Local preview routes every supported format through `Q2SandboxedPreviewIframe`. `q2-debug`, `q2-html-render`, and resolver-class-`preview` full-DOM/extension formats show an unsupported-format pane; local mode never mounts `MorphIframe` or the same-origin `Q2PreviewIframe`.

Import diagnostics, cancellation, transactional file writes, media handling, export warnings, book/chapter selection, unexecuted-cell reporting, and Blob downloads remain part of the user-visible workflow. Conversion runs in Web Workers and loads large converter assets on demand. No operation may silently fall back to a native `/api/preview/*` request.

## Current implementation constraints

### Authentication

- `hub-client/src/App.tsx` derives `AUTH_ENABLED` from `VITE_GOOGLE_CLIENT_ID`, with an E2E override.
- Signed-out non-invite users can currently reach the local app. First-run users see `LoginScreen`, but `onContinueOffline` sets `continuedOffline` and allows local root creation (`App.tsx`, `components/auth/LoginScreen.tsx`, `hooks/useAutoEstablishRoot.ts`).
- Returning users with an existing project set fall through to `ProjectsHome`/`ProjectSelector` without authenticating.
- `services/syncGate.ts`, `network: 'none'`, local author resolution, and live collection adapter attach/detach implement the signed-out local-only mode.
- Some hooks run before the signed-out early return. A render-only `if (!auth) return <LoginScreen />` would hide the app but would not put the gate in front of all project/sync initialization.

### Preview and browser conversion

- `q2 preview --ui editor` builds a `PreviewConfig`, temporary hub data directory, `StorageManager`, hub configuration, filesystem watcher, engine/capture tasks, `/auth/*`, `/api/*`, `/health`, and `/ws`. This mode stays hub-backed.
- `hub-client/dist-preview-embed` is deliberately built with auth disabled, PWA disabled, memory storage, native preview services enabled, and `VITE_PANDOC_WASM=0`. Its build prunes Pandoc, Typst, and pdf.js payloads. Its runtime policy cannot be reused for the hosted editor, but its source and common build machinery remain shared.
- The ordinary hub-client build already selects browser conversion when not in preview-embed mode. `importService.ts`, `downloadService.ts`, and `PdfPreviewPane.tsx` select native runners only for `VITE_PREVIEW_EMBED=1`; otherwise they use the existing Pandoc/Typst workers.
- Existing browser import supports DOCX, ODT, RTF, EPUB, and PPTX. Existing downloads support DOCX, ODT, PPTX, EPUB, Typst source, and Typst-generated PDF. These capabilities need integration and static-artifact coverage in this plan, plus production deployment coverage in the follow-up, not new conversion engines.
- `resources/pandoc-wasm.json`, `resources/typst-wasm.json`, and `resources/pdfjs-viewer.json` pin the converter/viewer assets. `npm run build:all -w hub-client` already fetches/builds them into the static `hub-client/dist` tree.
- `hub-client/vite.config.ts` uses relative asset URLs and hash-based application routes, which are suitable for static hosting. The full build includes the PWA and runtime caches; the preview embed disables them.
- The existing hosted sandbox at `https://quarto-dev.github.io/q2-sandbox/` is static and suitable only when the editor is on a different origin. The bundled same-origin fallback is useful for development but is not a hostile-document security boundary.

## Target mode matrix

| Mode | Client gate | Repository storage | Conversion | Network/server behavior |
|---|---|---|---|---|
| Hosted hub with OIDC | Full auth gate before workspace mounts | Existing IndexedDB | Existing browser WASM | WebSocket only after auth; existing authenticated hub |
| Auth-disabled local-prod hub | No OIDC gate, as today | Existing IndexedDB | Existing browser WASM | Existing WebSocket hub |
| Normal `q2 preview --ui editor` | No OIDC gate, as today | Existing in-memory ephemeral storage | Existing native preview services | Existing ephemeral hub and disk policy |
| Hosted local editor | No sign-in UI and no auth calls | Existing IndexedDB for projects/metadata plus IndexedDB branch storage | Browser Pandoc/Typst/pdf.js/WASM | Static editor and sandbox hosting; no application backend or collaboration |

Local mode is selected by a dedicated compile-time build flag and deployed only to the dedicated static origin. Ordinary hub and preview builds ignore any `editorMode` query parameter.

## Architecture

### 1. Separate mode dispatch, authentication, and the workspace

Refactor the root entry point into `hub-client/src/App.tsx` as the mode dispatcher, `hub-client/src/components/auth/AuthenticatedHubGate.tsx` as the authenticated gate, and `hub-client/src/Workspace.tsx` as the shared workspace:

1. **Mode dispatcher**
   - Add `services/editorRuntime.ts` with the discriminated union `hub-authenticated | hub-unauthenticated | preview-embed | local-editor`. Preserve the existing mock-OIDC `VITE_E2E`/`__QUARTO_TEST_AUTH_ENABLED__` override when selecting authenticated-hub behavior; local production sanitizes both inputs.
   - Hosted-local mode requires the dedicated `VITE_LOCAL_EDITOR=1` build. It needs no query parameter and boots only at `/` in production.
   - `VITE_LOCAL_EDITOR` and `VITE_PREVIEW_EMBED` are mutually exclusive. A build defining both must fail rather than guess which storage/conversion policy applies.
   - A production hub build has no local override and always applies its auth policy.
   - Select root providers in `main.tsx`, not only inside `App`. Mount Google/authentication providers and run pre-auth hash save/restore only for the authenticated hub; hosted-local mounts neither. Theme, PWA updates, and the update toast remain shared.

2. **Authenticated hub gate**
   - Own `useAuth`, loading, auth-error/session-expiry display, and signed-out invite landings.
   - While auth is resolving, render only the loading indicator.
   - When signed out, render only `LoginScreen`, or the existing signed-out `InviteLanding` for share/collection invites. There is no offline CTA and no project workspace.
   - Mount the workspace only after authentication succeeds. Consequently `useCollectionSets`, project creation/opening, preview-session hooks, and repository construction cannot run behind the login screen.
   - On sign-out or session loss, synchronously prevent new work, cancel pending project opens and collection initialization, disconnect project and collection adapters, and unmount the workspace. Do not rely on effect cleanup happening after the login gate commits; keep a teardown state in place until asynchronous cleanup finishes.
   - Preserve the current pre-auth invite hash save/restore flow in the authenticated-hub branch.

3. **Shared workspace**
   - Contain the existing project home/editor state machine, receiving an explicit session/runtime description instead of calling `useAuth` itself.
   - Handle authenticated-hub, auth-disabled-hub, normal ephemeral-preview, and hosted-local configurations.
   - Keep the existing normal-preview share-route boot and reload recovery unchanged.

Remove `continuedOffline`, `setupAwaitsLandingChoice`, and `LoginScreen.onContinueOffline`, plus the associated strings and tests. Remove the optional-auth `syncGate` and live attach/detach behavior: authenticated workspaces always use WebSocket, local workspaces always use `network: 'none'`, and no signed-out hub workspace remains. Preserve stable local-author resolution for auth-disabled hubs and local mode.

### 2. Use explicit runtime and repository capabilities

Supply the `editorRuntime.ts` discriminated union near the workspace root and make it available to the components that need it. Every variant explicitly defines:

- `collaboration`: whether WebSocket, invites, sharing, remote execution, and connection UI are enabled.
- `serverApis`: explicit per-service booleans for `/auth/*`, `/api/preview/*`, `/health`, execution, and server diagnostics. Every local flag is false. Runner selection remains independent and uses only `isPreviewEmbed()`, so these flags cannot select native conversion.
- `presence`: whether presence is enabled independently of repository networking.
- `persistence`: `indexeddb` or `memory`, including the corresponding status UI; hosted-local always selects `indexeddb`.
- `repositoryPolicy`: a fresh storage-adapter factory, network mode, and server/sentinel applied to every repository operation. Do not share one adapter instance across repositories.
- `sandboxUrl`: the explicit static renderer origin for the deployed artifact.

Existing test/caller defaults map to explicit hub or preview variants; local mode has no implicit fallback. Local mode is the restrictive no-backend configuration, but conversion remains enabled. Do not add a second conversion-policy flag: the existing `isPreviewEmbed()` runner-selection seam remains the single source of truth.

Use the runtime value to:

- Extend the existing `repoStorageAdapter()` selection seam rather than adding a parallel factory. Route every project open/create and project-set repository through the policy, including example seeding, import, duplicate, ZIP export, and peek-refresh background connections. Local mode always uses the existing IndexedDB adapter and `network: 'none'`; normal preview remains memory; ordinary hub mode remains IndexedDB.
- Use exactly `local://browser` for local project/collection metadata and as the sanitized local build's default server value. Never resolve it as a WebSocket URL; `network: 'none'`, not the sentinel alone, prevents network adapter construction.
- Create the local root collection automatically without examples seeding, invites, legacy collection migration, migration from hub IndexedDB, or server setup.
- Skip `useAuth`, `usePreviewSession`, the ephemeral health watchdog, auth probes, session keepalive, execution channels, and disconnected-collection `/auth/me` classification in local mode. Hooks that must remain in the component order get an explicit `enabled` argument and return without fetching.
- Use `ProjectsHome`, never `ProjectSelector`, for local home and retain `#/p/...` project/editor routes. Hide the classic-UI switch. Redirect share, collection-join, project-set-link, classic-UI, development, and debug routes to `#/`.
- Disable presence rather than merely relying on a network-less repo having no peers.
- Hide share/copy-link/open-in-new-tab actions, collection subscription/invite UI, executor controls, connection dialogs, remote-user displays, sync badges, and debug/server-inspector paths. Compile out the `localStorage.quartoDebug` gate in local mode and test with that flag pre-set. Exclude `debug.html`, `q2-debug.html`, `q2-preview.html`, `q2-raw.html`, and `q2-sandboxed-preview/` from both build inputs and copied public files so direct navigation cannot mount an application.
- Replace sync status with local persistence status and a clear “stored in this browser” explanation.
- Keep Monaco, file/folder operations, comments/branches, attribution, browser WASM rendering, ZIP import/export, document import, Download As, and PDF preview working.

### 3. Select and prove the existing browser conversion path

Do not build a second editor or conversion stack and do not emulate native endpoints.

- Share the workspace components, import/download controls, conversion services, document model, renderer WASM, and sandbox with the preview embed. Native and browser conversion are interchangeable runner implementations behind the existing service seams, not separate UI implementations.
- Build hosted-local with `VITE_PREVIEW_EMBED=0` and Pandoc WASM enabled. Keep import, download, and PDF preview on their existing `isPreviewEmbed()` selection path, with build validation and contract tests proving that hosted-local can never construct native runners.
- Reuse `hub-client/src/pandoc/importService.ts`, `downloadService.ts`, `pandocService.ts`, the Typst worker, and the existing `@quarto/pandoc-host`/`@quarto/typst-host` packages.
- Enable the existing `ImportControl`, `ImportDialog`, `DownloadAsControl`, and `PdfPreviewPane` in local mode. Native import/render/PDF controls and server captures/diagnostics remain disabled.
- Ship the pinned Pandoc, Typst, font, and pdf.js static assets in the hosted artifact. Preserve checksum verification, lazy loading, caching, progress, cancellation, worker termination, and actionable browser-compatibility errors.
- Preserve the existing import size/media limits and diagnostics. If persistence fails after import or conversion, retain the bytes in a rescue view offering ZIP and applicable current-document downloads. Do not return to an empty home or report the project as saved. Bootstrap failures before any project loads instead show the actionable storage error.
- Document that code cells are not executed in this mode. Use existing cached results and unexecuted-cell reporting; there is no remote executor.
- Exercise the full conversion matrix in real-browser tests. Unit tests alone do not establish that the deployed static artifact can convert files.

### 4. Reuse IndexedDB with explicit durability, health, and reclamation

Persist project/collection documents, project metadata and identity, and branch data in IndexedDB. Reuse the Automerge database and the existing `quarto-hub` metadata database on the dedicated origin, which provides storage isolation without a local-specific namespace.

1. **Automerge project and collection documents**
   - Reuse `IndexedDBStorageAdapter` through the existing `repoStorageAdapter()` seam. Add a tracking/reporting decorator around that adapter rather than implementing storage semantics. Its `whenIdle()` tracks every queued/debounced adapter write and deletion.
   - Reuse `ConnectOptions.storageAdapter` and add `storageAdapter?: StorageAdapterInterface` to `CreateProjectOptions` with the same precedence as `connect`, so `createNewProject` uses the same decorated adapter as project opening.
   - Fail local initialization when IndexedDB is unavailable. Never use `buildStorageAdapter()`'s environment-based memory fallback in local mode, and never silently recover from open/load failures with an empty in-memory repository.
   - Add no storage-event listener or BroadcastChannel: local mode must not become a multi-tab collaboration mechanism.

2. **Project metadata, collection pointers, and local identity**
   - Keep the existing `getDb()` path and real `quarto-hub` database, including its schema migrations, store/index semantics, transactions, and tombstone reconciliation. `VITE_EPHEMERAL_STORAGE=0` selects this path automatically; leave `memoryDb.ts` exclusively to ephemeral preview.
   - Await each readwrite transaction's `tx.done`, not only its individual `put()`/`delete()` requests, before reporting metadata or branch writes as saved.
   - Ephemeral preview continues to use `createMemoryHubDatabase`; ordinary hub behavior remains unchanged.
   - Corrupt, unsupported-version, unavailable, or quota-failed storage must produce an actionable error. Never silently start with an empty database or fall back to memory. Catch bootstrap/identity-load failures outside the identity-loading gate so they render an error rather than a permanent spinner.

3. **Branch documents and metadata**
   - Add `branchMetadata` and `branchDocuments` object stores to the existing `quarto-hub` database through its next schema migration. Store branch documents directly as `Uint8Array` bytes; do not create a third local-specific database.
   - Open/create and preload all local branch records before branch consumers mount, never clearing existing records. Preserve the synchronous branch-service consumer facade with an in-memory cache and a tracked write-through IndexedDB queue. Route load/save/remove failures through the persistence reporter.
   - Do not migrate branch data from other modes or origins. Ordinary hub and ephemeral-preview branches retain their existing localStorage behavior in this plan.

4. **Persistence health**
   - Add a reporter/subscription shared by the decorated Automerge adapter, metadata database operations, and IndexedDB branch stores. Route repository load/decode/unavailable failures into it as well as adapter exceptions, because Automerge can fail after the adapter has returned bytes.
   - Surface load/save/remove failures in a sticky local-persistence error UI. Explain that recent changes may not survive reload and keep ZIP/document rescue available while the bytes remain in memory.
   - Never show a green/saved state after a failed write or clear the warning after an unrelated successful key write. Clear it only after a successful workspace reload/reopen verifies durable state.
   - Document IndexedDB quota, eviction, private-browsing, transaction, and browser-policy limitations.

5. **Durability and reclamation**
   - Expose sync-client `flush()` and local-only `disconnect({ flush: true })`; do not use `shutdown()`, which intentionally swallows flush errors. Implement the Automerge barrier as decorated-adapter `whenIdle()` → `Repo.flush()` → decorated-adapter `whenIdle()`. Any edit arriving during that sequence keeps the status dirty. Add `projectSetService.flush()` for root/collection repositories, which the per-project sync-client flush cannot reach.
   - Await the applicable project or project-set barrier before every local create/import/save completion and every local disconnect/reopen. Ordinary-edit saved status therefore reflects completed IndexedDB transactions rather than pending debounced saves. Metadata and branch barriers end at their readwrite `tx.done`.
   - Test immediate reload/reopen after every awaited create/import/save and disconnect. Timer advancement and arbitrary waits do not count as durability barriers.
   - Add a local-only reclamation service for file deletion and project removal. Snapshot index/file/capture IDs, remove their references, flush, recheck every remaining index and capture sidecar for shared IDs, then call Automerge `removeRange()` only for newly unreferenced documents and delete their associated branch records/metadata. Reclamation failures leave recoverable orphaned bytes and raise the sticky reporter; they never delete referenced data.
   - Label local project removal **“Delete from this browser”** and warn that it is irreversible without a ZIP backup. Leave hub project-removal semantics unchanged.

### 5. Prevent independent tabs from overwriting local projects

Add a local-editor lock at the workspace boundary using the Web Locks API:

- Hold the origin-scoped lock named `q2-local-editor` for the entire local workspace lifetime. Locking the whole workspace also protects collection pointers and metadata, not just the open document.
- Acquire it with `ifAvailable: true` before constructing any local repository, reading identity, or constructing a metadata facade. A normal exclusive request would wait instead of providing the required second-tab refusal screen.
- Keep the request callback open for the workspace lifetime, abort pending acquisition on cleanup, release the held callback on unmount, and handle request rejection. Cover React StrictMode mount/cleanup/remount behavior.
- If the lock is already held, show an explanatory screen and mount no editor/repository in the second tab.
- If Web Locks is unavailable, fail closed with an unsupported-browser message rather than risking silent last-writer-wins data loss.
- Hide local-mode “open in new tab” actions. ZIP export remains the way to move content elsewhere.

### 6. Build a dedicated static artifact and prepare its deployment

Add `scripts/build-hub-client-profiles.mjs` and the hub-client scripts `build:local-editor`, `build:preview-embed`, and aggregate `build:editor-profiles`. The local profile produces `dist-local-editor/`; ordinary `build` and `build:all` remain unchanged.

- The profile helper owns sanitized environment, HTML entries, output directory, asset inclusion, and post-processing. It shares the Rust renderer-WASM, sandbox, TypeScript, and Vite implementation across profiles rather than copying it.
- Standalone profile builds always run their prerequisites. `build:editor-profiles` runs renderer WASM, sandbox, and `tsc -b` once for all requested profiles, runs the required Pandoc fetch once when local-editor is included, then runs per-profile Vite/post-processing. Local builds run `fetch-pandoc-wasm.mjs --require` and `check-sw-precache.mjs dist-local-editor`.
- Set `VITE_LOCAL_EDITOR=1`, `VITE_PREVIEW_EMBED=0`, `VITE_EPHEMERAL_STORAGE=0`, `VITE_GOOGLE_CLIENT_ID=`, `VITE_E2E=`, `VITE_DISABLE_PWA=`, `VITE_PANDOC_WASM=1`, and `VITE_DEFAULT_SYNC_SERVER=local://browser`. Set the Vite base explicitly to the existing relative value and reject inherited base-path overrides. Enable the PWA on the stable production origin.
- Keep preview-only pruning and precompression as profile steps. `cargo xtask build-hub-client-embed` remains the sole preview `build-info.json` stamp writer; a direct npm preview build has identical payload/post-processing but no stamp, and artifact tests account for that explicitly. Nothing under `crates/quarto-preview` or the q2 binary consumes the hosted artifact.
- Verify that `dist-local-editor/` contains the renderer WASM, workers, Pandoc/Typst payloads, fonts, pdf.js, and service worker. Its only HTML applications are `index.html` and `pdfjs/web/viewer.html`; omit `debug.html`, `q2-debug.html`, `q2-preview.html`, `q2-raw.html`, and `q2-sandboxed-preview/` from build inputs and copied public files. The artifact must contain no external sync-server, OIDC, E2E, or native-preview configuration; the `local://browser` sentinel is required. Retain the same-origin sandbox fallback only in development.
- Include `.nojekyll`, a `CNAME` file containing `try.quarto.org`, and `q2-source.json` recording the full q2 SHA, build time, sandbox URL, and sandbox SHA. Use the existing relative Vite base and hash routes so no SPA rewrite rule or application server is required.
- During implementation, add only the build/test/upload workflow `.github/workflows/build-local-editor.yml`. Use Node 24 and `npm ci`, build on pull requests and `main` for every client, conversion, WASM, resource, sandbox, or workflow input, and retain each workflow artifact for 90 days. This workflow has no deployment job or deployment credential, so merging it cannot publish the site.
- Configure `VITE_Q2_SANDBOXED_PREVIEW_URL=https://quarto-dev.github.io/q2-sandbox/` for the production release candidate. For pull requests and local E2E, serve the freshly built editor at `http://127.0.0.1:5180/` and sandbox at `http://127.0.0.1:5181/`; the test build differs from production only in that sandbox URL. Keep PWA enabled and `VITE_E2E` empty.
- Keep `deploy-q2-sandbox.yml` as the sole sandbox deployer. Implementation builds and smoke-tests the backward-compatible origin-checking sandbox locally. The post-plan follow-up deploys that sandbox first, smokes it, and then deploys the editor through a new `deploy-local-editor.yml`. Future incompatible protocol changes require a new versioned sandbox URL; never replace the stable URL with an incompatible version.
- Prepare a reusable post-deploy browser smoke specification during implementation and exercise it against the local two-origin artifact. Run it against `https://try.quarto.org/` only in the post-plan follow-up. The local static-server test does not prove DNS, HTTPS, MIME, caching, WASM `Content-Encoding`/transfer size, or production asset delivery.
- GitHub Pages has no configurable compression setting. Gzipped `application/wasm`, correct MIME, and reduced transfer size are failing post-plan release gates; `.gz` sibling files and the `vite preview` compression middleware do not prove production compression.

### 7. Make the network and trust boundaries explicit

- The local editor constructs no WebSocket/network sync adapter and issues no `/auth`, `/api`, `/health`, native-render, execution, or collaboration requests.
- Permit static GET/HEAD requests to the editor origin and the configured sandbox origin. Document and test the existing `fonts.googleapis.com` and `fonts.gstatic.com` static CDN requests. Permit Typst package requests to `packages.typst.org` only when required by the document, and direct user-authored remote-resource requests under their actual implemented fetch paths; do not claim a universal credential/URL/size/timeout policy where those paths differ.
- Do not describe the product as fully offline on first visit. Cached repeat visits may work through the existing PWA, but offline conversion still depends on the required converter assets being cached. Pdf.js is currently excluded from precache and the cross-origin sandbox does not cache its application files, so offline app-shell/converter success does not imply offline PDF viewing or preview; test and document those boundaries separately.
- The production sandbox origin is `https://quarto-dev.github.io`, distinct from `https://try.quarto.org`. Every editor listener requires both the exact iframe `contentWindow` and `sandboxTargetOrigin()`. On the first sandbox message whose `source === window.parent`, pin `event.origin`; reject every later message with a different source or origin, and use the pinned origin for VFS and renderer replies. Only the data-free initial `IFRAME_READY` message may use `*`. Test wrong-origin and navigated-frame messages as well as IndexedDB isolation.
- Keep static asset caching and service-worker updates from clearing or namespacing away local persistence. Test an artifact upgrade at the same origin with an existing project.

## Implementation phases

### Phase 0 — Setup and characterization

Tracking: epic `bd-l59j21uc`; phases 0–5 are `bd-wajdpj18`, `bd-0eowazoz`, `bd-r4iiwxif`, `bd-glml18js`, `bd-0rw6p0la`, and `bd-fu7ijuak`.

- [x] Create a braid epic with phase child strands, link the plan, and record the IndexedDB persistence contract.
- [x] Run `npm ci` from the repository root.
- [x] Add focused failing tests for the current signed-out workspace bypass and the absence of a dedicated hosted-local build/runtime.
- [x] Capture controls: existing browser import/download/PDF tests, ordinary hub behavior, and a normal `q2 preview --ui editor` smoke run must remain valid throughout.
- [x] Record the target production URL and separate sandbox origin in the epic so deployment cannot silently drift to a same-origin Pages path.

Phase 0 baseline, 2026-12-04:

- The signed-out connected-workspace contract fails with `projects-home-stub` visible instead of `login-screen-stub`. The local-runtime contract fails because `services/editorRuntime.ts` is absent, and the build-profile contract fails because `build:local-editor` is absent. These remain intentional red gates for Phases 1, 3, and 4.
- Controls passed: 1,806 hub-client unit tests with the three red-contract files excluded; 245 hub-client integration tests; 44 real-WASM conversion tests; 95 q2-preview-spa unit tests; 8 ordinary-hub Chromium tests; 4 Chromium DOCX/PDF conversion tests; and 3 quarto-preview server tests. Both TypeScript controls, the repository lint, and the hub-client CSS lint also passed.
- The real editor smoke was `./node_modules/.bin/playwright test --config=q2-preview-spa/playwright.config.ts e2e/embed-import.spec.ts --project=embed --workers=1 --grep "a docx with an image"`, with the official Pandoc 3.13 macOS package's `usr/local/bin` prepended to `PATH`. It passed and inspected the imported QMD, editor text, and `basic-docx_media/` image. The system Pandoc 3.12.1 was first rejected correctly with `Q-20-2` because q2 requires 3.13; the official package was unpacked locally rather than changing the system installation.

### Phase 1 — Restore the authenticated hub gate

**Write first and confirm failing:**

- [x] Extend `hub-client/src/App.test.tsx`: signed-out users with an existing/connected project set see only the login gate; home/editor/collection setup/connect calls are absent; the offline CTA is absent; authenticated and auth-disabled controls still reach the workspace.
- [x] Add signed-out share and collection-invite cases proving that only the sign-in landing is available and no workspace mounts.
- [x] Add session-loss coverage for both an open workspace and pending project-open/collection-initialization operations. Prove project and collection adapters disconnect before the gate returns and late promises cannot recreate repositories or transport.
- [x] Update `components/auth/LoginScreen.test.tsx` to pin the absence of `continue-offline`.
- [x] Add `e2e-author/auth-gate.spec.ts` using the existing real hub + mock OIDC stack: no cookie yields the login screen, no continue-offline control, no home/editor, and no `/ws`; a valid session cookie admits the workspace.

**Implement:**

- [x] Add the mode dispatcher/authenticated gate/shared workspace separation described above, including authenticated-only root providers and pre-auth hash handling.
- [x] Add explicit collection cleanup plus cancellation/generation guards for pending project and collection initialization; do not rely on component unmount alone.
- [x] Remove the offline CTA, `continuedOffline`, delayed-root landing logic, optional-auth `syncGate`, and signed-out hub UI branches.
- [x] Keep auth-disabled local-prod and normal preview behavior unchanged.
- [x] Update shared sign-in/sync components so signed-out optional-auth copy is no longer presented as a supported hub state.

**Verify and commit:**

- [x] Run the focused Vitest and auth E2E tests and `npm run typecheck -w hub-client`.
- [x] At the clean boundary, complete the pre-commit review, run the required workspace tests, commit, and add the mandatory `hub-client/changelog.md` hash follow-up commit. Do not push without approval.

### Phase 2 — Prove IndexedDB durability, health, and reclamation

**Write first and confirm failing:**

- [x] Add `services/indexedDbPersistence.test.ts` covering the tracking/reporting decorator around the real `IndexedDBStorageAdapter`: binary project/collection round trips, range operations, fresh-adapter reload, `whenIdle()` across queued/debounced writes, load/save/remove failures, unavailable IndexedDB, and quota exceptions. Exercise malformed Automerge bytes through a real `Repo`, not only adapter rejection, and prove local mode never selects the environment-based memory fallback.
- [x] Extend the existing hub-database migration and consumer tests to cover the real IndexedDB path for projects, pointer arrays, identity, index ordering and `getKey()`, transactional deletion and `tx.done`, tombstone reconciliation, reopen, schema upgrade, and failed operations; leave the ephemeral memory facade unchanged.
- [x] Extend sync-client creation/open option tests to prove the decorated caller-supplied IndexedDB adapter is used with the same precedence as `connect`, and `network: 'none'` constructs no WebSocket adapter for both creation and opening.
- [x] Add durability tests for `whenIdle()` → `Repo.flush()` → `whenIdle()`, `projectSetService.flush()`, and `disconnect({ flush: true })`. Prove awaited create/import/save/disconnect preserves all reported-saved changes on immediate reload/reopen, edits arriving during the barrier remain dirty, and flush failures reject and reach the persistence reporter. Timer advancement and arbitrary waits are prohibited as substitutes.
- [x] Extend `branchService.test.ts` for the `quarto-hub` `branchMetadata`/`branchDocuments` stores: schema upgrade without clearing records, binary round trips, metadata ordering, preload plus synchronous reads, tracked write-through and `tx.done`, reload, corruption/quota/security failures, deletion, unchanged hub/preview localStorage behavior, and no cross-mode/origin migration.
- [x] Add local file-deletion and “Delete from this browser” tests covering shared IDs, the post-flush reference recheck, branch/capture reclamation, recoverable orphaned bytes after reclamation failure, and the unchanged hub removal semantics.
- [x] Add controls proving normal hub IndexedDB and ephemeral-preview memory selections are unchanged outside local mode.
- [x] Add review-driven regressions for late project/collection/branch edits during disconnect, superseded VFS cleanup, cross-project branch selection, sticky save failures, and branch metadata/reclamation integrity.

**Implement:**

- [x] Add the tracking/reporting decorator and its `whenIdle()`, the shared persistence reporter, and `CreateProjectOptions.storageAdapter` parity for creation/opening; do not add another project-storage engine.
- [x] Keep the existing real `getDb()`/`quarto-hub` migration path for local metadata and add its branch stores, preload cache, and tracked write-through queue behind `branchService`.
- [x] Expose the ordered sync-client/project-set flush barriers and local-only flushing disconnect; await them and metadata/branch `tx.done` at every defined durability boundary.
- [x] Implement the reference-safe reclamation service and local “Delete from this browser” flow.
- [x] Make all storage errors fail loudly; add no memory fallback, cross-origin data migration, or silent empty-state recovery.
- [x] Make local teardown flush to stable heads, scope branch selection by document ID, and fail closed without clearing persistence failures or committing later inconsistent branch writes.

**Efficiency follow-up, 2026-12-06:**

- [x] Add failing reclamation tests for one full storage enumeration per graph pass, preserving the independent late-reference recheck and linear reclaimed-file membership checks.
- [x] Add failing bulk branch-cleanup tests for one transaction and document-bounded cursors, preserving unrelated branches and partial-reclamation behavior.
- [x] Add a failing branch-preload test requiring a single key/value cursor rather than parallel full-store arrays.
- [x] Add failing local-save tests proving independent barriers start together and all run when one rejects, while disconnect retains its stable-head ordering.
- [x] Implement the four optimizations and run their focused suites.
- [x] Run hub-client TypeScript and production-build verification.

**Verify and commit:**

- [x] Run the focused hub-client and `@quarto/quarto-sync-client` suites and TypeScript builds.
- [x] Commit at a clean boundary with the required changelog follow-up; do not push.

### Phase 3 — Build the hosted-local workspace and enable conversion

**Write first and confirm failing:**

- [x] Add runtime-mode tests: local selection requires the dedicated build flag; local/preview flags are incompatible; a query parameter cannot bypass the production auth gate; local mode mounts no auth providers or pre-auth hash handling and disables ephemeral-watchdog behavior.
- [x] Add workspace tests proving local create/open/root operations use the existing IndexedDB adapter + `network: 'none'`, the local sentinel, stable local authors, and no auth/preview/health/server calls. Cover example seeding, import, duplicate, ZIP export, peek refresh, and collection repositories so no direct connection bypasses the policy or selects memory storage.
- [x] Add route/component tests proving local home uses `ProjectsHome`, `#/p/...` editor routes work, unsupported routes redirect to `#/`, and sharing, presence, executor, subscription, native-service, debug-server, connection, and classic-UI controls are disabled. Pre-set `localStorage.quartoDebug=1` and prove no debug API installs. Editing, ZIP, document-import, Download As, comments/branches, and PDF controls remain available.
- [x] Add preview-routing tests for default/`html`, `q2-preview`, `revealjs`, `q2-dashboard`, and `q2-slides` through `Q2SandboxedPreviewIframe`; prove `q2-debug`, `q2-html-render`, and resolver-class-`preview` formats show the unsupported-format pane and never mount `MorphIframe` or same-origin `Q2PreviewIframe`.
- [x] Extend import/download/PDF runner-selection tests to prove hosted-local always uses the existing browser WASM path and never constructs native runners, including when Pandoc is lazy-loaded or a conversion fails; assert that no second conversion-policy source is introduced.
- [x] Add lock tests for non-blocking acquisition, immediate second-tab refusal, pending-request cancellation, release on unmount, rejected requests, unsupported Web Locks, and StrictMode remounts.
- [x] Add bootstrap failure tests proving corrupt/unavailable storage produces actionable UI rather than an identity-loading spinner, plus persistence-status tests for successful flushed writes and sticky quota/security errors, including rescuing an in-memory imported/converted document.
- [x] Add sandbox messaging tests for expected source and origin, a parent origin that cannot be rebound, and rejection of wrong-origin or navigated-frame renderer/VFS messages.

**Implement:**

- [x] Wire the runtime/repository capabilities, local root/projects, existing IndexedDB adapter/metadata database, `quarto-hub` branch stores, and lock into the shared workspace and root entry point.
- [x] Route every foreground and background repository operation through the same policy; gate every server-oriented hook, legacy migration, collaboration route, and HTTP error-classification path.
- [x] Keep import, download, and PDF preview on the existing `isPreviewEmbed()` browser conversion path; enable their existing controls and diagnostics without adding a parallel conversion selector.
- [x] Route only the supported preview list through the separate-origin sandbox, render the unsupported-format pane for full-DOM/extension formats, add source/origin validation and parent-origin pinning, and hide unsupported server/collaboration controls and the classic-UI switch.
- [x] Add local persistence, storage-quota, conversion-cache, and unexecuted-cell explanations and error/rescue UI.

**Verify and commit:**

- [x] Run focused Vitest, the existing browser import/download/PDF suites, `npm run test:ci -w hub-client`, and sync-client tests/builds.
- [x] Commit at a clean boundary with the required changelog follow-up; do not push.

Phase 3 verification, 2026-12-06:

- `npm run test:ci -w hub-client` passed 2,024 unit, 258 integration, and 509 real-WASM tests. The sync-client suite passed 229 tests and its build; the preview-runtime suite passed 104 tests and its build. Twenty Chromium import/download tests and two PDF-viewer tests passed. `npm run build:all -w hub-client`, including the service-worker precache check, also passed.
- `cargo fmt --check`, workspace Clippy with warnings denied, `cargo xtask lint`, and the hub-client CSS lint passed. The full Rust workspace suite passed all 20,952 tests using the official Pandoc 3.13 package unpacked into the scratch directory; the system Pandoc 3.12.1 had caused five environment-related book-test failures before that rerun. Changed-file ESLint reported no errors and three existing `Workspace.tsx` dependency warnings. The repository-wide `npm run lint -w hub-client` remains red on its pre-existing baseline of 190 errors, including untouched files.
- The real static-editor smoke used these commands and a Vite static server on `127.0.0.1:5180`, with no q2 binary, hub, or application API:

  ```bash
  VITE_LOCAL_EDITOR=1 VITE_PREVIEW_EMBED=0 VITE_EPHEMERAL_STORAGE=0 \
    VITE_GOOGLE_CLIENT_ID= VITE_E2E= VITE_DISABLE_PWA=1 VITE_PANDOC_WASM=1 \
    VITE_DEFAULT_SYNC_SERVER=local://browser \
    VITE_Q2_SANDBOXED_PREVIEW_URL=q2-sandboxed-preview/index.html \
    npm run build -w hub-client
  node "\$PA_SCRATCH_DIR/local-editor-smoke.mjs"
  ```

  The browser created and edited a project, rendered `# Local smoke` and `Persistent browser text.`, completed the save barrier, and showed the same inspected Monaco and preview content after an immediate reload. IndexedDB contained `automerge`, `quarto-cache`, and `quarto-hub`, with `local://browser` in the hub records. A second tab was refused. There were no `/auth`, `/api`, `/health`, or `/ws` requests, no WebSockets, and no page errors. The screenshot was inspected. The smoke exposed and led to fixes for the Web Locks `signal` + `ifAvailable` incompatibility and VFS clearing before WASM initialization. It used the development same-origin sandbox fallback; the production two-origin artifact and network checks remain Phase 4 work.

### Phase 4 — Produce the static artifact and prove it without q2

**Write first and confirm failing:**

- [x] Add build-profile tests for `scripts/build-hub-client-profiles.mjs`: standalone profiles run prerequisites; `build:editor-profiles` runs WASM/sandbox/`tsc -b` once and the required Pandoc fetch once; ordinary `build`/`build:all` stay unchanged; only sanitized runtime flags, HTML entries, output directories, and profile asset/post-processing differ. Prove only `cargo xtask build-hub-client-embed` writes the preview stamp and direct npm preview output intentionally omits it.
- [x] Add an artifact-contract test requiring `dist-local-editor/` to contain the app, renderer WASM, workers, Pandoc/Typst assets, fonts, pdf.js, and PWA files, with only `index.html` and `pdfjs/web/viewer.html` as HTML applications. Require the local sentinel, `.nojekyll`, `CNAME`, and complete `q2-source.json` metadata, and the absence of external sync/OIDC/E2E/native-preview configuration, debug HTML/chunks, and production same-origin sandbox fallback. Keep the reciprocal `dist-preview-embed` contract: native runners, memory storage, no PWA, and no Pandoc/Typst/pdf.js payload bloat.
- [x] Add `playwright.local-editor.config.ts` and a static-only test server helper serving the freshly built editor at `http://127.0.0.1:5180/` and sandbox at `http://127.0.0.1:5181/`. The harness must not launch q2, a hub, a storage manager, or any application API, and must not use the deployed public sandbox.
- [x] Add `test:e2e:local-editor` as a Playwright-only command against the prebuilt artifact. Wire `build:editor-profiles` followed by that command into the build-only `.github/workflows/build-local-editor.yml` and `cargo xtask verify --e2e` in the same commit. Test the 90-day artifact retention and absence of any deployment job or credential reference.
- [x] Add a reusable post-deploy smoke specification parameterized by editor and sandbox URLs, and confirm it passes against the local two-origin harness. Do not add a test that stays red merely because `try.quarto.org` is not yet provisioned.

**Implement:**

- [x] Add `scripts/build-hub-client-profiles.mjs`, `build:local-editor`, aggregate `build:editor-profiles`, static-artifact checks, and the local-editor Playwright project. Migrate `build:preview-embed` to the helper without forking or changing its output contract.
- [x] Build with the dedicated sanitized runtime flags and full conversion assets; omit auth-capable debug entries and the production sandbox fallback. Include `.nojekyll`, `CNAME`, and `q2-source.json`. Do not modify the q2 CLI or `quarto-preview`.
- [x] Add `.github/workflows/build-local-editor.yml` with build, static-artifact checks, two-origin E2E, and 90-day artifact upload only. Do not provision a deployment secret or add a deployment job.

**Required real-browser coverage:**

Run the full matrix in Chromium. Run smoke plus DOCX import, DOCX/PDF export, PDF viewing, and persistence tests in Firefox and Playwright WebKit. Phase 5 runs the same local static-artifact smoke in real desktop Safari 18.4+ because Playwright WebKit is not Safari; the post-plan follow-up repeats it at the public URL. Browser feature failures retain the actionable converter/bootstrap errors; no mobile support is claimed.

- [x] Open the static site in a fresh browser with no login screen, create a project, edit in Monaco, await the reported save boundary, reload immediately, and inspect the rendered preview.
- [x] Import a ZIP containing `_quarto.yml` and `index.qmd`, then export and inspect the ZIP after an edit.
- [x] Import each supported format—DOCX, ODT, RTF, EPUB, and PPTX—and inspect the resulting QMD/media and rendered output. Reuse checked-in conversion fixtures and add only missing coverage.
- [x] Export DOCX, ODT, PPTX, EPUB, Typst source, and PDF; inspect signatures and internal/text content rather than merely checking that a download event occurred. Exercise EPUB whole-book and chapter-only exports to cover both choices. Open the generated PDF in the existing viewer.
- [x] Cover conversion warnings, cancellation, an unsupported/corrupt input, an offline uncached converter failure, and the documented cached/uncached preview and pdf.js boundaries.
- [x] Assert that durable project/collection Automerge documents and project, pointer, identity, branch-metadata, and branch-document records occupy the expected Automerge database and `quarto-hub` stores. Verify persistence across immediate post-save reload, page close/reopen, browser-context restart, static-server restart at the same origin, a simulated static-artifact upgrade, and an IndexedDB schema migration. Delete files/projects and verify that unreferenced documents and records are reclaimed after reload.
- [x] Assert no `/auth`, `/api`, `/health`, or `/ws` requests and no WebSocket. Permit only the documented editor/sandbox/Google-Fonts/Typst/user-content requests; the baseline fixture must require no Typst package or remote-image fetch.
- [x] Assert the configured sandbox is the freshly built cross-origin artifact, wrong-origin/navigated-frame messages are rejected, no collaboration/native-only controls appear, a pre-set `localStorage.quartoDebug=1` installs no debug API, and direct navigation to every omitted HTML entry cannot mount an application.
- [x] Open a second tab and verify immediate lock refusal and first-tab integrity.
- [x] Simulate a quota failure during import/editing and branch writes and verify the sticky warning plus still-working ZIP/document rescue.
- [x] Run a Chromium IndexedDB performance smoke with 100 edit/compaction cycles, a 5 MiB binary round trip, a 100-document reopen, and a browser-capped quota filled to 90%. Record transaction costs, main-thread long tasks, and reopen timings without imposing a timing gate.

**Verify and commit:**

- [x] Run `npm run build:editor-profiles -w hub-client`, `npm run test:e2e:local-editor -w hub-client`, `cargo nextest run -p quarto-preview --test integration editor_ui`, the ordinary full build, and all focused regression suites. Do not invoke the two profile builds separately in this verification leg.
- [x] Record in the implementation report that the tests served only static files from two origins, that no q2 binary or application backend was launched, and the measured storage-performance results.
- [x] Commit at a clean boundary with the required changelog follow-up; do not push.

Phase 4 verification, 2026-12-07:

- The final verification used these commands, with the official Pandoc 3.13 package supplying the workspace-suite binary:

  ```bash
  Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run build:editor-profiles -w hub-client
  npm run test:e2e:local-editor -w hub-client
  cargo nextest run -p quarto-preview --test integration editor_ui
  npm run build:all -w hub-client
  npm run test:ci -w hub-client
  PATH="/tmp/pa-502/d986c5b3-503a-41b1-9438-f3c36e2de733/pandoc-3.13/pandoc.pkg/Payload/usr/local/bin:$PATH" cargo nextest run --workspace
  ```

  Both profile artifact contracts and both ordinary/local service-worker precache checks passed. The static browser matrix passed all 27 tests, the native-preview regression passed all 3 tests, hub-client passed 2,057 unit, 258 integration, and 509 real-WASM tests, and the Rust workspace passed all 20,956 tests (201 skipped).
- Playwright launched only the static file server for the editor at `http://127.0.0.1:5180/` and the freshly built sandbox at `http://127.0.0.1:5181/`. It did not launch q2, a hub, a storage manager, or an application API. The automatic audit found no `/auth`, `/api`, `/health`, or `/ws` requests, no WebSocket, and no undocumented request origins; the baseline required neither a Typst package nor a remote image. Browser output, conversion contents, and download signatures were inspected by the tests.
- The tested `dist-local-editor/q2-source.json` records q2 and sandbox revision `acfa0d7589d84c05576f7394c4180f7877045144`, build time `2026-12-07T12:11:09.529Z`, and sandbox URL `http://127.0.0.1:5181/`; the phase changes were built from the working tree on top of that revision.
- Storage performance from the final full matrix, with no timing gate:

  | Measurement | Observed result |
  |---|---|
  | 100 save transactions | mean 2,298.9 ms; p50 2,325.8 ms; p95 2,343.9 ms; max 2,354.0 ms |
  | Explicit 100-document reopen | 452.4 ms |
  | Main-thread long tasks | four during import/editing (mean 219.5 ms; p95/max 375 ms); one during reopen (129 ms) |
  | 100-document and 5 MiB ZIP round trip | all 100 QMD files present; binary SHA-256 matched exactly |
  | Browser-capped quota | 242,310,763 / 268,435,456 bytes (90.26%); save completed in 27.5 ms |

- `cargo fmt --check`, xtask Clippy with warnings denied, `cargo xtask lint`, the hub-client CSS lint, and `cargo run --bin q2 -- render --strict claude-notes` passed. Changed-file ESLint found no new issues; the existing `ProjectSelector.tsx` effect error, three `Workspace.tsx` dependency warnings, and the service worker's required `declare var self` remain unchanged. No snapshot files changed.

### Phase 5 — Verify and document the implementation release candidate

**Document and report:**

- [x] Update `hub-client/OFFLINE.md` to distinguish static/PWA asset caching, backend-free local editing, uncached converter requirements, and the current pdf.js/cross-origin-sandbox offline limitations.
- [x] Complete all `hub-client/changelog.md` entries using the required two-commit hash workflow.
- [x] Record the local release-candidate artifact, source and sandbox revisions, exact test invocations, output evidence, and storage-performance results in the implementation report. State explicitly that the public repository, hostname, deployment, and production release are not part of the completed implementation.

**Review follow-up, 2026-12-07:**

- [x] Make `cargo xtask verify --e2e` start the loopback static servers instead of selecting deployed mode.
- [x] Flush merged main before deleting a local branch and retain the branch when that flush fails.
- [x] Flush a newly created local root before publishing its collection pointers.
- [x] Keep the auto-save toast's visible duration stable across parent renders so continuous updates cannot strand a stale “Auto-saved” label.
- [x] Limit local-editor pull-request CI to build/E2E validation, reserve release artifacts for main and manual runs, cancel superseded PR runs, and exclude unrelated root build inputs.

Review follow-up verification:

- The xtask assertion, three focused Vitest cases, and the browser merge repro all failed before implementation. The browser repro reloaded to pre-merge main text without the branch, confirming the original data-loss mechanism. A further test confirmed that edits made during the first flush also required a second merge/flush pass.
- After the fixes, 54 focused durability tests, 2,064 hub-client unit tests, 258 integration tests, 509 real-WASM tests, and 285 xtask tests passed. Both profile artifact contracts and the ordinary TypeScript typecheck passed.
- The real static-artifact verification used only Playwright's editor and sandbox servers, with no q2 binary, hub, or application API:

  ```bash
  Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ \
    npm run test:e2e:local-editor -w hub-client -- \
    --project=chromium e2e-local-editor/durability.chromium.spec.ts
  ```

  All 5 tests passed in 18.2 seconds, including immediate reload after branch merge, browser-process restart, schema migration, static-artifact upgrade, and static-server restart. The new merge test passed alone in 3.7 seconds with the same loopback environment used by `cargo xtask verify --e2e`.
- The complete static-artifact matrix subsequently passed all 28 tests in 5.6 minutes across Chromium, Firefox, and Playwright WebKit. Its storage smoke recorded 100 save transactions at mean 2,298.0 ms, p50 2,311.3 ms, p95 2,346.3 ms, and max 2,546.2 ms; explicit 100-document reopen took 468.2 ms, and the browser-capped quota case saved successfully at 242,311,529 / 268,435,456 bytes.
- The toast regression test failed before the fix and passed afterward with the related 42 tests, TypeScript typecheck, and ESLint. After rebuilding `dist-local-editor`, `Q2_LOCAL_EDITOR_SANDBOX_URL=http://127.0.0.1:5181/ npm run test:e2e:local-editor -w hub-client -- --project=chromium e2e-local-editor/performance.chromium.spec.ts` passed both scenarios in 4.0 minutes. The 100 save transactions had mean 2,298.3 ms, p50 2,324.5 ms, p95 2,350.2 ms, and max 2,369.4 ms; explicit 100-document reopen took 467.4 ms, and the browser-capped quota case saved successfully at 242,311,816 / 268,435,456 bytes. Four import/edit long tasks had mean 226.3 ms and max 389 ms; one reopen long task took 132 ms. The 5 MiB binary and all 100 QMD files round-tripped with exact content checks.

**Required final implementation verification:**

Run `cargo xtask verify --e2e` as the single comprehensive Rust/workspace, ordinary hub build/test, and local-editor build/E2E leg; do not repeat its constituent commands. Keep the preview-embed leg separate because the comprehensive command does not build that artifact.

```bash
npm test -w hub-client -- src/App.test.tsx src/components/auth/LoginScreen.test.tsx src/services/indexedDbPersistence.test.ts src/services/branchService.test.ts src/services/storage/migrations.test.ts
npm test -w @quarto/quarto-sync-client -- storage-adapter.test.ts client.connect-options.test.ts offline-creation.test.ts
npm run test:e2e:author-id -w hub-client -- --grep auth-gate
npm run build:preview-embed -w hub-client
cargo nextest run -p quarto-preview --test integration editor_ui
cargo xtask verify --e2e
```

Phase 5 verification, 2026-12-07:

- `cargo xtask verify --e2e` passed the lint/build legs, all 20,956 Rust tests, 2,064 hub-client unit tests, 258 integration tests, 509 real-WASM tests, and all 206 ordinary-hub Chromium/Firefox Playwright tests. The ordinary-hub controls included the application/server smoke and branch fork/edit/switch/merge workflow. The authenticated-gate, sync-client, preview-embed, and native-preview focused checks also passed.
- The comprehensive leg stopped in the separate preview-SPA suite after 146 passes and two Firefox 159 drag-selection whitespace failures. Both reproduce in isolation, the branch does not modify that code, and the defect is tracked separately as `bd-am4miqer`. The local-editor build/E2E leg that follows the preview-SPA suite was therefore run separately, with the results recorded above.
- The real native-editor control used `cargo xtask build-hub-client-embed && cargo build --bin q2 && node /tmp/pa-502/6c28c0a7-f827-4c5e-bf91-2c5e101475fe/native-preview-smoke.mjs`. The script launched `target/debug/q2 preview --ui editor --no-browser`, edited and rendered a document, and exported a 10,717-byte DOCX whose `word/document.xml` contained the edited marker. It observed `POST /api/preview/render` and verified that the source file remained unchanged without `--allow-edit`. The command completed successfully.
- `cargo run --bin q2 -- render --strict claude-notes` rendered all 1,941 files successfully after the documentation updates.
- Real desktop Safari 27.2 on macOS 27.2.1 passed the complete local smoke using `node /tmp/pa-502/6c28c0a7-f827-4c5e-bf91-2c5e101475fe/safari-local-editor-smoke.mjs` against the logged static servers. The browser created, edited, rendered, saved, and immediately reloaded a project with its content intact; imported and rendered DOCX plus media; exported a 12,142-byte DOCX with the expected `word/document.xml`; generated and viewed an 11,248-byte PDF 1.7 document in pdf.js; and round-tripped a 580-byte ZIP containing the edited QMD, `_quarto.yml`, and byte-identical PNG. The final projects-home screenshot was inspected, and the DOCX, PDF signature, and ZIP entries were independently reopened after the run.
- The Safari network log contained 1,509 responses, all successful and exclusively from `http://127.0.0.1:5180` and `http://127.0.0.1:5181`, with no `/auth`, `/api`, `/health`, or `/ws` requests and no WebSocket upgrade. HEAD inspection returned `application/wasm` for the renderer and Automerge WASM, `application/gzip` for Pandoc, Typst, and its fonts, `text/html; charset=utf-8` for the editor, sandbox, and pdf.js viewer, and `application/javascript; charset=utf-8` for pdf.js and the sandbox script. These are loopback static-server results only: public DNS, HTTPS, GitHub Pages caching, and production WASM compression remain unverified post-deployment work.
- The tested `dist-local-editor/q2-source.json` recorded q2 and sandbox revision `4ee2278dc3de697569dc619c3d8e75dc4ac3b8a6`, build time `2026-12-07T15:59:26.351Z`, and sandbox URL `http://127.0.0.1:5181/`; the artifact was built from that revision plus the reviewed working-tree toast fix. The implementation report does not claim that `quarto-dev/q2-try`, `try.quarto.org`, deployment, public documentation, or a production release has been provisioned or completed.

- [x] Run the reusable smoke specification against the locally served static release candidate in real desktop Safari 18.4+ on macOS: create/edit/render, import DOCX, export DOCX and PDF, round-trip ZIP, await the reported save boundary, and verify immediate reload persistence.
- [x] Inspect the local two-origin network log, downloaded files, and response MIME types. Do not represent these local checks as evidence of public DNS, HTTPS, GitHub Pages caching, or production WASM compression.
- [x] Exercise the ordinary authenticated hub, auth-disabled local-prod, and normal `q2 preview --ui editor` controls as regression checks.
- [x] Review all diffs and any snapshots explicitly. Report snapshot counts and surprising changes if any arise. No snapshots changed.
- [x] Claim only that the implementation release candidate is complete and locally verified. Do not claim public availability or production verification, and do not push without explicit user approval.

## Post-plan follow-up — provision, deploy, and publish

Start these items only after Phases 0–5 are complete. Track them in a separate release strand blocked by the implementation epic; they are not required to close that epic.

- [ ] Provision `quarto-dev/q2-try`, `try.quarto.org` DNS/custom domain/HTTPS, and the repository-scoped `Q2_TRY_DEPLOY_KEY` secret. Keep the credential in CI secrets, never in the bundle.
- [ ] Write deployment workflow/artifact checks first and confirm the expected failures: deploy-only-from-main, serialized deployments without cancellation, source revision reporting, required conversion assets, omitted debug/fallback payloads, `.nojekyll`/`CNAME` preservation, distinct editor/sandbox origins, and the expected production WASM compression policy.
- [ ] Add `.github/workflows/deploy-local-editor.yml` using the existing sandbox workflow pattern. Publish the retained `dist-local-editor/` artifact to the q2-try `gh-pages` branch only from `main`; rollback redeploys a retained artifact and requires no data migration.
- [ ] Deploy the backward-compatible origin-checking sandbox first and smoke it, then deploy the editor. Do not change `deploy-q2-sandbox.yml` ownership of sandbox deployment.
- [ ] Run the reusable post-deploy smoke against `https://try.quarto.org/` in a fresh browser profile with no q2 installation, then repeat it in real desktop Safari 18.4+ on macOS.
- [ ] Inspect the production network log, downloaded files, response MIME types, and WASM `Content-Encoding`/transfer size. Failed compression or an incorrect editor/sandbox origin blocks release.
- [ ] Only after the public smoke passes, add `docs/tools/browser-editor.qmd` to the existing Tools sidebar in `docs/_quarto.yml` and a “Try q2 in the browser” CTA in `docs/index.qmd`. Document the public URL, desktop browser floors and lack of mobile support, import/export matrix, supported/unsupported preview formats, Typst-generated PDF behavior, IndexedDB save boundaries, privacy and actual Google-Fonts/Typst/user-content requests, unexecuted code cells, quota/eviction limits, ZIP backup, and unsupported collaboration/native features.
- [ ] Refresh embedded docs with `cargo xtask build-agents-docs && cargo build --bin q2`, run the strict docs render, and commit the documentation and deployment follow-up without pushing until approved.
- [ ] Record the exact public URL, source and sandbox revisions, production output evidence, and Safari results in the release report. Announce public availability only after every post-deployment release criterion passes.

## Implementation acceptance criteria — Phases 0–5

- A person can open the locally served static release candidate in desktop Chrome/Edge 137+, Firefox 131+, or Safari 18.4+ and use the editor without installing or launching q2, signing in, or running an application backend.
- The local-editor artifact is static, with no application backend, WebSocket, authentication providers/state, remote execution, collaboration, auth-capable debug entry, or production same-origin sandbox fallback. Only `index.html` and `pdfjs/web/viewer.html` remain as HTML applications.
- Local mode reuses the existing Automerge IndexedDB adapter and `quarto-hub` database for metadata and branches, with no third local database, additional project-storage engine, or environment-based memory fallback.
- Hosted-local and preview-embed builds share the same editor source and common build helper; their aggregate build performs shared WASM/sandbox/TypeScript work once, and tests prove that only runtime policy and artifact-specific payload/post-processing differ. The native embed does not gain Pandoc/Typst/pdf.js payload bloat.
- ZIP round trips and every format in the supported import/export matrix work in real browsers through the existing client-side converters; downloaded bytes are inspected.
- No import, render, export, or PDF operation silently calls a native preview endpoint, and conversion runner selection retains one policy source. Only default/`html`, `q2-preview`, `revealjs`, `q2-dashboard`, and `q2-slides` render in the cross-origin sandbox; full-DOM/extension formats show the unsupported-format pane.
- Local projects, collections, identity, and branch data persist in IndexedDB and survive immediate post-save reloads, browser restarts, simulated same-origin static redeployments, and schema migrations. Create/import/save/disconnect durability boundaries are observed and tested.
- Every foreground/background project and collection operation uses the local repository policy. The local SPA creates no network sync adapter and issues no auth, preview API, health, native-render, execution, or collaboration requests. Static/CDN/user-content requests follow the documented network contract.
- Quota/security/corruption/conversion failures, including branch-storage failures, are visible and never silently degrade to memory, an empty project list, or a native service. ZIP/document rescue remains available where data is still in memory, and deletion reclaims unreferenced local bytes.
- A second tab is refused immediately and cannot independently overwrite local workspace state; unsupported Web Locks fails closed.
- The local test editor and untrusted-content sandbox have different origins, validate both message source and expected origin, and reject wrong-origin or navigated-frame messages. The release candidate records the distinct production editor and sandbox origins.
- Auth-enabled hub visitors cannot reach any project/collection/editor UI or initialize those workspaces before sign-in; signed-out invites offer sign-in, not local access. Session loss cancels pending work and tears down project and collection adapters before the gate returns.
- Auth-disabled local-prod and ordinary hub-backed q2 preview retain their existing behavior.
- The build-only CI workflow retains the tested release candidate, including `.nojekyll`, `CNAME`, and source metadata, for 90 days and contains no deployment job or credential reference.
- The implementation report distinguishes local release-candidate verification from the explicitly deferred public deployment and production verification.

## Post-deployment release criteria — follow-up only

- A person can open `https://try.quarto.org/` in desktop Chrome/Edge 137+, Firefox 131+, or Safari 18.4+ and use the editor without installing q2, signing in, or running any local command.
- The deployed editor has no application backend, WebSocket, authentication providers/state, remote execution, collaboration, auth-capable debug entry, or same-origin sandbox fallback, and its actual editor and sandbox origins are distinct.
- Production serves compressed WASM with verified MIME, `Content-Encoding`, and transfer size.
- The reusable smoke passes at the actual public URL in a fresh browser profile and in real desktop Safari 18.4+, with downloaded bytes, network logs, immediate reload persistence, and source revisions inspected and recorded.
- The public browser-editor documentation and docs-site CTA are added only after the deployment passes its smoke and release gates, and the embedded docs are refreshed.

## Non-goals

- No provisioning of `quarto-dev/q2-try` or deployment to `try.quarto.org` during Phases 0–5; these remain required post-plan release work, not dropped requirements.
- No `q2 preview --local-editor` flag, loopback listener, q2-embedded local-editor bundle, or native-service emulation.
- No automatic local-directory import, disk watching, disk write-back, or File System Access API requirement.
- No local sign-in, sharing, invites, presence, remote execution, or multi-tab synchronization.
- No migration between hub IndexedDB on another origin and the local editor's IndexedDB databases, and no transparent migration between storage origins or modes.
- No new conversion engine, arbitrary Pandoc format support, LaTeX PDF, or guarantee that every q2 project feature converts identically.
- No promise of first-visit offline use, offline preview/PDF viewing without the required cached assets, durability after browser site-data deletion, or use across browsers/origins without ZIP export.
- No mobile-browser support claim, same-origin/full-DOM preview fallback, or goal of supporting arbitrarily large or binary-heavy projects: IndexedDB persistence does not eliminate quota, eviction, memory, or conversion limits.
