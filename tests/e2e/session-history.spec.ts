// Split from rudiment.spec.ts by feature area (issue 461).
import { readFileSync } from 'node:fs';
import { test, expect, setCountIn } from './fixtures';
import { expectTopNavTouchReady, setTempo } from './rudiment-helpers';

test('automatic results preference persists without disabling recorded sessions', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  const preference = page.getByLabel('Automatically show session statistics');
  await expect(preference).toBeChecked();
  await preference.uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect
    .poll(() => page.evaluate(async () => (await (window as any).rudiment.loadSettings()).autoShowStatistics))
    .toBe(false);
  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(preference).not.toBeChecked();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect
    .poll(() => page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length), { timeout: 10000 })
    .toBe(1);
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toBeHidden();
  await page.getByRole('button', { name: 'Stats' }).click();
  await expect(page.getByRole('dialog', { name: 'Performance history' }).locator('.stats-session')).toHaveCount(1);
});

test('historical sessions open their own saved results and return to history', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async () => {
    for (const [index, score] of [42, 89].entries())
      await (window as any).rudiment.saveSession({
        id: `history-${index}`,
        endedAt: `2026-11-10T18:0${index}:00Z`,
        exerciseId: `exercise-${index}`,
        exerciseTitle: `Exercise ${index}`,
        exerciseHash: `hash-${index}`,
        bpm: 80 + index,
        inputMode: 'demo',
        scoringVersion: 'v3',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          score,
          matched: 8,
          expected: 10,
          missed: 2,
          extras: index,
          wrong_instrument: 0,
          mean_abs_error_ms: 20,
          signed_mean_error_ms: 0,
          timing_consistency_ms: 10,
          scoring_version: 'v3',
          results: [],
        },
        ...(index === 0 ? {} : { observed: [], schemaVersion: 1 }),
        mode: 'performance',
      });
    await (window as any).rudiment.saveSession({ id: 'incomplete-record' });
  });
  await page.reload();
  await page.getByRole('button', { name: 'Stats' }).click();
  const history = page.getByRole('dialog', { name: 'Performance history' });
  await expect(history.locator('.stats-session')).toHaveCount(2);
  await expect(history.getByRole('status')).toContainText('1 incomplete historical record');
  await expect(page.getByRole('button', { name: 'Close statistics' })).toBeFocused();
  for (const [index, score] of [
    [0, 42],
    [1, 89],
  ]) {
    const entry = history.getByRole('button', { name: new RegExp(`Exercise ${index}`) });
    if (index === 0) {
      await entry.focus();
      await page.keyboard.press('Space');
    } else await entry.click();
    const result = page.getByRole('dialog', { name: 'Session Complete' });
    await expect(result).toContainText(`Exercise ${index} · ${80 + index} BPM`);
    await expect(result.locator('.summary-score strong')).toHaveText(String(score));
    await expect(result).toContainText(`${index} extra`);
    await expect(result.getByRole('button', { name: 'Perform again' })).toBeHidden();
    await result.getByRole('button', { name: 'Back to history' }).click();
    await expect(history).toBeVisible();
  }
});

test('historical progress includes every earlier session of the same exercise', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async () => {
    for (const [index, score] of [48, 62, 71, 68, 85].entries())
      await (window as any).rudiment.saveSession({
        id: `progress-${index + 1}`,
        endedAt: `2026-11-10T18:0${index}:00Z`,
        exerciseId: 'same-midi',
        exerciseTitle: 'Shared title',
        exerciseHash: 'midi-hash',
        bpm: 80 + index * 10,
        inputMode: 'demo',
        scoringVersion: index === 1 ? 'v2' : 'v3',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          score,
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
    await (window as any).rudiment.saveSession({
      id: 'other',
      endedAt: '2026-11-10T18:02:30Z',
      exerciseId: 'other-midi',
      exerciseTitle: 'Shared title',
      exerciseHash: 'other-hash',
      bpm: 80,
      inputMode: 'demo',
      scoringVersion: 'v3',
      toleranceMs: 60,
      latencyMs: 0,
      summary: {
        score: 99,
        matched: 1,
        expected: 1,
        missed: 0,
        extras: 0,
        wrong_instrument: 0,
        mean_abs_error_ms: null,
        signed_mean_error_ms: null,
        scoring_version: 'v3',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
    });
  });
  await page.reload();
  await page.getByRole('button', { name: 'Stats' }).click();
  const history = page.getByRole('dialog', { name: 'Performance history' });
  await expect(history.locator('.stats-session')).toHaveCount(6);
  for (const [score, expected] of [
    [68, [48, 62, 71, 68]],
    [85, [48, 62, 71, 68, 85]],
  ] as Array<[number, number[]]>) {
    await history
      .locator('.stats-session')
      .filter({ hasText: `${score}/100` })
      .click();
    const result = page.getByRole('dialog', { name: 'Session Complete' });
    await expect(result.locator('.summary-score strong')).toHaveText(String(score));
    await expect(result.locator('.progress-point')).toHaveCount(expected.length);
    expect(
      await result
        .locator('.progress-point')
        .evaluateAll((points) => points.map((point) => Number(point.getAttribute('data-score')))),
    ).toEqual(expected);
    await expect(result.locator('.progress-point.latest')).toHaveAttribute('data-score', String(score));
    await expect(result.locator('.progress-session-tick')).toHaveCount(expected.length);
    await expect(result.locator('.progress-session-label')).toHaveCount(0);
    await result.getByRole('button', { name: 'Back to history' }).click();
  }
});

test('history paging keeps tied records once each and preserves their detail', async ({ page }) => {
  await page.goto('/');
  const ids = Array.from({ length: 21 }, (_, index) => `tie-${String(index).padStart(2, '0')}`);
  await page.evaluate(async (ids) => {
    // Every record shares one endedAt, so only the id tie-break decides the
    // order. Save them out of order to prove the order comes from the store,
    // not from insertion sequence.
    const order = [...ids].reverse();
    for (const id of order) {
      const index = ids.indexOf(id);
      await (window as any).rudiment.saveSession({
        id,
        endedAt: '2026-11-10T18:00:00Z',
        exerciseId: 'tied-midi',
        exerciseTitle: `Tied record ${String(index).padStart(2, '0')}`,
        exerciseHash: 'tied-hash',
        bpm: 80,
        inputMode: 'demo',
        scoringVersion: 'v3',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          score: index,
          matched: 1,
          expected: 1,
          missed: 0,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: 20,
          signed_mean_error_ms: 0,
          timing_consistency_ms: 10,
          scoring_version: 'v3',
          results: [{ marker: index }],
        },
        observed: [{ marker: index }],
        schemaVersion: 1,
        mode: 'performance',
      });
    }
  }, ids);
  await page.reload();
  await page.getByRole('button', { name: 'Stats' }).click();
  const history = page.getByRole('dialog', { name: 'Performance history' });
  await expect(history.locator('.stats-overview article').filter({ hasText: 'SESSIONS' }).locator('strong')).toHaveText(
    '21',
  );
  // The 20-record first page plus the 1-record remainder: both pages load once.
  expect(await page.evaluate(() => (window as any).rudiment.sessionLoadStats())).toMatchObject({
    pages: 2,
    records: 21,
    peakRecords: 20,
    finished: true,
  });
  // The recent list shows the newest eight in reverse id order (all tied).
  await expect(history.locator('.stats-session strong')).toHaveText(
    ids
      .slice(13)
      .reverse()
      .map((id) => `Tied record ${id.slice(4)}`),
  );
  // Reloading lost and duplicated nothing: every id is present exactly once in
  // key order, and each record's split-out detail is unchanged.
  const loaded = await page.evaluate(async () => {
    const records = await (window as any).rudiment.loadSessionPage(null, 100);
    const details = [];
    for (const record of records) details.push(await (window as any).rudiment.loadSessionDetail(record.id));
    return { ids: records.map((record: any) => record.id), details };
  });
  expect(loaded.ids).toEqual(ids);
  expect(loaded.details.map((detail: any) => [detail.id, detail.observed[0].marker, detail.results[0].marker])).toEqual(
    ids.map((id, index) => [id, index, index]),
  );
  // Export rejoins the same detail, unchanged by the paged load.
  const downloadPromise = page.waitForEvent('download');
  await page.evaluate(() => (window as any).rudiment.exportHistory());
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe('rudiment-history.json');
  const exported = JSON.parse(readFileSync(await download.path(), 'utf8'));
  expect(exported.map((record: any) => record.id)).toEqual(ids);
  expect(exported.map((record: any) => [record.observed[0].marker, record.summary.results[0].marker])).toEqual(
    ids.map((_, index) => [index, index]),
  );
});

test('top controls remain interactive in browser fullscreen', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => {
    document.querySelector('.score-card')!.addEventListener(
      'click',
      (event) => {
        event.preventDefault();
        void document.documentElement.requestFullscreen().catch((error) => {
          (window as any).__fullscreenError = String(error);
        });
      },
      { once: true },
    );
  });
  await page.locator('.score-card').click();
  const fullscreenError = await page.evaluate(() => (window as any).__fullscreenError);
  test.skip(
    fullscreenError === 'TypeError: not granted',
    `Fullscreen API was rejected by the browser: ${fullscreenError}`,
  );
  expect(fullscreenError).toBeUndefined();
  await expect.poll(() => page.evaluate(() => Boolean(document.fullscreenElement))).toBe(true);
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await expect(page.getByRole('dialog', { name: 'Exercise library' })).toBeVisible();
  await page.getByRole('button', { name: 'Close exercise library' }).click();
  await page.getByRole('button', { name: 'Stats' }).click();
  await expect(page.getByRole('dialog', { name: 'Performance history' })).toBeVisible();
  await page.getByRole('button', { name: 'Close statistics' }).click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByRole('dialog', { name: 'Sound & drums' })).toBeVisible();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expectTopNavTouchReady(page);
  await page.evaluate(() => document.exitFullscreen());
});

test('top navigation controls provide 44px touch targets with unobstructed hit areas', async ({ page }) => {
  await page.goto('/');
  await expectTopNavTouchReady(page);
});

// iPadOS WebKit keeps stale tap hit-test geometry for composited layers
// (backdrop-filter / position:fixed) after a viewport resize, which made
// top navigation and dialog close buttons need 5-10 taps in full-screen.
// These layers must never rely on backdrop-filter again.
test('dialog overlays do not use backdrop-filter', async ({ page }) => {
  await page.goto('/');
  const selectors = ['.drawer-backdrop', '.stats-backdrop', '.result-backdrop', '.delete-confirm-backdrop'];
  await expect
    .poll(() =>
      page.evaluate(
        (expected) => expected.slice(0, 3).every((selector) => document.querySelector(selector)),
        selectors,
      ),
    )
    .toBe(true);
  const results = await page.evaluate(
    (expectedSelectors) =>
      expectedSelectors.map((selector) => {
        const element = document.querySelector(selector);
        return {
          selector,
          present: Boolean(element),
          backdropFilter: element ? getComputedStyle(element).backdropFilter : 'none',
        };
      }),
    selectors,
  );
  for (const result of results) {
    expect(result.backdropFilter, `${result.selector} backdrop-filter`).toBe('none');
  }
  expect(results.filter((result) => result.present).map((result) => result.selector)).toEqual([
    '.drawer-backdrop',
    '.stats-backdrop',
    '.result-backdrop',
  ]);
});

test.describe('iPad landscape touch navigation', () => {
  test.use({ viewport: { width: 1194, height: 834 }, hasTouch: true });

  test('top navigation controls open and close dialogs with single taps', async ({ page }) => {
    await page.goto('/');
    await page.locator('#stats-trigger').tap();
    await expect(page.getByRole('dialog', { name: 'Performance history' })).toBeVisible();
    await page.getByRole('button', { name: 'Close statistics' }).tap();
    await page.locator('#settings-trigger').tap();
    await expect(page.getByRole('dialog', { name: 'Sound & drums' })).toBeVisible();
    await page.getByRole('button', { name: 'Close settings' }).first().tap();
    await page.locator('#midi-library-trigger').tap();
    await expect(page.getByRole('dialog', { name: 'Exercise library' })).toBeVisible();
    await page.getByRole('button', { name: 'Close exercise library' }).tap();
    await expectTopNavTouchReady(page);
  });

  test('touch targets stay aligned with visible controls in browser fullscreen', async ({ page }) => {
    await page.goto('/');
    await page.evaluate(() => {
      document.querySelector('.score-card')!.addEventListener(
        'click',
        (event) => {
          event.preventDefault();
          void document.documentElement.requestFullscreen().catch((error) => {
            (window as any).__fullscreenError = String(error);
          });
        },
        { once: true },
      );
    });
    await page.locator('.score-card').tap();
    const fullscreenError = await page.evaluate(() => (window as any).__fullscreenError);
    test.skip(
      fullscreenError === 'TypeError: not granted',
      `Fullscreen API was rejected by the browser: ${fullscreenError}`,
    );
    expect(fullscreenError).toBeUndefined();
    await expect.poll(() => page.evaluate(() => Boolean(document.fullscreenElement))).toBe(true);
    await expectTopNavTouchReady(page);
    await page.evaluate(() => document.exitFullscreen());
  });
});
