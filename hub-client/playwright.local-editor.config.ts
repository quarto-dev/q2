import { defineConfig, devices } from '@playwright/test';
import { firefoxLaunchEnv } from './playwright.firefox-env';

export default defineConfig({
  testDir: './e2e-local-editor',
  testMatch: '**/*.spec.ts',
  fullyParallel: false,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  workers: 1,
  reporter: 'html',
  use: {
    baseURL: process.env.Q2_LOCAL_EDITOR_URL ?? 'http://127.0.0.1:5180/',
    viewport: { width: 1440, height: 900 },
    trace: 'on-first-retry',
    screenshot: 'only-on-failure',
    video: 'on-first-retry',
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
    {
      name: 'firefox',
      testMatch: '**/*.cross-browser.spec.ts',
      use: {
        ...devices['Desktop Firefox'],
        launchOptions: { env: firefoxLaunchEnv },
      },
    },
    {
      name: 'webkit',
      testMatch: '**/*.cross-browser.spec.ts',
      use: { ...devices['Desktop Safari'] },
    },
  ],
  webServer: [],
});
