import { existsSync, readdirSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { defineConfig, devices } from '@playwright/test';

// Issue 212: the practice Space shortcut needs coverage on Safari's engine,
// not only Chromium. Playwright's WebKit build is downloaded separately from
// the package, and environments that provide only runner Chrome — including
// CI — must not break, so the WebKit project is registered only when a WebKit
// browser is installed. Headless Linux WebKit is engine-level evidence and
// does not replace the documented manual desktop-Safari pass (see TESTING.md).
const webkitInstalled = (() => {
  const roots: Array<string | undefined> = [
    process.env.PLAYWRIGHT_BROWSERS_PATH === '0'
      ? path.join('node_modules', 'playwright-core', '.local-browsers')
      : process.env.PLAYWRIGHT_BROWSERS_PATH,
    os.platform() === 'darwin'
      ? path.join(os.homedir(), 'Library', 'Caches', 'ms-playwright')
      : path.join(os.homedir(), '.cache', 'ms-playwright'),
  ];
  try {
    return roots.some(
      (root) =>
        root !== undefined && existsSync(root) && readdirSync(root).some((entry) => entry.startsWith('webkit-')),
    );
  } catch {
    return false;
  }
})();

export default defineConfig({
  testDir: './tests/e2e',
  fullyParallel: true,
  // Underscore-prefixed specs are diagnostic reproduction scripts (for example
  // the pause/resume accent-mismatch repro with its 400 s timeout and CPU
  // throttling). They are not regression gates and are excluded from default
  // collection; see docs/pr-check-test-audit.md.
  testIgnore: ['**/_*.spec.ts'],
  timeout: 30_000,
  expect: { timeout: 7_000 },
  outputDir: 'test-results',
  reporter: [['list']],
  globalSetup: './tests/e2e/server-setup.ts',
  use: {
    baseURL: process.env.RUDIMENT_E2E_BASE_URL,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    // Deterministic default: a service worker would sit between the page and
    // Playwright's request interception, breaking specs that mock MIDI/audio.
    // The dedicated PWA spec opts back in with `test.use`.
    serviceWorkers: 'block',
  },
  projects: [
    {
      name: 'desktop-chrome',
      use: { channel: 'chrome', ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } },
    },
    // Safari's engine. Scoped to the keyboard/interaction suites relevant to
    // issue 212 until the remaining suites are verified on WebKit; broaden
    // with the same evidence, and record manual desktop-Safari results in
    // TESTING.md because headless Linux WebKit is not desktop Safari.
    ...(webkitInstalled
      ? [
          {
            name: 'desktop-webkit',
            testMatch: ['**/transport-controls.spec.ts', '**/accessibility.spec.ts'],
            use: { ...devices['Desktop Safari'], viewport: { width: 1440, height: 900 } },
          },
        ]
      : []),
  ],
});
