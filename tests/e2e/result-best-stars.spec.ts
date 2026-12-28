import { fixedExerciseTest as test, expect, setCountIn} from './fixtures';

// Issue 279: the Session Complete screen shows the exercise's best-ever
// achievement, not the latest attempt's stars. A weaker session must never
// visually reduce an earlier earned star rating, and the personal-best score
// stays clearly distinguished from the current session's score.

// Seeds the saved history with a three-gold-star performance (score 99) and an
// older two-star attempt (score 80) for the startup exercise, both before the
// app opens the database.
async function seedBestHistory(page: import('@playwright/test').Page) {
  await page.addInitScript(() => {
    if (localStorage.getItem('rudiment-best-stars-seeded')) return;
    localStorage.setItem('rudiment-best-stars-seeded', 'true');
    const request = indexedDB.open('rudiment', 2);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
      if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
      if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
      if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
    };
    request.onsuccess = () => {
      const db = request.result;
      const transaction = db.transaction(['sessions'], 'readwrite');
      const store = transaction.objectStore('sessions');
      const entries: Array<[string, number]> = [
        ['single-paradiddle', 80],
        ['single-paradiddle', 99],
      ];
      entries.forEach(([exerciseId, score], index) => {
        store.put({
          id: `best-star-seed-${index}`,
          endedAt: `2026-01-01T00:00:${String(index + 1).padStart(2, '0')}Z`,
          exerciseId,
          exerciseTitle: exerciseId,
          exerciseHash: '',
          bpm: 240,
          inputMode: 'demo',
          scoringVersion: 'v4',
          toleranceMs: 35,
          latencyMs: 0,
          summary: {
            score,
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
      transaction.oncomplete = () => db.close();
    };
  });
}

async function setTempo(page: import('@playwright/test').Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

test('a weaker completed session keeps the exercise’s best-achievement stars', async ({ page }) => {
  await seedBestHistory(page);
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise(resolve => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise(resolve => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: 15000 });

  // The stars represent the highest eligible recorded achievement at this
  // tempo, labelled so it cannot be confused with this session's own result.
  await expect(resultDialog.locator('.summary-best-label')).toHaveText('Best at 240 BPM');
  await expect(resultDialog.locator('.summary-stars')).toHaveAttribute(
    'aria-label',
    'Best achievement: 3 of 3 gold stars',
  );
  await expect(resultDialog.locator('.summary-best-score')).toHaveText(
    'Personal best at this tempo · 99 / 100',
  );
  // The current run keeps its own star display, separate from the best.
  await expect(resultDialog.locator('.summary-run-stars')).toHaveAttribute(
    'aria-label',
    /^This run: /,
  );

  // The session statistics remain the actual results of this attempt.
  const sessionScore = Number(await resultDialog.locator('.summary-score strong').textContent());
  expect(sessionScore).toBeGreaterThanOrEqual(0);
  expect(sessionScore).toBeLessThanOrEqual(100);
  await expect(resultDialog.locator('.breakdown-row')).toHaveCount(5);
});
