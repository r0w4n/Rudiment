import { fixedExerciseTest as test, expect, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';

type Rudiment = {
  loadSessions(): Promise<unknown[]>;
  saveSession(record: unknown): Promise<void>;
};

const sessionRecord = (id: string) => ({
  id,
  endedAt: '2026-12-28T12:00:00Z',
  exerciseId: 'f01_singles_quarters',
  exerciseTitle: 'Singles - quarters',
  exerciseHash: 'builtin-f01',
  bpm: 120,
  inputMode: 'demo',
  scoringVersion: 'v3',
  toleranceMs: 60,
  latencyMs: 0,
  summary: {
    score: 80,
    matched: 8,
    expected: 10,
    missed: 2,
    extras: 0,
    wrong_instrument: 0,
    mean_abs_error_ms: 20,
    signed_mean_error_ms: 0,
    timing_consistency_ms: 10,
    scoring_version: 'v3',
    results: [],
  },
  observed: [],
  schemaVersion: 1,
  mode: 'performance',
});

const playFullPerformance = async (page: import('@playwright/test').Page) => {
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let index = 0; index < 32; index++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
};

// Issue 776: an IndexedDB rejection must not be presented as stored history.
// The result may still be shown, but it is marked as not saved and it does not
// count towards the stored performances.
test('a rejected performance write is reported and not counted as stored', async ({ page }) => {
  await page.addInitScript(() => {
    const original = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (value: unknown, key?: IDBValidKey) {
      if (this.name === 'sessions') {
        throw new DOMException('simulated quota', 'QuotaExceededError');
      }
      return original.call(this, value, key);
    };
  });
  await page.goto('/');
  await playFullPerformance(page);
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible();
  await expect(resultDialog.getByRole('alert')).toContainText(/not saved/i);
  expect(
    await page.evaluate(
      async () => (await (window as unknown as { rudiment: Rudiment }).rudiment.loadSessions()).length,
    ),
  ).toBe(0);

  await resultDialog.getByRole('button', { name: 'Close session results' }).click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByText('0 completed performance(s) stored only in this browser.')).toBeVisible();
});

// Issue 778: a failed history read must not look like genuinely empty history.
// The last good index stays visible and the failure is reported.
test('a failed history read is reported and keeps the last good history', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(
    async (record) => (window as unknown as { rudiment: Rudiment }).rudiment.saveSession(record),
    sessionRecord('kept-session'),
  );
  await page.reload();
  await expect(page.locator('#view-toggle')).toBeVisible();

  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByText('1 completed performance(s) stored only in this browser.')).toBeVisible();

  // Only the sessions cursor fails; every other read keeps working.
  await page.evaluate(() => {
    const original = IDBObjectStore.prototype.openCursor;
    IDBObjectStore.prototype.openCursor = function (
      range?: IDBValidKey | IDBKeyRange | null,
      direction?: IDBCursorDirection,
    ) {
      if (this.name === 'sessions') {
        return {
          then(_resolve: unknown, reject: (error: unknown) => void) {
            reject(new DOMException('simulated read failure', 'UnknownError'));
          },
        } as unknown as IDBRequest<IDBCursorWithValue | null>;
      }
      return original.call(this, range, direction);
    };
  });

  const chooser = page.waitForEvent('filechooser');
  await page.locator('#import-history').click();
  await (
    await chooser
  ).setFiles({
    name: 'empty.json',
    mimeType: 'application/json',
    buffer: Buffer.from('{"schemaVersion":1,"records":[]}'),
  });
  await expect(
    page
      .getByRole('dialog', { name: 'Sound & drums' })
      .getByRole('alert')
      .filter({ hasText: /could not be read/i }),
  ).toBeVisible();
  // The last successful index stays authoritative instead of collapsing to 0.
  await expect(page.getByText('1 completed performance(s) stored only in this browser.')).toBeVisible();
});

test('a failed startup history read can be retried without reloading', async ({ page }) => {
  await page.addInitScript(() => {
    const original = IDBObjectStore.prototype.openCursor;
    IDBObjectStore.prototype.openCursor = function (...args) {
      if (this.name === 'sessions') throw new DOMException('temporary read failure', 'UnknownError');
      return original.apply(this, args);
    };
    (window as unknown as { __restoreHistoryRead: () => void }).__restoreHistoryRead = () => {
      IDBObjectStore.prototype.openCursor = original;
    };
  });
  await page.goto('/');
  await expect(page.getByRole('alert').filter({ hasText: /History could not be read/ })).toBeVisible();
  await page.evaluate(() => (window as unknown as { __restoreHistoryRead: () => void }).__restoreHistoryRead());
  await page.getByRole('button', { name: 'Retry history load' }).click();
  await expect(page.getByRole('button', { name: 'Retry history load' })).toHaveCount(0);
});
