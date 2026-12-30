import { test, expect, setCountIn } from './fixtures';

test('keyboard scoring keeps the strike time when event delivery is delayed', async ({ page }) => {
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.locator('.start-button').click();
  await expect
    .poll(() =>
      page.evaluate(() => {
        const audio = (window as any).rudiment.audioDiagnostics();
        return audio.activeRun && !audio.originProvisional && audio.originPerformanceMs > 0;
      }),
    )
    .toBe(true);
  const hits = await page.evaluate(async () => {
    const app = (window as any).rudiment;
    const audio = app.audioDiagnostics();
    const beats = [1, 2];
    const delays = [0, 70];
    const delivered = [];
    for (const [index, beat] of beats.entries()) {
      const strikeTime = audio.originPerformanceMs + (beat * 60_000) / audio.transportBpm;
      const event = new KeyboardEvent('keydown', { key: 'j', code: 'KeyJ', bubbles: true });
      Object.defineProperty(event, 'timeStamp', { value: strikeTime });
      await new Promise<void>((resolve) => setTimeout(resolve, strikeTime + delays[index] - performance.now()));
      delivered.push({ beat, delay: performance.now() - strikeTime });
      window.dispatchEvent(event);
    }
    return delivered;
  });
  expect(hits[1].delay).toBeGreaterThanOrEqual(65);
  for (const { beat } of hits) {
    await expect(page.locator(`.score-note[data-beat="${beat}"]`)).toHaveAttribute('data-judgement', 'perfect');
  }
});

// The keyboard demo kit must cover every mappable kit element while `j`
// keeps its established snare role (issue 280 revision feedback). Each key
// goes through the same demo hit path as MIDI input: the app plays the
// mapped instrument through the bridge monitor, and the bridge counts every
// started voice in its per-instrument drumStarts diagnostics.
test('keyboard demo keys play every kit element', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/, { timeout: 6_000 });
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);
  // Drum sample decode is asynchronous; wait until every kit element has
  // buffers so a key press cannot be dropped racing the first voice.
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().drumSampleCount))
    .toBeGreaterThanOrEqual(9);
  for (const key of ['k', 'j', 'h', 'o', 'n', 't', 'y', 'u', 'p', 'c']) {
    await page.keyboard.press(key);
    // Separate physical presses, not a held key: synthetic key repeats are
    // deliberately ignored.
    await page.waitForTimeout(40);
  }
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().drumStarts))
    .toEqual(
      expect.objectContaining({
        kick: 1,
        closed_hat: 1,
        pedal_hat: 1,
        open_hat: 1,
        tom1: 1,
        tom2: 1,
        tom3: 1,
        ride: 1,
        crash: 1,
      }),
    );
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts))
    .toBeGreaterThanOrEqual(1);
});

// The transport shortcuts must keep their roles now that the keyboard match
// gained more drum arms: Space pauses and resumes, R restarts.
test('keyboard transport shortcuts keep working beside drum keys', async ({ page }) => {
  await page.goto('/');
  // 30 BPM stretches one bar past 7 s so the short run cannot complete
  // between the assertions below; this test is about key routing, not tempo.
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('30');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 10_000 });
  // R resets to idle (its established role), Space then starts, pauses and
  // resumes: routing must survive the added drum-key arms.
  await page.keyboard.press('r');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});
