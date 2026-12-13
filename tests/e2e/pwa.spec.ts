import { test, expect } from './fixtures';

// The shared browser configuration blocks service workers so request mocking
// stays deterministic. This spec is the PWA coverage and opts back in.
test.use({ serviceWorkers: 'allow' });

test('the web app manifest is installable and every declared icon is served', async ({ page, request }) => {
  await page.goto('/');
  await expect(page.locator('link[rel="manifest"]')).toHaveAttribute('href', 'manifest.json');

  const response = await request.get('/manifest.json');
  expect(response.ok()).toBe(true);
  const manifest = (await response.json()) as {
    name: string;
    short_name: string;
    start_url: string;
    scope: string;
    display: string;
    theme_color: string;
    icons: Array<{ src: string; sizes: string; type: string; purpose?: string }>;
  };
  expect(manifest.name).toMatch(/Rudiment/);
  expect(manifest.short_name).toBe('Rudiment');
  // Relative start_url/scope keep the installed app under the GitHub Pages
  // `/Rudiment/` subpath instead of assuming a domain root.
  expect(manifest.start_url).toBe('./');
  expect(manifest.scope).toBe('./');
  expect(manifest.display).toBe('standalone');
  expect(manifest.theme_color).toMatch(/^#[0-9a-f]{6}$/i);
  expect(manifest.icons.some((icon) => icon.purpose === 'maskable')).toBe(true);
  for (const icon of manifest.icons) {
    const iconResponse = await request.get(`/${icon.src.replace(/^\.\//, '')}`);
    expect(iconResponse.ok(), `${icon.src} is served`).toBe(true);
    expect(iconResponse.headers()['content-type']).toContain('image/png');
  }
});

test('the shell, exercise library and audio are cached for an offline relaunch', async ({ page, context }) => {
  await page.goto('/');
  await expect(page.locator('#notation svg')).toHaveCount(1);

  // `install` precaches the shell, MIDI catalogue and samples, so readiness
  // means the offline payload is complete.
  await page.evaluate(() => navigator.serviceWorker.ready.then(() => undefined));
  await expect.poll(() => page.evaluate(() => Boolean(navigator.serviceWorker.controller))).toBe(true);

  const cachedPaths = await page.evaluate(async () => {
    const name = (await caches.keys()).find((key) => key.startsWith('rudiment-assets-'));
    if (!name) throw new Error('Rudiment cache is missing');
    const cache = await caches.open(name);
    return (await cache.keys()).map((request) => new URL(request.url).pathname);
  });
  expect(cachedPaths).toContain('/index.html');
  expect(cachedPaths).toContain('/public/exercises/rudiments/f01_singles_quarters.mid');
  expect(cachedPaths).toContain('/public/audio/snare-medium.wav');
  expect(cachedPaths.some((path) => path.endsWith('.wasm'))).toBe(true);

  await page.evaluate(() => localStorage.setItem('rudiment-pwa-probe', 'kept'));
  await context.setOffline(true);
  try {
    await page.reload();
    await expect(page.getByText('Single Paradiddle').first()).toBeVisible();
    await expect(page.locator('#notation svg')).toHaveCount(1);
    expect(await page.evaluate(() => localStorage.getItem('rudiment-pwa-probe'))).toBe('kept');
  } finally {
    await context.setOffline(false);
  }
});
