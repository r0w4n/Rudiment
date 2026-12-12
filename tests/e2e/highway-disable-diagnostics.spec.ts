import { expect, expandDiagnostics, selectDisplayMode, test , setCountIn} from './fixtures';

const HIGHWAY_SVG = '#highway svg';

test('the Disable highway view toggle unmounts the highway and restores it without duplicates', async ({ page }) => {
  await page.goto('/');
  // The toggle starts off (default): the highway follows the saved display
  // mode exactly as before this diagnostic existed.
  await selectDisplayMode(page, 'Notation');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  const toggle = page.locator('#diagnostics-settings').getByLabel('Disable highway view');
  await expect(toggle).not.toBeChecked();
  // Toggling on in notation mode changes nothing about the display mode.
  await toggle.check();
  await expect(toggle).toBeChecked();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#highway')).toBeHidden();
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).rudiment.presentationActive())).toBe(false);
  // The saved display preference is untouched: the selector still shows
  // Notation, and switching to Highway while disabled must not mount a
  // renderer either.
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(0);
  await expect(page.locator('#highway')).toBeHidden();
  // Turning the toggle off restores the persisted display mode through the
  // same mount path, with no duplicate renderer.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await toggle.uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(1);
  expect(await page.evaluate(() => (window as any).rudiment.presentationActive())).toBe(true);
  // Session-only: a reload restores the diagnostic's default and the highway.
  await page.reload();
  await expect(page.locator(HIGHWAY_SVG)).toBeVisible();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await expect(toggle).not.toBeChecked();
  // The URL parameter seeds the same state as the toggle.
  await page.goto('/?highway-disable=1');
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(0);
  await expect(page.locator('#highway')).toBeHidden();
});

test('playback, notation and hit feedback continue with the highway disabled', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await setCountIn(page, '0');
  await page.locator('#settings-dialog').getByLabel('Disable highway view').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(0);
  await expect(page.locator('#notation svg')).toBeVisible();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.1);
  // Scoring still classifies keyboard hits against the (visible) notation.
  await page.evaluate(async () => {
    const app = (window as any).rudiment;
    while (app.audioDiagnostics().currentBeat < 0.3)
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
  });
  await expect(page.locator('.vf-notehead[data-judgement]').first()).toBeAttached();
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(0);
  await expect(page.locator('#highway-error')).toBeHidden();
});

test('highway render samples stop while disabled and resume on re-enable', async ({ page }) => {
  test.setTimeout(60_000);
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectDisplayMode(page, 'Highway');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.performanceDiagnostics().highway_render_ms?.length ?? 0))
    .toBeGreaterThan(2);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await page.locator('#settings-dialog').getByLabel('Disable highway view').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Opening the drawer paused the run; the diagnostic also unmounted the
  // highway. Resume and confirm per-frame highway rendering has ceased while
  // shared scoring/UI work continues.
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.2);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.performanceDiagnostics().score_update_ms?.length ?? 0))
    .toBeGreaterThan(2);
  const frozen = await page.evaluate(() => (window as any).rudiment.performanceDiagnostics().highway_render_ms.length);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(1);
  expect(await page.evaluate(() => (window as any).rudiment.performanceDiagnostics().highway_render_ms.length)).toBe(
    frozen,
  );
  // Re-enabling mounts the renderer again through the same path; restart the
  // finished run so per-frame rendering resumes.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await page.locator('#settings-dialog').getByLabel('Disable highway view').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator(HIGHWAY_SVG)).toHaveCount(1);
  await page.getByRole('button', { name: /Start practice|Restart/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(0.2);
  const before = await page.evaluate(() => (window as any).rudiment.performanceDiagnostics().highway_render_ms.length);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.performanceDiagnostics().highway_render_ms.length))
    .toBeGreaterThan(before);
});
