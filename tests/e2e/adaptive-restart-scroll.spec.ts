import { test, expect, setCountIn } from './fixtures';

// Sixteen bars of quarter-note snares at the default MIDI tempo.
function longScoreMidi(): Buffer {
  const track = Buffer.from([
    0x00,
    0xff,
    0x58,
    0x04,
    0x04,
    0x02,
    0x18,
    0x08,
    ...Array.from({ length: 64 }, (_, note) => [
      ...(note === 0 ? [0] : [0x81, 0x70]),
      0x99,
      38,
      100,
      0x81,
      0x70,
      0x89,
      38,
      0,
    ]).flat(),
    0x81,
    0x70,
    0xff,
    0x2f,
    0x00,
  ]);
  const trackHeader = Buffer.from('MTrk\0\0\0\0');
  trackHeader.writeUInt32BE(track.length, 4);
  const header = Buffer.from([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0]);
  return Buffer.concat([header, trackHeader, track]);
}

test('restarting an active Coach check returns the notation to the start', async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 640 });
  await page.goto('/');
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: 'long-score.mid',
    mimeType: 'audio/midi',
    buffer: longScoreMidi(),
  });
  await expect(library).toHaveCount(0);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Coach', exact: true }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await page.getByRole('button', { name: 'Pause' }).click();

  const notation = page.locator('#notation');
  await notation.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect.poll(() => notation.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect.poll(() => notation.evaluate((element) => element.scrollTop)).toBeLessThan(2);
});
