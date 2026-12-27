import { fixedExerciseTest as test, expect } from './fixtures';
import type { Page } from '@playwright/test';
import { readFile } from 'node:fs/promises';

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

test('auto-reset defaults off and persists when toggled from the stopped Reset button', async ({
  page,
}) => {
  await page.goto('/');
  const reset = page.locator('#restart-button');
  await expect(reset).toHaveAttribute('aria-pressed', 'false');
  expect((await readSettings(page))?.value?.autoResetOnMiss).not.toBe(true);

  await reset.click();
  await expect(reset).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(async () => (await readSettings(page))?.value?.autoResetOnMiss).toBe(true);

  await page.reload();
  await expect(page.locator('#restart-button')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('#restart-button')).toHaveClass(/auto-reset-armed/);
});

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

const historyRecord = (id: string, overrides: Record<string, unknown> = {}) => ({
  id,
  endedAt: '2026-11-10T18:00:00Z',
  exerciseId: 'exercise',
  exerciseTitle: 'Exercise',
  exerciseHash: 'hash',
  bpm: 80,
  inputMode: 'demo',
  scoringVersion: 'v3',
  toleranceMs: 60,
  latencyMs: 0,
  summary: { score: 80, matched: 8, expected: 10, missed: 2, extras: 0, wrong_instrument: 0, mean_abs_error_ms: 20, signed_mean_error_ms: 0, timing_consistency_ms: 10, scoring_version: 'v3', results: [] },
  observed: [],
  schemaVersion: 1,
  mode: 'performance',
  ...overrides,
});

test('history JSON import merges by id and is idempotent', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async (record) => (window as any).rudiment.saveSession(record), historyRecord('local'));

  const imported = [
    historyRecord('local', { summary: { ...historyRecord('local').summary, score: 90 } }),
    historyRecord('remote'),
  ];

  await page.getByRole('button', { name: 'Open settings' }).click();
  const chooser = page.waitForEvent('filechooser');
  await page.locator('#import-history').click();
  await (await chooser).setFiles({
    name: 'history.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify(imported)),
  });
  await expect(page.getByText(/Imported 1 new and 1 updated performance/)).toBeVisible();
  expect(await readStore(page, 'sessions')).toHaveLength(2);

  // Importing the same file again changes nothing: ids are immutable facts.
  const repeat = page.waitForEvent('filechooser');
  await page.locator('#import-history').click();
  await (await repeat).setFiles({
    name: 'history.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify(imported)),
  });
  await expect(page.getByText(/Imported 0 new and 0 updated performance/)).toBeVisible();
  expect(await readStore(page, 'sessions')).toHaveLength(2);
});

test('history JSON import rejects a newer schema before writing', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  const chooser = page.waitForEvent('filechooser');
  await page.locator('#import-history').click();
  await (await chooser).setFiles({
    name: 'future.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ schemaVersion: 2, records: [] })),
  });
  await expect(page.getByText(/schema version 2/)).toBeVisible();
  expect(await readStore(page, 'sessions')).toHaveLength(0);
});

test('history JSON export round-trips through import', async ({ page }) => {
  await page.goto('/');
  const saved = historyRecord('round-trip', {
    observed: [
      { timestamp_ms: 100, instrument: 'snare', velocity: 90, source: 'demo', raw_note: 38, raw_channel: 0 },
    ],
    summary: {
      ...historyRecord('round-trip').summary,
      results: [
        { expected_id: 'hit-1', expected_beat: 1, observed_ms: 100, error_ms: 0, window_ms: 60, instrument: 'snare', judgement: 'perfect' },
      ],
    },
  });
  await page.evaluate(async (record) => (window as any).rudiment.saveSession(record), saved);

  await page.getByRole('button', { name: 'Open settings' }).click();
  const downloadPromise = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export JSON' }).click();
  const download = await downloadPromise;
  const exported = await readFile((await download.path())!, 'utf8');

  // Clear both stores through the UI so the import below is the only source.
  await page.getByRole('button', { name: 'Clear history', exact: true }).click();
  await page.locator('#clear-history-dialog').getByRole('button', { name: 'Clear history' }).click();
  await expect.poll(async () => ((await readStore(page, 'sessions')) as unknown[]).length).toBe(0);
  expect(await readStore(page, 'sessionDetails')).toHaveLength(0);

  const chooser = page.waitForEvent('filechooser');
  await page.locator('#import-history').click();
  await (await chooser).setFiles({
    name: 'rudiment-history.json',
    mimeType: 'application/json',
    buffer: Buffer.from(exported),
  });
  await expect(page.getByText(/Imported 1 new and 0 updated performance/)).toBeVisible();
  expect(await readStore(page, 'sessions')).toHaveLength(1);
  const details = (await readStore(page, 'sessionDetails')) as Array<{
    observed: unknown[];
    results: unknown[];
  }>;
  expect(details).toHaveLength(1);
  expect(details[0].observed).toHaveLength(1);
  expect(details[0].results).toHaveLength(1);
});

test('history JSON import rejects a malformed record without writing', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  const chooser = page.waitForEvent('filechooser');
  await page.locator('#import-history').click();
  await (await chooser).setFiles({
    name: 'malformed.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify([historyRecord('bad', { summary: {} })])),
  });
  await expect(page.getByText(/incomplete session summary/)).toBeVisible();
  expect(await readStore(page, 'sessions')).toHaveLength(0);
  expect(await readStore(page, 'sessionDetails')).toHaveLength(0);
});
