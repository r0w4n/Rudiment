import { test, expect, selectDisplayMode } from './fixtures';

const fixtures = [
  { path: 'tests/fixtures/compound-cymbal/cymbals-4-4.mid', notes: 8, instruments: 'ride' },
  { path: 'tests/fixtures/compound-cymbal/compound-6-8.mid', notes: 12, instruments: 'ride' },
];

test('imports the cymbal and 6/8 fixtures into notation and highway views', async ({ page }) => {
  await page.goto('/');
  const trigger = page.locator('#midi-library-trigger');
  const dialog = page.getByRole('dialog', { name: 'Exercise library' });
  for (const fixture of fixtures) {
    const chooser = page.waitForEvent('filechooser');
    await trigger.click();
    await dialog.getByRole('button', { name: 'Import MIDI' }).click();
    await (await chooser).setFiles(fixture.path);
    await expect(dialog).toHaveCount(0);
    await page.waitForSelector('#notation svg .score-note');
    await expect(page.locator('.score-note')).toHaveCount(fixture.notes);
    const midiNotes = await page
      .locator('.score-note')
      .evaluateAll((notes) => notes.map((note) => note.getAttribute('data-midi-notes')));
    if (fixture.instruments === 'ride') {
      expect(midiNotes.some((value) => value?.includes('51'))).toBe(true);
    }
  }
  // The 6/8 fixture: 12 score onsets, six per bar, with ride on the highway.
  const bars = await page
    .locator('.score-note')
    .evaluateAll((notes) => notes.map((note) => note.getAttribute('data-score-bar')));
  expect(bars.filter((bar) => bar === '0').length).toBe(6);
  expect(bars.filter((bar) => bar === '1').length).toBe(6);
  await selectDisplayMode(page, 'Highway');
  await page.waitForSelector('#highway svg .highway-note');
  await expect(page.locator('#highway .highway-lane[data-lane="ride"]')).toBeVisible();
  await expect(page.locator('#highway .highway-note[data-instrument="ride"]').first()).toBeAttached();
  // Import the cymbal fixture and confirm all cymbal lanes exist in Highway.
  const chooser = page.waitForEvent('filechooser');
  await trigger.click();
  await dialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles(fixtures[0].path);
  await expect(dialog).toHaveCount(0);
  await page.waitForSelector('#highway svg .highway-note');
  for (const lane of ['hi_hat', 'ride', 'crash']) {
    await expect(page.locator(`#highway .highway-lane[data-lane="${lane}"]`)).toBeVisible();
  }
  await expect(page.locator('#highway .highway-note[data-instrument="ride"]').first()).toBeAttached();
  await expect(page.locator('#highway .highway-note[data-instrument="crash"]').first()).toBeAttached();
});
