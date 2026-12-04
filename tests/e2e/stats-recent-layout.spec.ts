import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 177: on narrow screens long imported-MIDI exercise titles used to push
// the score column beyond the right edge of the statistics modal. The info
// column must shrink with an ellipsised title while every score stays fully
// visible, right-aligned, and identical in vertical position across rows.
const saveSessions = async (page: Page) => {
  await page.evaluate(async () => {
    const summary = (score: number) => ({
      score, matched: 8, expected: 10, missed: 2, extras: 0, wrong_instrument: 0,
      mean_abs_error_ms: 20, signed_mean_error_ms: 0, timing_consistency_ms: 10,
      scoring_version: 'v3', results: [],
    });
    await (window as any).rudiment.saveSession({
      id: 'long-title', endedAt: '2026-11-10T18:00:00Z', exerciseId: 'imported-1',
      exerciseTitle: 'EarDrum_3bars_Semiquavers_2bars_Crotchet_Triplets_60BPM_RL',
      exerciseHash: 'hash-long', bpm: 60, inputMode: 'midi', scoringVersion: 'v3',
      toleranceMs: 60, latencyMs: 0, summary: summary(100), observed: [],
      schemaVersion: 1, mode: 'performance',
    });
    await (window as any).rudiment.saveSession({
      id: 'short-title', endedAt: '2026-11-10T18:01:00Z', exerciseId: 'bundled-1',
      exerciseTitle: 'Single strokes', exerciseHash: 'hash-short', bpm: 80,
      inputMode: 'demo', scoringVersion: 'v3', toleranceMs: 60, latencyMs: 0,
      summary: summary(0), observed: [], schemaVersion: 1, mode: 'performance',
    });
  });
  await page.reload();
};

const openHistory = async (page: Page) => {
  await page.getByRole('button', { name: 'Stats' }).click();
  const history = page.getByRole('dialog', { name: 'Performance history' });
  await expect(history.locator('.stats-session')).toHaveCount(2);
  return history;
};

const layout = (page: Page) =>
  page.evaluate(() => {
    const modal = document.querySelector('#stats-dialog')!;
    const rows = [...document.querySelectorAll('.stats-session')].map(button => {
      const info = button.querySelector('span')!;
      const title = button.querySelector('strong')!;
      const score = button.querySelector('b')!;
      const box = (element: Element) => {
        const rect = element.getBoundingClientRect();
        return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
      };
      return {
        title: box(title),
        titleScroll: title.scrollWidth,
        titleClient: title.clientWidth,
        titleText: title.textContent,
        info: box(info),
        score: box(score),
        scoreText: score.textContent,
      };
    });
    return {
      modal: {
        scrollWidth: modal.scrollWidth,
        clientWidth: modal.clientWidth,
        box: modal.getBoundingClientRect(),
      },
      documentOverflow: document.documentElement.scrollWidth > document.documentElement.clientWidth,
      rows,
    };
  });

for (const width of [320, 390]) {
  test(`recent sessions keep scores visible and truncate long titles at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 720 });
    await page.goto('/');
    await saveSessions(page);
    const history = await openHistory(page);
    const state = await layout(page);

    // No horizontal overflow anywhere in the modal or the document.
    expect(state.modal.scrollWidth, 'modal horizontal scroll').toBeLessThanOrEqual(state.modal.clientWidth);
    expect(state.documentOverflow, 'document horizontal overflow').toBe(false);

    // Scores are fully inside the modal, on one line, and share the same
    // right edge (right-aligned column) across all rows.
    for (const row of state.rows) {
      expect(row.score.right, 'score right edge inside modal').toBeLessThanOrEqual(state.modal.box.right);
      expect(row.score.left, 'score left edge inside modal').toBeGreaterThanOrEqual(state.modal.box.left);
      expect(row.scoreText).toMatch(/^(0|100)\/100$/);
    }
    const rightEdges = state.rows.map(row => Math.round(row.score.right));
    expect(new Set(rightEdges).size, 'scores share one right-aligned edge').toBe(1);

    // Long imported filename is truncated with an ellipsis but the stored
    // title remains in the DOM for assistive technologies.
    const longRow = state.rows.find(row => row.titleText?.startsWith('EarDrum'))!;
    const shortRow = state.rows.find(row => row.titleText === 'Single strokes')!;
    expect(longRow.titleText).toBe('EarDrum_3bars_Semiquavers_2bars_Crotchet_Triplets_60BPM_RL');
    expect(longRow.titleScroll, 'long title overflows its box').toBeGreaterThan(longRow.titleClient);
    expect(await history.locator('.stats-session strong').first().evaluate(
      element => getComputedStyle(element).textOverflow,
    )).toBe('ellipsis');
    // The info column stayed inside the modal while shrinking.
    expect(longRow.info.right, 'info column inside modal').toBeLessThanOrEqual(state.modal.box.right);

    // Ordinary short titles are unaffected (no truncation, one line).
    expect(shortRow.titleScroll, 'short title fits without truncation').toBeLessThanOrEqual(shortRow.titleClient);
    expect(shortRow.scoreText).toBe('0/100');
  });
}

test('recent sessions layout is unchanged on desktop', async ({ page }) => {
  await page.goto('/');
  await saveSessions(page);
  const history = await openHistory(page);
  const state = await layout(page);
  expect(state.modal.scrollWidth).toBeLessThanOrEqual(state.modal.clientWidth);
  expect(state.documentOverflow).toBe(false);
  const rightEdges = state.rows.map(row => Math.round(row.score.right));
  expect(new Set(rightEdges).size).toBe(1);
  const longRow = state.rows.find(row => row.titleText?.startsWith('EarDrum'))!;
  // Desktop is wide enough that even the long filename fits untruncated.
  expect(longRow.titleScroll).toBeLessThanOrEqual(longRow.titleClient);
});
