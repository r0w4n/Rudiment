import { expect, onboardingTest, setCountIn, test } from './fixtures';

onboardingTest('a new player can generate one foundational warm-up from startup', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#onboarding-warm-up')).toBeEnabled();
  await page.locator('#onboarding-warm-up').click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  await expect(page.locator('#notation svg')).toBeVisible();
  await expect(page.locator('#bar-selection-current')).toContainText('/ 10');
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length)).toBe(0);
});

test('a returning player can skip the optional warm-up', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#workspace-warm-up')).toBeVisible();
  await page.locator('#workspace-skip-warm-up').click();
  await expect(page.locator('#workspace-warm-up')).toHaveCount(0);
  await expect(page.locator('.exercise-heading')).toContainText('Single Paradiddle');
});

test('starting normal practice dismisses the warm-up offer', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#workspace-warm-up')).toBeVisible();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.locator('#workspace-warm-up')).toHaveCount(0);
  await expect(page.locator('.exercise-heading')).toContainText('Single Paradiddle');
});

test('finishing a warm-up shows feedback without saving an assessed attempt', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#workspace-warm-up')).toBeEnabled();
  await page.locator('#workspace-warm-up').click();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.warm-up-result-note')).toBeVisible();
  await expect(page.locator('.summary-best')).toBeHidden();
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length)).toBe(0);
});
