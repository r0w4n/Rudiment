import { test, expect } from './fixtures';

test('pressing Enter adds a player from the add-player form', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Enable multi-user' }).click();
  await page.locator('#profile-name-input').fill('Rowan');

  const reload = page.waitForEvent('load');
  await page.locator('#profile-dialog').getByRole('button', { name: 'Enable', exact: true }).click();
  await reload;

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Switch user' }).click();
  const picker = page.locator('#profile-picker');
  await picker.getByRole('button', { name: 'Add player' }).click();
  await page.locator('#profile-name-input').fill('Sam');
  await page.locator('#profile-name-input').press('Enter');

  await expect(picker.getByRole('button', { name: 'Rename Sam' })).toBeVisible();
});
