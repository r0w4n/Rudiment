import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';
import { dispatchMidiHit, installMidiDrumInput } from './adaptive-input';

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
          const read = original.call(value);
          const release = new Promise<void>((resolve) => pending.push(resolve));
          const saved = await read;
          await release;
          return saved;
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
  await seedSettings(page, { bpm: 120, countInBars: 2 });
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
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover').getByLabel('Count-in')).toHaveValue('2');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
});

test('exercise defaults, Coach defaults and the auto-reset toggle survive hydration', async ({ page }) => {
  await seedSettings(page, {
    bpm: 120,
    countInBars: 2,
    selectedBars: [1],
    loops: 4,
    repeatBarUntilGood: true,
    repeatTolerance: 'strict',
    autoResetOnMiss: true,
    adaptive: { minBpm: 45 },
  });
  await holdSettingsRead(page);
  await page.goto('/');
  const reset = page.locator('#restart-button');
  await expect(reset).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('Shift+R');
  await reset.click();
  await reset.click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  const settings = page.locator('#settings-dialog');
  await settings.getByRole('button', { name: 'Restore defaults', exact: true }).click();
  await settings.getByRole('button', { name: 'Close settings', exact: true }).click();

  await page.evaluate(() => (window as unknown as { __releaseSettings: () => void }).__releaseSettings());
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover').getByLabel('Count-in')).toHaveValue('2');
  await page.getByLabel('Close metronome settings').click();
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await expect(reset).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2', { exact: true })).not.toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await expect(page.locator('#loop-control-trigger')).toHaveAccessibleName('Loops: 1/1 LOOPS');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(settings.getByLabel('Repeat tolerance')).toHaveValue('standard');
  await expect(settings.getByLabel('Repeat bar until Good')).not.toBeChecked();
  await expect(settings.getByLabel(/Minimum BPM/)).toHaveValue('30');
});

test('late legacy snare settings do not replace a newly learned kick mapping', async ({ page }) => {
  await seedSettings(page, { snareNote: 40, snareChannel: 10, countInBars: 2 });
  await holdSettingsRead(page);
  await installMidiDrumInput(page);
  await page.goto('/');
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  const onboarding = page.locator('#onboarding');
  await onboarding.getByRole('button', { name: 'Learn kick' }).click();
  await dispatchMidiHit(page, [0x99, 60, 100]);
  await expect(onboarding.getByText('kick · note 60, channel 10')).toBeVisible();
  await page.evaluate(() => (window as unknown as { __releaseSettings: () => void }).__releaseSettings());
  await onboarding.getByRole('button', { name: 'Enter practice workspace' }).click();
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover').getByLabel('Count-in')).toHaveValue('2');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(onboarding.getByText('kick · note 60, channel 10')).toBeVisible();
});
