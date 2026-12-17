import { defineConfig, devices } from '@playwright/test';
import { firefoxLaunchEnv } from './playwright.firefox-env';

/**
 * Playwright configuration for dev-harness behavioral tests.
 *
 * These tests render components via dev harness routes (#/dev/...) and
 * assert behavior: keyboard interaction contracts, dialog focus
 * management, axe scans, forced-colors boundaries, reduced-motion
 * collapse, and narrow-viewport reflow. No hub server or network access
 * is needed.
 *
 * They run against the production bundle (`vite preview`), not `vite
 * dev`: dev mode re-transforms ~500 modules per page load and its
 * mid-boot dependency re-optimization was the source of the beforeEach
 * timeouts under 2-worker/2-core CI contention. The bundle must be
 * built with VITE_E2E=1 — that flag is what admits #/dev routes in a
 * production build (see parseHashRoute in src/utils/routing.ts). The
 * `test:harness` script builds it; CI reuses the dist from the job's
 * earlier VITE_E2E=1 build step.
 *
 * The pixel-diff screenshot layer that used to share this setup was
 * dropped while Phase 5 visual churn is ongoing (bd-8g1bn8a0); re-adding
 * it is tracked as bd-wlubinvq, and the specs and baselines are
 * recoverable from git history.
 */
export default defineConfig({
  testDir: './e2e',
  testMatch: '**/*.harness.spec.ts',
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  // One retry absorbs infrastructure flakes (dev-server contention under
  // full parallelism occasionally destroys the execution context mid-boot).
  // Assertion failures are deterministic and still fail through the retry.
  retries: 1,
  // CI runners have 4 vCPU (measured), yet 2 workers stays: a probe on 370 specs
  // (bd-9y9qefnn) showed 3 or 4 workers left the firefox harness step unchanged or
  // slower (819 s on 2, 1055 s on 3, 814 s on 4), and chromium gained 12-18% only
  // with one new flaky test per arm.
  workers: process.env.CI ? 2 : undefined,
  reporter: 'html',

  // No globalSetup/globalTeardown — harness tests don't need the hub server

  use: {
    baseURL: 'http://localhost:5173',
    // Fixed viewport for consistent layout assertions
    viewport: { width: 1280, height: 720 },
    // A failed harness run used to leave only the error-context snapshot behind; the job uploads
    // playwright-report/ on failure, so a trace of the retry and a screenshot of the failure come for free.
    trace: 'on-first-retry',
    screenshot: 'only-on-failure',
    // NOTE: the config-level `reducedMotion` option is silently ignored
    // by Playwright 1.60's default context (verified: newContext honors
    // it, project use does not), so reduced-motion emulation lives in
    // e2e/helpers/harness.ts instead.
  },

  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
    {
      name: 'firefox',
      use: {
        ...devices['Desktop Firefox'],
        launchOptions: { env: firefoxLaunchEnv },
      },
    },
    // The pandoc.wasm and typst worker specs only (host phases H6, H7): WebKit is the browser most likely to
    // diverge on exnref, the Cache API and worker/wasm memory limits. Run it with
    // `--project=webkit --workers=1` (Playwright has no per-project worker count): the
    // pandoc specs each instantiate a ~59 MB module and WebKit's compile is slower.
    // The verified browser versions are listed in dev-docs/pandoc-wasm-host.md.
    {
      name: 'webkit',
      testMatch: '**/{pandoc,typst}-*.harness.spec.ts',
      use: { ...devices['Desktop Safari'] },
    },
  ],

  webServer: {
    command: 'npm run preview -- --port 5173',
    url: 'http://localhost:5173',
    reuseExistingServer: !process.env.CI,
    timeout: 120000,
    env: {
      // No hub runs during harness tests. Without this, vite preview
      // proxies /auth and /ws at the default target (localhost:3000) and
      // every app boot's auth keepalive probes log ECONNREFUSED
      // (bd-a1cwdir9).
      VITE_DISABLE_HUB_PROXY: '1',
    },
  },
});
