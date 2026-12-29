import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 784: a settings read that settles late must merge saved values into
// untouched fields only. An explicit edit made while the read was pending
// wins over the saved value.
async function seedSettings(page: Page, settings: Record<string, unknown>) {
  await page.goto('/__settings-hydration-seed');
  await page.evaluate(async (value) => {
    await new Promise<void>((resolve, reject) => {
      const request = indexedDB.open('rudiment', 2);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const db = request.result;
        const tx = db.transaction('settings', 'readwrite');
        tx.objectStore('settings').put({ key: 'app', value });
        tx.oncomplete = () => {
          db.close();
          resolve();
        };
        tx.onerror = () => reject(tx.error);
      };
    });
  }, settings);
}

async function holdSettingsRead(page: Page) {
  await page.addInitScript(() => {
    let runtime: Record<string, unknown> | undefined;
    Object.defineProperty(window, 'rudiment', {
      configurable: true,
      get: () => runtime,
      set(value: Record<string, unknown>) {
        const original = value.loadSettings as () => Promise<unknown>;
        const pending: Array<() => void> = [];
        (window as unknown as { __releaseSettings: () => void }).__releaseSettings = () => {
          while (pending.length) pending.shift()?.();
        };
        value.loadSettings = async () => {
          await new Promise<void>((resolve) => pending.push(resolve));
          return original.call(value);
        };
        runtime = value;
      },
    });
  });
}

for (const entered of ['120', '60']) {
  test(`an explicit ${entered} BPM edit made while settings load survives the late restore`, async ({ page }) => {
    await seedSettings(page, { bpm: entered === '60' ? 120 : 91 });
    await holdSettingsRead(page);
    await page.goto('/');
    await expect(page.locator('#view-toggle')).toBeVisible({ timeout: 20_000 });

    await page.locator('#visual-metronome').click();
    await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(entered);
    await page.getByLabel('Close metronome settings').click();
    await expect(page.locator('.visual-metronome-label')).toHaveText(`${entered} BPM`);

    await page.evaluate(() => (window as unknown as { __releaseSettings: () => void }).__releaseSettings());

    // The late restore must not revert the explicit in-visit tempo.
    await expect(page.locator('.visual-metronome-label')).toHaveText(`${entered} BPM`);
    await page.locator('#visual-metronome').click();
    await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue(entered);
    // The usual save path then stores the chosen tempo.
    await expect
      .poll(async () =>
        page.evaluate(
          () =>
            new Promise<number | undefined>((resolve, reject) => {
              const request = indexedDB.open('rudiment');
              request.onerror = () => reject(request.error);
              request.onsuccess = () => {
                const db = request.result;
                const read = db.transaction('settings', 'readonly').objectStore('settings').get('app');
                read.onerror = () => reject(read.error);
                read.onsuccess = () => {
                  db.close();
                  resolve((read.result as { value?: { bpm?: number } })?.value?.bpm);
                };
              };
            }),
        ),
      )
      .toBe(Number(entered));
  });
}

test('an explicit default subdivision survives a late saved subdivision', async ({ page }) => {
  await seedSettings(page, { subdivision: 4, countInBars: 2 });
  await holdSettingsRead(page);
  await page.goto('/');
  await expect(page.locator('#view-toggle')).toBeVisible({ timeout: 20_000 });

  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.getByLabel('Subdivision').selectOption('1');
  await page.evaluate(() => (window as unknown as { __releaseSettings: () => void }).__releaseSettings());

  await expect(popover.getByLabel('Subdivision')).toHaveValue('1');
  // The unrelated untouched setting must still hydrate.
  await expect(popover.getByLabel('Count-in')).toHaveValue('2');
});

test('a file-load tempo change survives the pending settings read', async ({ page }) => {
  await seedSettings(page, { bpm: 120 });
  await holdSettingsRead(page);
  await page.goto('/');
  await expect(page.locator('#view-toggle')).toBeVisible({ timeout: 20_000 });

  await page.evaluate(() =>
    (
      window as unknown as { rudiment: { loadBundledFromLibrary: (path: string, title: string) => Promise<void> } }
    ).rudiment.loadBundledFromLibrary('public/exercises/rudiments/pas20_flam.mid', 'Flam'),
  );
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await page.evaluate(() => (window as unknown as { __releaseSettings: () => void }).__releaseSettings());
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
});
