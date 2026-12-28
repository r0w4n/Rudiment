import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Recovery B: Coach off is silent practice, full stop. Isolating a bar and
// looping it in non-Coach practice must never surface a Coach practice
// suggestion or focused-practice trial, on finite or infinite loops.
//
// One short bar at 240 BPM keeps each repetition near one second. No hits are
// played, so the old diagnosis policy would have reached its evidence
// threshold after four repetitions.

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

test('Coach off keeps four isolated bar loops free of coaching language', async ({ page }) => {
  await prepareSingleBar(page, '4');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  // Four separate repetitions take about four seconds at 240 BPM. The old
  // diagnosis path surfaced a suggestion in this window.
  await page.waitForTimeout(6_000);
  await expect(page.locator('.diagnosis-prompt')).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Practice suggestion' })).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Focused practice trial' })).toHaveCount(0);
  await expect(page.locator('.coach-cue')).toHaveCount(0);
});

test('Coach off keeps infinite isolated looping and bar isolation silent', async ({ page }) => {
  await prepareSingleBar(page, '0');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await page.waitForTimeout(6_000);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.diagnosis-prompt')).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Practice suggestion' })).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Focused practice trial' })).toHaveCount(0);
  await expect(page.locator('.coach-cue')).toHaveCount(0);
});
