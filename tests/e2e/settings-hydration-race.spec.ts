import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 784: a settings read that settles late must merge saved values into
// untouched fields only. An explicit edit made while the read was pending
// wins over the saved value.
async function seedBpm(page: Page, bpm: number) {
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
        tx.objectStore('settings').put({ key: 'app', value: { bpm: value } });
        tx.oncomplete = () => {
          db.close();
          resolve();
        };
        tx.onerror = () => reject(tx.error);
      };
    });
  }, bpm);
}

for (const entered of ['120', '60']) {
  test(`an explicit ${entered} BPM edit made while settings load survives the late restore`, async ({ page }) => {
    await seedBpm(page, entered === '60' ? 120 : 91);
    await page.addInitScript(() => {
      // Hold the real read until the test releases it, so the workspace is
      // interactive while the startup settings are still unresolved.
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
            // Hold every startup settings read until the test releases them, so
            // the workspace is interactive while the results are unresolved.
            await new Promise<void>((resolve) => pending.push(resolve));
            return original.call(value);
          };
          runtime = value;
        },
      });
    });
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
