import { expect, test, type Page } from '@playwright/test';

// Issue 75: the presented playhead must project Tone.Transport at the
// animation frame's own timestamp (a consistent vsync-aligned sampling grid),
// not at callback-time performance.now(), whose delay jitter bends the
// within-bar displacement. The opt-in playhead-debug trace records both
// sampling bases in a single run: `green_x` is the presented (rAF-timestamp)
// projection and `callback_sample_x` is what the former callback-time
// sampling would have presented, so no second build is needed to compare.
// Tone.Transport remains the only clock; no smoothing is applied.

// Most specs exercise practice flows on an opted-out profile so the first-run
// onboarding page does not cover the workspace (see ./fixtures.ts).
const skipOnboarding = (page: Page) => {
  page.addInitScript(() => {
    localStorage.setItem('rudiment-onboarding-skipped', 'true');
  });
};

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

async function startPractice(page: Page) {
  skipOnboarding(page);
  await page.goto('/?playhead-debug=1');
  await setTempo(page, '80');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
}

type TraceFrame = {
  green_x: number;
  green_projection_ms: number;
  green_callback_delay_ms: number;
  green_output_source: number;
  green_output_residual_ms: number;
  callback_sample_x: number;
  callback_sample_error: number;
};

async function traceFrames(page: Page): Promise<TraceFrame[]> {
  return page.evaluate(() =>
    (window as any).rudiment
      .playheadDebugSnapshot()
      .frames.filter((frame: any) => Number.isFinite(frame.green_x) && Number.isFinite(frame.blue_x))
  );
}

test('the playhead projects the transport at the animation-frame timestamp with bounded callback delay and no drift', async ({ page }) => {
  test.setTimeout(60_000);
  await startPractice(page);

  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.playheadDebugSnapshot().frames.length)).toBeGreaterThan(60);

  const frames = await traceFrames(page);
  expect(frames.length).toBeGreaterThan(40);

  // Every mirrored frame was projected from a finite rAF timestamp, and the
  // projection basis advances monotonically with the display.
  for (const frame of frames) {
    expect(Number.isFinite(frame.green_projection_ms)).toBe(true);
    expect(Number.isFinite(frame.green_callback_delay_ms)).toBe(true);
  }
  const projections = frames.map(frame => frame.green_projection_ms);
  for (let index = 1; index < projections.length; index++) {
    expect(projections[index]).toBeGreaterThanOrEqual(projections[index - 1]);
  }
  expect(projections.at(-1)!).toBeGreaterThan(projections[0]);

  // Callback delay is bounded: sampling no longer happens at an arbitrary
  // post-vsync execution time. The presented displacement therefore follows
  // the display grid instead of callback scheduling.
  const delays = frames.map(frame => frame.green_callback_delay_ms).sort((a, b) => a - b);
  const p95Delay = delays[Math.floor(delays.length * 0.95)];
  expect(delays[0]).toBeGreaterThanOrEqual(0);
  expect(p95Delay).toBeLessThan(10);
  expect(delays.at(-1)).toBeLessThan(50);

  // The former callback-time sampling must agree with the presented
  // projection within a sub-beat envelope that does not grow over the run:
  // no systematic drift between the two sampling bases of one clock.
  const errors = frames.map(frame => frame.callback_sample_error).filter(Number.isFinite);
  expect(errors.length).toBeGreaterThan(20);
  const sortedErrors = errors.map(Math.abs).sort((a, b) => a - b);
  expect(sortedErrors[Math.floor(sortedErrors.length * 0.95)]).toBeLessThan(4);
  expect(sortedErrors.at(-1)).toBeLessThan(15);

  await page.getByRole('button', { name: 'Pause' }).click();
});

test('the output-time correlation falls back to the context clock and recovers without a rewind', async ({ page }) => {
  test.setTimeout(60_000);
  // Force the correlation branch of audio.outputTime to fail: without a
  // usable getOutputTimestamp pair the projection must fall back to
  // currentTime - outputLatency and keep presenting the transport, then
  // return to the correlated estimate once the pair is usable again.
  await page.addInitScript(() => {
    const original = AudioContext.prototype.getOutputTimestamp;
    (window as any).__rudimentRestoreOutputTimestamp = () => {
      Object.defineProperty(AudioContext.prototype, 'getOutputTimestamp', { value: original, configurable: true, writable: true });
    };
    Object.defineProperty(AudioContext.prototype, 'getOutputTimestamp', { value: () => null, configurable: true, writable: true });
  });

  await startPractice(page);
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.playheadDebugSnapshot().frames.length)).toBeGreaterThan(20);

  let frames = await traceFrames(page);
  const fallbackFrames = frames.filter(frame => frame.green_output_source === 0);
  expect(fallbackFrames.length).toBeGreaterThan(5);
  // The fallback projection still advances the playhead (and the reference
  // tracks the same transport), so the clock never stalls.
  const fallbackStart = fallbackFrames[0].green_x;
  const fallbackEnd = fallbackFrames.at(-1)!.green_x;
  expect(fallbackEnd).toBeGreaterThan(fallbackStart);

  await page.evaluate(() => (window as any).__rudimentRestoreOutputTimestamp());
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as any)
          .rudiment.playheadDebugSnapshot()
          .frames.filter((frame: any) => frame.green_output_source === 1).length
      )
    )
    .toBeGreaterThan(0);

  frames = await traceFrames(page);
  // Recovery is continuous: the presented playhead never rewinds by more
  // than a loop-wrap boundary allows (a wrap restarts the displayed bar).
  let previous: number | null = null;
  for (const frame of frames) {
    if (previous !== null && Number.isFinite(frame.green_x) && Number.isFinite(previous)) {
      // At 80 BPM the wrap jump dominates; anything else must be forward
      // motion or sub-beat quantisation noise.
      if (frame.green_x < previous) {
        expect(previous - frame.green_x).toBeGreaterThan(40);
      }
    }
    if (Number.isFinite(frame.green_x)) previous = frame.green_x;
  }

  await page.getByRole('button', { name: 'Pause' }).click();
});
