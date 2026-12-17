import { defineConfig, devices } from '@playwright/test';

/**
 * Playwright configuration for q2-preview-spa E2E.
 *
 * The `quarto preview` binary is the SUT. Tests spawn their own
 * server instance via `e2e/helpers/previewServer.ts` so each test
 * has an isolated tempdir project + fresh samod state. globalSetup
 * just sanity-checks that the binary has been built.
 *
 * Run with `npm run test:e2e` from `q2-preview-spa/`; CI integration
 * goes through `cargo xtask verify --e2e`.
 */
export default defineConfig({
  testDir: './e2e',
  // Tests spin up their own server each — parallelism is fine but
  // bounded by the WASM-render cost of each. Conservative default.
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 2 : 0,
  workers: process.env.CI ? 2 : undefined,
  reporter: process.env.CI ? 'github' : 'list',
  globalSetup: './e2e/helpers/globalSetup.ts',
  // Per-test server is spawned inside each test; no baseURL.
  use: {
    trace: 'on-first-retry',
    screenshot: 'only-on-failure',
    video: 'on-first-retry',
  },
  projects: [
    {
      // The `--ui editor` embed specs have their own project below (they need a binary built with the
      // hub-client embed, which the viewer-only build does not have).
      name: 'chromium',
      testIgnore: /embed-.*\.spec\.ts/,
      use: { ...devices['Desktop Chrome'] },
    },
    {
      // Whole suite on Firefox. The ws-queue spec is excluded: it has its
      // own project below, with the open-timeout pref it needs. So is the
      // CLI TeX render spec: it needs no browser, so Chromium alone runs it.
      name: 'firefox',
      testIgnore: [/firefox-ws-queue\.spec\.ts/, /embed-.*\.spec\.ts/, /latex-render-cli\.spec\.ts/],
      use: { ...devices['Desktop Firefox'] },
    },
    {
      // hub-parity Plan 12: `q2 preview --ui editor` (the hub-client embed) driven in Chromium. The specs skip
      // themselves when the binary holds the build.rs placeholder instead of the real embed.
      name: 'embed',
      testMatch: /embed-.*\.spec\.ts/,
      use: { ...devices['Desktop Chrome'] },
    },
    {
      // bd-jit6pdwq Phase 4: Firefox-only WS handshake-queue
      // regression. Firefox serializes WebSocket opening handshakes
      // per IP address browser-wide; this project pins the
      // open-timeout to 8 s — it must EXCEED the legacy 5 s peer
      // budget (or the pre-fix bug can't reproduce) while staying far
      // under the 20 s default so the spec runs fast. Only the
      // matching spec runs here; the chromium project above runs the
      // same spec as the unserialized control.
      name: 'firefox-ws-queue',
      testMatch: /firefox-ws-queue\.spec\.ts/,
      use: {
        ...devices['Desktop Firefox'],
        launchOptions: {
          firefoxUserPrefs: {
            'network.websocket.timeout.open': 8,
          },
        },
      },
    },
  ],
});
