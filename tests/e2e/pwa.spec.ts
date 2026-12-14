import type { Page } from '@playwright/test';
import { expect, setCountIn, test } from './fixtures';
import { cloneRelease, relabelRelease, removeRelease, startPwaServer } from './pwa-fixture';

// The shared browser configuration blocks service workers so request mocking
// stays deterministic. This spec is the PWA coverage and opts back in.
test.use({ serviceWorkers: 'allow' });

const DIST = 'dist';

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

async function waitForOfflineReady(page: Page) {
  // `ready` resolves once a complete release is active; its install rejects
  // when a required practice asset could not be cached.
  await page.evaluate(() => navigator.serviceWorker.ready.then(() => undefined));
  await expect.poll(() => page.evaluate(() => Boolean(navigator.serviceWorker.controller))).toBe(true);
}

const releaseCacheNames = (page: Page) =>
  page.evaluate(async () => (await caches.keys()).filter((key) => key.startsWith('rudiment:')));

const registrationState = (page: Page) =>
  page.evaluate(async () => {
    const registration = await navigator.serviceWorker.getRegistration();
    return {
      active: Boolean(registration?.active),
      installing: Boolean(registration?.installing),
      waiting: Boolean(registration?.waiting),
      scope: registration?.scope ?? null,
    };
  });

test('the web app manifest is installable and every declared icon is served', async ({ page, request }) => {
  await page.goto('/');
  await expect(page.locator('link[rel="manifest"]')).toHaveAttribute('href', 'manifest.json');

  const response = await request.get('/manifest.json');
  expect(response.ok()).toBe(true);
  const manifest = (await response.json()) as {
    id: string;
    name: string;
    short_name: string;
    start_url: string;
    scope: string;
    display: string;
    display_override?: string[];
    theme_color: string;
    icons: Array<{ src: string; sizes: string; type: string; purpose?: string }>;
  };
  expect(manifest.name).toMatch(/Rudiment/);
  expect(manifest.short_name).toBe('Rudiment');
  // Relative start_url/scope/id keep the installed app under the GitHub
  // Pages `/Rudiment/` subpath instead of assuming a domain root.
  expect(manifest.id).toBe('./');
  expect(manifest.start_url).toBe('./');
  expect(manifest.scope).toBe('./');
  expect(manifest.display).toBe('standalone');
  expect(manifest.display_override).toContain('standalone');
  expect(manifest.theme_color).toMatch(/^#[0-9a-f]{6}$/i);
  expect(manifest.icons.some((icon) => icon.purpose === 'maskable')).toBe(true);
  expect(manifest.icons.some((icon) => (icon.purpose ?? 'any') === 'any')).toBe(true);
  for (const icon of manifest.icons) {
    const iconResponse = await request.get(`/${icon.src.replace(/^\.\//, '')}`);
    expect(iconResponse.ok(), `${icon.src} is served`).toBe(true);
    expect(iconResponse.headers()['content-type']).toContain('image/png');
  }
  const appleIcon = page.locator('link[rel="apple-touch-icon"]');
  await expect(appleIcon).toHaveAttribute('href', 'public/icons/apple-touch-icon.png');
  expect((await request.get('/public/icons/apple-touch-icon.png')).ok()).toBe(true);
});

test('a complete release relaunches offline with the library, samples and an unopened exercise', async ({
  page,
  context,
}) => {
  test.setTimeout(120_000);
  await page.goto('/');
  await waitForOfflineReady(page);

  const releases = await releaseCacheNames(page);
  expect(releases).toHaveLength(1);
  expect(releases[0]).toMatch(/^rudiment:\/:release:[0-9a-f]{20}$/);
  const entries = await page.evaluate(async (name) => {
    const cache = await caches.open(name);
    return (await cache.keys()).map((request) => new URL(request.url).pathname);
  }, releases[0]);
  expect(entries).toContain('/index.html');
  expect(entries).toContain('/public/exercises/rudiments/f01_singles_quarters.mid');
  expect(entries).toContain('/public/audio/snare-medium.wav');
  expect(entries.some((entry) => entry.endsWith('.wasm'))).toBe(true);

  await context.setOffline(true);
  try {
    // Close the app completely and reopen it with no connectivity.
    await page.close();
    const reopened = await context.newPage();
    await reopened.goto('/');
    await expect(reopened.locator('#notation svg')).toHaveCount(1);

    // Required audio is actually readable through the worker offline, not
    // merely present as a cache key.
    const sample = await reopened.evaluate(async () => {
      const response = await fetch('public/audio/snare-medium.wav');
      return { ok: response.ok, bytes: (await response.arrayBuffer()).byteLength };
    });
    expect(sample.ok).toBe(true);
    expect(sample.bytes).toBeGreaterThan(0);
    const audio = await reopened.evaluate(() => (window as any).rudiment.audioDiagnostics());
    expect(audio.sampleErrors).toEqual([]);
    expect(audio.drumSampleErrors).toEqual({});

    // A built-in exercise never opened in this session still loads offline.
    await reopened.getByRole('button', { name: /MIDI library/ }).click();
    const library = reopened.getByRole('dialog', { name: 'MIDI library' });
    await library.getByLabel('Search exercises').fill('Double Paradiddle');
    const entry = library.locator('.bundled-entry').filter({ hasText: 'Double Paradiddle' });
    await expect(entry).toHaveCount(1);
    await entry.locator('.library-load').click();
    await expect(reopened.locator('.exercise-heading strong')).toContainText('Double Paradiddle');
    await expect(reopened.locator('#notation svg')).toHaveCount(1);
  } finally {
    await context.setOffline(false);
  }
});

test('a practice session completes offline and its saved results survive an offline relaunch', async ({
  page,
  context,
}) => {
  test.setTimeout(150_000);
  await page.goto('/');
  await waitForOfflineReady(page);

  await context.setOffline(true);
  try {
    await page.reload();
    await expect(page.locator('#notation svg')).toHaveCount(1);
    await setTempo(page, '240');
    await disableCountIn(page);
    await page.getByRole('button', { name: /Start performance/ }).click();
    await page.evaluate(async () => {
      await new Promise((resolve) => setTimeout(resolve, 165));
      for (let index = 0; index < 32; index++) {
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
        await new Promise((resolve) => setTimeout(resolve, 125));
      }
    });
    await expect(page.getByRole('dialog', { name: 'Session Complete' })).toBeVisible({ timeout: 15_000 });
    const saved = await page.evaluate(async () => (window as any).rudiment.loadSessions());
    expect(saved.length).toBeGreaterThan(0);

    // Relaunch without connectivity: the saved session is still there.
    await page.reload();
    await page.getByRole('button', { name: 'Stats' }).click();
    const history = page.getByRole('dialog', { name: 'Performance history' });
    await expect(history.locator('.stats-session')).toHaveCount(saved.length);
  } finally {
    await context.setOffline(false);
  }
});

test('assets and the offline shell resolve under a repository subpath', async ({ page, context }) => {
  test.setTimeout(120_000);
  const server = await startPwaServer([{ prefix: '/Rudiment/', root: DIST }]);
  try {
    await page.goto(`${server.origin}/Rudiment/`);
    await waitForOfflineReady(page);
    const manifestHref = await page
      .locator('link[rel="manifest"]')
      .evaluate((element) => (element as HTMLLinkElement).href);
    expect(new URL(manifestHref).pathname).toBe('/Rudiment/manifest.json');
    const state = await registrationState(page);
    expect(new URL(state.scope ?? '').pathname).toBe('/Rudiment/');
    const releases = await releaseCacheNames(page);
    expect(releases).toHaveLength(1);
    expect(releases[0]).toMatch(/^rudiment:\/Rudiment\/:release:/);

    await context.setOffline(true);
    await page.reload();
    await expect(page.locator('#notation svg')).toHaveCount(1);
  } finally {
    await context.setOffline(false);
    await server.close();
  }
});

test('an update waits for the active session and preserves saved data', async ({ page, context }) => {
  test.setTimeout(180_000);
  const releaseA = await cloneRelease(DIST, 'a');
  const releaseB = await cloneRelease(DIST, 'b');
  await relabelRelease(releaseA, 'a');
  await relabelRelease(releaseB, 'b');
  const server = await startPwaServer([{ prefix: '/app/', root: releaseA }]);
  try {
    await page.goto(`${server.origin}/app/`);
    await waitForOfflineReady(page);
    await page.evaluate(async () => {
      localStorage.setItem('rudiment-pwa-update-probe', 'kept');
      await (window as any).rudiment.saveSession({
        id: 'pwa-update-seed',
        endedAt: '2026-01-01T00:00:00Z',
        exerciseId: 'single-paradiddle',
        exerciseTitle: 'Single Paradiddle',
        exerciseHash: '',
        bpm: 240,
        inputMode: 'demo',
        scoringVersion: 'v4',
        toleranceMs: 35,
        latencyMs: 0,
        summary: {
          score: 90,
          matched: 1,
          expected: 1,
          missed: 0,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: null,
          signed_mean_error_ms: null,
          timing_consistency_ms: null,
          scoring_version: 'v4',
          results: [],
        },
        observed: [],
        schemaVersion: 1,
        mode: 'performance',
      });
    });

    // An active practice session must survive the update becoming available.
    await setTempo(page, '240');
    await disableCountIn(page);
    await page.getByRole('button', { name: /Start performance/ }).click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

    server.setRoot('/app/', releaseB);
    await page.evaluate(async () => {
      const registration = await navigator.serviceWorker.getRegistration();
      await registration?.update();
    });
    await expect
      .poll(
        () => page.evaluate(async () => Boolean((await navigator.serviceWorker.getRegistration())?.waiting)),
        { timeout: 90_000 },
      )
      .toBe(true);
    // The new release is waiting: the running page keeps its session.
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem('rudiment-pwa-update-probe'))).toBe('kept');

    // Closing every client lets the complete release activate.
    await page.close();
    const reopened = await context.newPage();
    await reopened.goto(`${server.origin}/app/`);
    await expect
      .poll(() =>
        reopened.evaluate(async () =>
          (await caches.keys()).filter((key) => key.startsWith('rudiment:/app/:release:')),
        ),
      )
      .toEqual(['rudiment:/app/:release:b']);
    await expect(reopened.locator('meta[name="rudiment-test-release"]')).toHaveAttribute('content', 'b');
    expect(await reopened.evaluate(() => localStorage.getItem('rudiment-pwa-update-probe'))).toBe('kept');
    const sessions = await reopened.evaluate(async () => (window as any).rudiment.loadSessions());
    expect(sessions.some((session: { id: string }) => session.id === 'pwa-update-seed')).toBe(true);

    // The next launch is offline-capable on the updated release.
    await context.setOffline(true);
    await reopened.reload();
    await expect(reopened.locator('#notation svg')).toHaveCount(1);
  } finally {
    await context.setOffline(false);
    await server.close();
    await removeRelease(releaseA);
    await removeRelease(releaseB);
  }
});

test('an interrupted update keeps the previous offline release', async ({ page, context }) => {
  test.setTimeout(180_000);
  const releaseA = await cloneRelease(DIST, 'a');
  const releaseC = await cloneRelease(DIST, 'c');
  await relabelRelease(releaseA, 'a');
  await relabelRelease(releaseC, 'c');
  const server = await startPwaServer([{ prefix: '/app/', root: releaseA }]);
  try {
    await page.goto(`${server.origin}/app/`);
    await waitForOfflineReady(page);
    const initialRelease = (await releaseCacheNames(page))[0];
    server.setRoot('/app/', releaseC);
    server.setMissing('/app/', ['public/exercises/rudiments/f01_singles_quarters.mid']);
    await page.evaluate(async () => {
      const registration = await navigator.serviceWorker.getRegistration();
      await registration?.update();
    });
    await expect
      .poll(
        () => page.evaluate(async () => Boolean((await navigator.serviceWorker.getRegistration())?.installing)),
        { timeout: 90_000 },
      )
      .toBe(true);
    await expect
      .poll(
        () =>
          page.evaluate(async () => {
            const registration = await navigator.serviceWorker.getRegistration();
            return !registration?.installing && !registration?.waiting;
          }),
        { timeout: 90_000 },
      )
      .toBe(true);
    // No incomplete release was published and the previous one still works.
    expect(await releaseCacheNames(page)).toEqual([initialRelease]);
    await context.setOffline(true);
    await page.reload();
    await expect(page.locator('#notation svg')).toHaveCount(1);
    await expect(page.locator('meta[name="rudiment-test-release"]')).toHaveAttribute('content', 'a');
  } finally {
    await context.setOffline(false);
    await server.close();
    await removeRelease(releaseA);
    await removeRelease(releaseC);
  }
});

test('missing required assets are never reported offline-ready, and retry recovers', async ({
  page,
}) => {
  test.setTimeout(120_000);
  const server = await startPwaServer([
    {
      prefix: '/broken/',
      root: DIST,
      missing: ['public/exercises/rudiments/f01_singles_quarters.mid'],
    },
  ]);
  try {
    await page.goto(`${server.origin}/broken/`);
    await expect
      .poll(
        () =>
          page.evaluate(async () => {
            // A failed first registration is discarded entirely, so an
            // absent registration is also evidence that install did not
            // publish an offline-ready worker.
            const registration = await navigator.serviceWorker.getRegistration();
            return !registration || (!registration.installing && !registration.active);
          }),
        { timeout: 90_000 },
      )
      .toBe(true);
    const readiness = await page.evaluate(() =>
      Promise.race([
        navigator.serviceWorker.ready.then(() => 'ready'),
        new Promise((resolve) => setTimeout(() => resolve('timeout'), 1_000)),
      ]),
    );
    expect(readiness).toBe('timeout');
    expect(await page.evaluate(() => Boolean(navigator.serviceWorker.controller))).toBe(false);

    // Connectivity returns (the asset is available): the next load installs.
    server.setMissing('/broken/', []);
    await page.reload();
    await waitForOfflineReady(page);
    expect((await releaseCacheNames(page))[0]).toMatch(/^rudiment:\/broken\/:release:/);
  } finally {
    await server.close();
  }
});

test('production and preview scopes on one origin keep separate caches', async ({ page }) => {
  test.setTimeout(120_000);
  const server = await startPwaServer([
    { prefix: '/prod/', root: DIST },
    { prefix: '/preview/', root: DIST },
  ]);
  try {
    await page.goto(`${server.origin}/prod/`);
    await waitForOfflineReady(page);
    const production = await releaseCacheNames(page);
    expect(production).toHaveLength(1);
    expect(production[0]).toMatch(/^rudiment:\/prod\/:release:/);

    await page.goto(`${server.origin}/preview/`);
    await waitForOfflineReady(page);
    const preview = await releaseCacheNames(page);
    // Same origin, visible from the preview page, but a distinct namespace.
    expect(preview).toContain(production[0]);
    expect(preview.some((key) => key.startsWith('rudiment:/preview/:release:'))).toBe(true);
    expect(preview.filter((key) => key.startsWith('rudiment:/prod/:'))).toEqual(production);
  } finally {
    await server.close();
  }
});

test.describe('without service worker support', () => {
  test.use({ serviceWorkers: 'block' });

  test('Rudiment still works as an ordinary website', async ({ page }) => {
    await page.goto('/');
    await expect(page.locator('#notation svg')).toHaveCount(1);
    expect(await page.evaluate(() => Boolean(navigator.serviceWorker.controller))).toBe(false);
  });
});
