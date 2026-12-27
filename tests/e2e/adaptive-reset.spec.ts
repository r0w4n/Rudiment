import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';

// Issue 130: Reset during Adaptive Training must restart the current adaptive
// activity instead of initialising a new adaptive session. The active
// session's controller, tempo, scope and progression survive; only the
// transient attempt state is cleared, and the reset never consumes an attempt
// (no adaptive tempo decision is triggered by the reset itself).

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// Observable proxy for "an adaptive session is active": the loop control and
// individual bar checkboxes are disabled only while an adaptive session owns
// the run.
const sessionActive = (page: Page) =>
  page.locator('#loop-control-trigger').evaluate((element) => (element as HTMLButtonElement).disabled);

const tempoLabel = (page: Page) => page.locator('.visual-metronome-label');

test('full-sheet reset keeps the assessment session, tempo and scope', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const initial = await tempoLabel(page).textContent();
  expect(initial).toMatch(/BPM$/);

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');

  // Reset (keyboard shortcut "r") clears the transient attempt but must keep
  // the adaptive session, its tempo and the full-sheet scope. Before issue
  // 130 this teardown left the loop control enabled again.
  await page.keyboard.press('r');
  expect(await sessionActive(page)).toBe(true);
  await expect(tempoLabel(page)).toHaveText(initial!);
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');

  // The next start resumes the same activity instead of initialising a new
  // adaptive session at the original tempo.
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(tempoLabel(page)).toHaveText(initial!);
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');
});

test('single-bar reset keeps the chosen bar and tempo', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto('/');
  await disableCountIn(page);
  await setTempo(page, '90');
  await page.getByLabel('Select bars').click();
  const secondBar = page.getByLabel('Bar 2', { exact: true });
  await secondBar.check();
  await page.getByLabel('Bar 1', { exact: true }).uncheck();
  await page.getByLabel('Close bar selection').click();

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(tempoLabel(page)).toHaveText('90 BPM');

  await page.keyboard.press('r');
  expect(await sessionActive(page)).toBe(true);

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(tempoLabel(page)).toHaveText('90 BPM');
  await page.getByLabel('Select bars').click();
  await expect(secondBar).toBeChecked();
  await expect(page.getByLabel('Bar 1', { exact: true })).not.toBeChecked();
});

test('non-adaptive reset stays standard and keeps the tempo', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const initial = await tempoLabel(page).textContent();

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(false);

  await page.keyboard.press('r');
  expect(await sessionActive(page)).toBe(false);

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(false);
  await expect(tempoLabel(page)).toHaveText(initial!);
});
