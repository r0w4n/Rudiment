import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 444: diagnosis observes every completed musical repetition of an
// ordinary loop run. A four-loop run must supply four independent attempts
// (not one), and continuous looping must surface the same recommendation while
// the transport is still running, without a manual stop/restart.
//
// One short bar at 240 BPM keeps each repetition near one second. No hits are
// played, so every repetition repeats the same persistent weakness and the
// policy's existing evidence requirements are reached after four repetitions.

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

async function selectLoops(page: Page, count: '4' | '0') {
  await page.locator('#loop-control-trigger').click();
  const name = count === '0' ? '∞ LOOPS' : '4 LOOPS';
  await page.getByRole('button', { name, exact: true }).click();
}

async function prepareSingleBar(page: Page, count: '4' | '0') {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Select one bar so a repetition is short and deterministic.
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await selectLoops(page, count);
}

const suggestion = (page: Page) =>
  page.getByRole('region', { name: 'Practice suggestion' });

test('four finite loops supply one diagnosis attempt each', async ({ page }) => {
  await prepareSingleBar(page, '4');
  await page.getByRole('button', { name: /Start practice/ }).click();
  // Four separate repetitions reach the policy's evidence threshold in one
  // four-loop run; a single folded observation would never get there.
  await expect(suggestion(page)).toBeVisible({ timeout: 20_000 });
  await expect(
    suggestion(page).getByRole('button', { name: /Start focused practice: bars 1-1/ }),
  ).toBeVisible();
});

test('infinite looping surfaces a suggestion without stopping the transport', async ({
  page,
}) => {
  await prepareSingleBar(page, '0');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(suggestion(page)).toBeVisible({ timeout: 20_000 });
  // Still looping: the suggestion is surfaced at a loop boundary, it does not
  // end or pause the run.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  await suggestion(page).getByRole('button', { name: 'Dismiss' }).click();
  await expect(suggestion(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // Keep looping for several more repetitions. The evidence counts grow with
  // every failing repetition, but the dismissed section and conditions are
  // unchanged, so the suggestion must stay away instead of returning after one
  // repetition.
  await page.waitForTimeout(4_000);
  await expect(suggestion(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('accepting during infinite looping enters focused practice at a boundary', async ({
  page,
}) => {
  await prepareSingleBar(page, '0');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(suggestion(page)).toBeVisible({ timeout: 20_000 });
  const focused = page.getByRole('region', { name: 'Focused practice trial' });
  await suggestion(page)
    .getByRole('button', { name: /Start focused practice: bars 1-1/ })
    .click();
  // The request is applied at the next musical boundary, through the existing
  // execution start, and never by mutating the live attempt mid-bar.
  await expect(focused).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('Coach off shows no Coach cue, clue, plan or follow-up during ordinary looping', async ({ page }) => {
  await prepareSingleBar(page, '4');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await page.waitForTimeout(6_000);
  await expect(page.locator('.coach-cue')).toHaveCount(0);
  await expect(page.locator('.coach-clue')).toHaveCount(0);
  await expect(page.locator('.coach-followup')).toHaveCount(0);
  await expect(page.locator('.coach-plan')).toHaveCount(0);
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
});
