import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 306: saved settings must never be overwritten by defaults after a
// failed or partially malformed load, and a failed IndexedDB write must be
// visible instead of being reported as success. Reset keeps history and
// imported files unless those are explicitly cleared elsewhere.

type Seed = {
  settings?: Record<string, unknown>;
  sessions?: Record<string, unknown>[];
  imports?: Record<string, unknown>[];
};

// Seed IndexedDB from a same-origin 404 page: the app itself never runs there,
// so nothing autosaves over the seed before the real page loads.
async function seed(page: Page, seed: Seed) {
  await page.goto('/__settings-persistence-seed');
  await page.evaluate(async (values: Seed) => {
    await new Promise<void>((resolve, reject) => {
      const request = indexedDB.open('rudiment', 2);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
        if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
        if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const db = request.result;
        const stores = ['sessions', 'settings', 'imports'].filter(store => db.objectStoreNames.contains(store));
        const tx = db.transaction(stores, 'readwrite');
        if (values.settings) tx.objectStore('settings').put({ key: 'app', value: values.settings });
        for (const record of values.sessions ?? []) tx.objectStore('sessions').put(record);
        for (const record of values.imports ?? []) tx.objectStore('imports').put(record);
        tx.oncomplete = () => { db.close(); resolve(); };
        tx.onerror = () => reject(tx.error);
        tx.onabort = () => reject(tx.error);
      };
    });
  }, seed);
}

async function readStore(page: Page, store: string, key?: string | number) {
  return page.evaluate(([store, key]) => new Promise<unknown>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      const tx = db.transaction(store, 'readonly');
      const objectStore = tx.objectStore(store);
      const read = key === undefined ? objectStore.getAll() : objectStore.get(key);
      read.onerror = () => reject(read.error);
      read.onsuccess = () => resolve(read.result);
    };
  }), [store, key] as const);
}

async function readSettings(page: Page) {
  return (await readStore(page, 'settings', 'app')) as { value?: Record<string, unknown> } | undefined;
}

test('a malformed saved field keeps valid settings and is not overwritten by autosave', async ({ page }) => {
  await seed(page, {
    settings: {
      bpm: 111,
      snareReferenceMode: 'notes',
      // Wrong type for a required precision field: the whole-record parse
      // used to fail, reload 60 BPM and let autosave replace the record.
      precision: { schema_version: 'not-a-number' },
    },
  });
  await page.goto('/');

  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('111');

  // The autosave debounce rewrites the recovered record with a valid precision
  // state, but the valid BPM and reference mode survive.
  await expect.poll(async () => (await readSettings(page))?.value?.bpm).toBe(111);
  await expect.poll(async () => typeof ((await readSettings(page))?.value?.precision as { schema_version?: unknown })?.schema_version).toBe('number');
  const saved = (await readSettings(page))?.value;
  expect(saved?.snareReferenceMode).toBe('notes');

  // The recovered record survives a reload: the valid tempo is not replaced by
  // the 60 BPM default on the next load.
  await page.reload();
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('111');
});

test('a rejected settings transaction surfaces an error instead of reporting success', async ({ page }) => {
  await page.addInitScript(() => {
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (this: IDBObjectStore, value: unknown, key?: IDBValidKey) {
      if (this.name === 'settings' && (value as { key?: string })?.key === 'app') {
        throw new DOMException('Quota exceeded', 'QuotaExceededError');
      }
      return key === undefined ? put.call(this, value) : put.call(this, value, key);
    };
  });
  await page.goto('/');
  await expect(page.locator('.error-row')).toBeVisible();
  await expect(page.locator('.error-row')).toContainText('Settings could not be saved');
});

test('an aborted settings transaction surfaces an error instead of reporting success', async ({ page }) => {
  await page.addInitScript(() => {
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (this: IDBObjectStore, value: unknown, key?: IDBValidKey) {
      const request = key === undefined ? put.call(this, value) : put.call(this, value, key);
      if (this.name === 'settings' && (value as { key?: string })?.key === 'app') {
        // The request itself succeeds; only the transaction abort rejects, so
        // this fails unless persistence awaits the real transaction outcome.
        this.transaction.abort();
      }
      return request;
    };
  });
  await page.goto('/');
  await expect(page.locator('.error-row')).toBeVisible();
  await expect(page.locator('.error-row')).toContainText('Settings could not be saved');
});

test('reset settings keeps performance history and imported files', async ({ page }) => {
  await seed(page, {
    settings: { bpm: 123 },
    sessions: [{ id: 'kept-session', endedAt: 1, score: 90 }],
    imports: [{ hash: 'kept-import', name: 'kept.mid', bytes: [1, 2, 3], schemaVersion: 1 }],
  });
  await page.goto('/');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Reset settings & mappings' }).click();
  await page.locator('#reset-settings-dialog').getByRole('button', { name: 'Reset', exact: true }).click();

  await expect.poll(async () => (await readSettings(page))?.value?.bpm).toBe(60);
  expect(await readStore(page, 'sessions')).toHaveLength(1);
  expect(await readStore(page, 'imports')).toHaveLength(1);
});
