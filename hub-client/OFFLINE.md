# Offline Support

Quarto Hub and the hosted local editor include static-asset offline support via Vite PWA plugin powered by Workbox. Asset caching is separate from project storage: the local editor keeps projects, branches, and identity in IndexedDB, not in the service-worker caches.

## How it works

The service worker is automatically generated at build time by `vite-plugin-pwa` and provides:

1. **App shell precaching**: HTML, JS/CSS bundles, fonts, and icons are precached on first visit
2. **Runtime caching**: WASM, Monaco editor workers, and the sass chunk are cached as they're loaded
3. **Automatic updates**: when a new version activates, hidden tabs reload themselves immediately and visible tabs show an "Update available" toast
4. **Google Fonts caching**: External fonts are cached for offline use

## Caching strategy

### Precached (available immediately on first load)
The app shell is precached atomically during service worker installation (about 14 MB total):
- Application HTML entries (`index.html`, plus the ordinary hub's debug entries)
- All JavaScript bundles, including the ~7.5 MB `main.js` entry
- All CSS files
- All local fonts (.woff, .woff2)
- Icons and SVG assets

The local-editor artifact omits the auth-capable debug entries. Its pdf.js viewer and cross-origin sandbox are not precached.

`main.js` stays precached deliberately: the precache installs atomically per
service worker version, so the shell and the entry chunk can never skew.

### Runtime cached (loaded on demand)

These assets are content-hashed, so `CacheFirst` is correct: the URL changes
when the bytes change. They were moved out of the precache (GH #447) because an
all-or-nothing ~56 MB install meant one flaky fetch discarded the new service
worker entirely.

- **WASM files** (`/assets/*.wasm`) — `CacheFirst`, `wasm-cache`
  - Quarto parser (~26 MB), Automerge (~3.5 MB), tree-sitter
  - 30-day expiration, max 8 entries
- **Monaco workers + sass chunk** (`/assets/*.worker-*.js`, `sass.default-*.js`) — `CacheFirst`, `ondemand-assets`
  - 30-day expiration, max 12 entries

The entry caps matter: hashed URLs accumulate across deploys, and unlike the
precache, runtime caches have no automatic old-revision cleanup.

### Runtime cached (external resources)

- **Google Fonts CSS** - `CacheFirst`
  - Cached permanently once loaded
  - 1-year expiration, max 10 entries

- **Google Fonts files** - `CacheFirst`
  - Cached permanently once loaded
  - 1-year expiration, max 10 entries

### Converter assets

Pandoc, the Typst compiler, and the default Typst fonts use their own verified Cache API entries after their first successful download. Typst package tarballs are also cached after download. These assets load on demand rather than as part of the app-shell precache, so a converter that has never been used cannot start for the first time while offline. Connect to the network and retry when the converter reports that its required asset is unavailable.

The pdf.js application is deliberately excluded from both the precache and runtime caching. Viewing a PDF therefore has a different offline boundary from generating one.

## Update flow

The app registers the service worker through `virtual:pwa-register`
(`src/pwa.ts`) with `registerType: 'autoUpdate'`, so a new service worker
activates immediately (`skipWaiting()` + `clientsClaim()`). What happens next
depends on the tab:

- **Tab hidden** — it reloads itself immediately. A tab left open for hours
  silently heals onto the new version.
- **Tab visible** — an "Update available" toast appears and the tab reloads on
  its next transition to hidden, or immediately via the toast's Reload button.
  A visible tab is never reloaded against the user's will.

Update checks happen on page load, on an hourly interval, and on
hidden → visible transitions, so long-lived tabs discover deploys without a
reload. Focus-triggered checks are throttled to one per 5 minutes; the
hourly interval is not throttled, so the hidden-tab self-heal always runs
on schedule. A failed check (e.g. offline right after waking from sleep) is
swallowed and retried on the next trigger. Each check is a cheap
conditional request (nginx serves `sw.js` with `no-cache`).

## Offline behavior and limitations

### Authenticated hub

The ordinary authenticated hub can load its app shell and previously cached static assets after the first visit, but editing still requires the hub connection for Automerge sync. There is no background sync or push-notification support.

### Hosted local editor

The local editor has no application backend, authentication, or collaboration connection. Once the app shell and required runtime assets have been cached, an offline reload can reopen the browser-stored project, edit it, and save it to IndexedDB without a network connection. The first visit still requires network access.

Offline conversion works only when every required asset is already cached:

- DOCX and other Pandoc imports/exports require the cached Pandoc WASM asset.
- Typst source and PDF generation require cached Pandoc and Typst assets, the default fonts, and any Typst packages needed by the document.
- Remote images and other user-authored remote resources still require network access unless the browser already has a usable cached copy.

Two preview boundaries remain:

- An offline reload currently does not restore the cross-origin live-preview application, even when that preview rendered before the reload. Editing and IndexedDB saving remain available.
- PDF generation and download work offline after their converter requirements are cached, but an offline reload does not restore the pdf.js preview application.

Clearing site data, browser eviction, private browsing, quota exhaustion, or changing origins can remove cached assets or locally stored projects. Export projects as ZIP files for portable backups; the service-worker cache is not a project backup.

## Development

The service worker only registers in production builds. During development (`npm run dev`), it's disabled to avoid caching issues. E2E (`VITE_E2E=1`) and preview-embed (`VITE_DISABLE_PWA=1`) builds disable it too; in those builds the `virtual:pwa-register` import resolves to a no-op stub.

## Testing offline behavior

1. Build for production: `npm run build`
2. Serve the build: `npm run preview`
3. Open http://localhost:4173 in browser
4. Open DevTools → Application → Service Workers to verify registration
5. Navigate around the app to populate cache (the WASM lands in `wasm-cache` on first render)
6. Enable "Offline" mode in DevTools → Network tab
7. Reload the page - it should load from cache

## Configuration

PWA settings are in `vite.config.ts`:

```typescript
VitePWA({
  disable: isE2E || disablePwa,
  registerType: 'autoUpdate',
  workbox: {
    globPatterns: ['**/*.{html,js,css,svg,woff,woff2}'],
    globIgnores: ['**/*.worker-*.js', '**/sass.default-*.js'],
    maximumFileSizeToCacheInBytes: 16 * 1024 * 1024,
    runtimeCaching: [/* wasm-cache, ondemand-assets, google fonts */]
  }
})
```

The `maximumFileSizeToCacheInBytes` ceiling is a deliberate guard: past it the
build fails loudly, so a large asset can't silently find its way back into the
precache.

## Cache management

The service worker automatically:
- Updates when new versions are deployed
- Cleans up old precaches on activation (`cleanupOutdatedCaches`)
- Enforces size limits (max entries, max age) on runtime caches
- Handles cache storage quota exceeded errors

No manual cache version bumping is required - Workbox handles versioning automatically.
