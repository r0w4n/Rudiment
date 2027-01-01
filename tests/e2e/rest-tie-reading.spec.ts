import { test, expect, waitForWorkspaceBootRender } from './fixtures';
import type { Page } from '@playwright/test';

// Issue #874: the authored 4/4 rest-and-tie bridge must engrave its explicit
// rests and its cross-bar tie from the tracked production MIDI assets, not
// from a test-only declaration.

async function loadCataloguedExercise(page: Page, title: string) {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const trigger = page.locator('#midi-library-trigger');
  await trigger.click();
  const dialog = page.getByRole('dialog', { name: 'Exercise library' });
  const titles = await dialog.locator('.bundled-entry strong').allTextContents();
  const index = titles.findIndex((candidate) => candidate.trim() === title);
  expect(index, `catalogued entry "${title}" is displayed`).toBeGreaterThanOrEqual(0);
  await dialog.locator('.bundled-entry').nth(index).locator('.library-load').click();
  await expect(page.locator('.exercise-heading strong')).toHaveText(title);
  await expect(page.locator('.warning-row')).toHaveCount(0);
}

test('rest reading bridge engraves explicit half and quarter rests with no tie', async ({ page }) => {
  await loadCataloguedExercise(page, 'Rest reading bridge');

  await expect(page.locator('.score-note .vf-notehead')).toHaveCount(13);
  await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count', '4');
  await expect(page.locator('#notation [data-score-rest]')).toHaveCount(2);
  await expect(page.locator('.vf-score-tie')).toHaveCount(0);
  await expect(page.locator('#notation .score-sticking-r').first()).toBeVisible();
  await expect(page.locator('#notation .score-sticking-l').first()).toBeVisible();
});

test('tie reading bridge engraves the cross-bar tie and keeps its half rest', async ({ page }) => {
  await loadCataloguedExercise(page, 'Tie reading bridge');

  await expect(page.locator('.score-note .vf-notehead')).toHaveCount(14);
  await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count', '4');
  await expect(page.locator('#notation [data-score-rest]')).toHaveCount(1);
  // Each bar is its own system, so the cross-bar tie is two partial tie paths.
  await expect(page.locator('.vf-score-tie')).toHaveCount(2);
  await expect(page.locator('.vf-score-tie[data-tie-from]').first()).toBeVisible();
  await expect(page.locator('#notation .score-sticking-r').first()).toBeVisible();
  await expect(page.locator('#notation .score-sticking-l').first()).toBeVisible();
});
