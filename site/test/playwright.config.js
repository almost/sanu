// Runs the site that bin/site built (../../target/site, or SITE_DIR) under /sanu/,
// on port 4510 or SITE_PORT.
import { defineConfig, devices } from '@playwright/test';

const PORT = Number(process.env.SITE_PORT ?? 4510);

export default defineConfig({
  testDir: '.',
  // guess.test.mjs is a unit test for node --test, not for the browser.
  testMatch: '*.spec.js',
  timeout: 60_000,
  expect: { timeout: 20_000 },
  fullyParallel: false,
  workers: 1,
  reporter: 'list',
  use: {
    ...devices['Desktop Chrome'],
    baseURL: `http://127.0.0.1:${PORT}/sanu/`,
  },
  projects: [{ name: 'chromium', use: { browserName: 'chromium' } }],
  webServer: {
    command: `node serve.mjs ${process.env.SITE_DIR ?? '../../target/site'} ${PORT}`,
    url: `http://127.0.0.1:${PORT}/sanu/`,
    reuseExistingServer: false,
  },
});
