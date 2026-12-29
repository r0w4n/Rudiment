import { test, expect, openApp, setCountIn } from './fixtures';

type Rudiment = {
  audioDiagnostics(): {
    activeRun: boolean;
    originProvisional: boolean;
    originPerformanceMs: number;
    transportBpm: number;
  };
  renderScore(exercise: unknown): void;
  queueScoreFeedback(judgements: unknown[]): void;
  flushScoreFeedback(): void;
  clearScoreFeedback(): void;
};

const exercise = {
  title: 'Feedback scheduling',
  meter_numerator: 4,
  meter_denominator: 4,
  hits: [{ beat: 0, notation_beat: 0, notation_duration_beats: 1, instrument: 'snare', note: 38, hand: 'R' }],
};

const result = {
  expected_beat: 0,
  actual_beat: 0,
  judgement: 'on_time',
  instrument: 'snare',
  error_ms: 0,
};

// Issue 767: a hit is delivered by the transport state tick, which already
// runs in a task after the frame's rendering steps. The notation queue must
// therefore paint it in one coalesced task, not wait for an additional
// animation-frame opportunity. Withholding rAF callbacks makes the extra
// fence observable: the hit must still appear.
test('a scored hit is painted without an extra animation-frame opportunity', async ({ page }) => {
  await openApp(page);
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.evaluate(() => {
    const rudiment = (window as unknown as { rudiment: Rudiment }).rudiment;
    const queue = rudiment.queueScoreFeedback.bind(rudiment);
    rudiment.queueScoreFeedback = (judgements) => {
      // Allow the transport's frames to run. Only withhold a frame requested
      // by the notation queue itself, after Rust supplies scored feedback.
      const original = window.requestAnimationFrame;
      window.requestAnimationFrame = () => 0;
      try {
        queue(judgements);
      } finally {
        window.requestAnimationFrame = original;
      }
    };
  });
  await page.locator('.start-button').click();
  await expect
    .poll(() =>
      page.evaluate(() => {
        const { activeRun, originProvisional } = (
          window as unknown as { rudiment: Rudiment }
        ).rudiment.audioDiagnostics();
        return activeRun && !originProvisional;
      }),
    )
    .toBe(true);
  await page.evaluate(async () => {
    const { originPerformanceMs, transportBpm } = (
      window as unknown as { rudiment: Rudiment }
    ).rudiment.audioDiagnostics();
    const strike = originPerformanceMs + 60_000 / transportBpm;
    await new Promise<void>((resolve) => setTimeout(resolve, strike - performance.now() + 2));
    const event = new KeyboardEvent('keydown', { key: 'j', bubbles: true });
    Object.defineProperty(event, 'timeStamp', { value: strike });
    window.dispatchEvent(event);
  });
  await expect(page.locator('#notation .score-note[data-beat="1"]')).toHaveAttribute('data-judgement', 'perfect', {
    timeout: 4_000,
  });
});

// Issue 768: a pause flushes queued feedback before it cancels the scheduled
// task. The flush must apply the pending hit exactly once instead of clearing
// it while cancelling, which left an accepted hit unmarked for the pause.
test('a flush applies the pending hit instead of discarding it', async ({ page }) => {
  await openApp(page);
  await page.evaluate((value) => (window as unknown as { rudiment: Rudiment }).rudiment.renderScore(value), exercise);
  await page.locator('#notation svg .score-note').first().waitFor();
  const painted = await page.evaluate((judgement) => {
    const rudiment = (window as unknown as { rudiment: Rudiment }).rudiment;
    rudiment.queueScoreFeedback([judgement]);
    rudiment.flushScoreFeedback();
    const count = document.querySelectorAll('#notation svg .score-note[data-judgement]').length;
    rudiment.clearScoreFeedback();
    return count;
  }, result);
  expect(painted, 'a paused hit is marked exactly once').toBe(1);
});
