import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 770: the settled-attempt diagnosis and its focused-practice offer are
// Coach pedagogical prompts. With Coach off, ordinary isolated practice must
// stay quiet: four finite loops and continuous looping may collect no
// suggestions, and no unsolicited drill may be offered.
//
// One short bar at 240 BPM keeps each repetition near one second. No hits are
// played, so before the Coach boundary was enforced every repetition repeated
// the same persistent weakness and the policy surfaced a suggestion after
// four repetitions (issue 444).
// The diagnosis policy's own behaviour keeps its Rust unit coverage in
// crates/core/src/learning/diagnosis.rs.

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

const suggestion = (page: Page) => page.getByRole('region', { name: 'Practice suggestion' });
const focusedTrial = (page: Page) => page.getByRole('region', { name: 'Focused practice trial' });

test('Coach off offers no focused work after four finite loops', async ({ page }) => {
  await prepareSingleBar(page, '4');
  await page.getByRole('button', { name: /Start practice/ }).click();
  // Four repetitions complete inside this window. The suggestion used to
  // appear once the policy's evidence threshold was reached.
  await page.waitForTimeout(6_000);
  await expect(suggestion(page)).toHaveCount(0);
  await expect(focusedTrial(page)).toHaveCount(0);
});

test('Coach off offers no focused work during continuous looping', async ({ page }) => {
  await prepareSingleBar(page, '0');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await page.waitForTimeout(6_000);
  // Still looping and still quiet: no suggestion, no drill, no pause.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(suggestion(page)).toHaveCount(0);
  await expect(focusedTrial(page)).toHaveCount(0);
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
  await expect(suggestion(page)).toHaveCount(0);
});
