import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 783: a MIDI drop is validated before it can replace the workspace. A
// rejected file must not stop the active take or clear its scoring state.
async function startPerformance(page: Page) {
  await page.goto('/');
  // A slow tempo keeps the run alive well past the drop.
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('30');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 10_000 });
}

async function dropFile(page: Page, name: string, contents: string) {
  await page.locator('#score-card').evaluate(
    (element, file) => {
      const transfer = new DataTransfer();
      transfer.items.add(new File([file.contents], file.name, { type: 'audio/midi' }));
      element.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: transfer }));
    },
    { name, contents },
  );
}

test('a rejected MIDI drop keeps the active performance running', async ({ page }) => {
  await startPerformance(page);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);

  await dropFile(page, 'broken.mid', 'not a MIDI file');
  await expect(page.locator('.error-row')).toContainText(/malformed|truncated/i);

  // The take is still the original one: the transport keeps running and Pause
  // is still the transport control (not Start).
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Start performance/ })).toHaveCount(0);
  const before = await page.evaluate(() => (window as any).rudiment.currentAudioBeat());
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(before);
});
