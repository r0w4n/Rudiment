import { expect, openApp, test } from './fixtures';

// Issue #848: Coach session mode is retired. Repeated timing no longer opens
// a Coach mode, status line or guidance surface; ordinary scoring and the
// independent timing cue remain available.
test('ordinary repeated timing stays quiet without Coach mode surfaces', async ({ page }) => {
  await openApp(page);
  await expect(page.getByRole('button', { name: 'Coach', exact: true })).toHaveCount(0);
  await expect(page.locator('.adaptive-button, .adaptive-status, .coach-guidance, .coach-offer')).toHaveCount(0);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByLabel('Coach observation')).toBeChecked();
  await expect(page.getByLabel('Timing cue')).toBeChecked();
});
