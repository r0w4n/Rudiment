import { test, expect, openApp } from './fixtures';

type Rudiment = {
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
test('a queued hit is painted without an animation-frame opportunity', async ({ page }) => {
  await openApp(page);
  await page.evaluate((value) => (window as unknown as { rudiment: Rudiment }).rudiment.renderScore(value), exercise);
  await page.locator('#notation svg .score-note').first().waitFor();
  const painted = await page.evaluate(async (judgement) => {
    const rudiment = (window as unknown as { rudiment: Rudiment }).rudiment;
    const original = window.requestAnimationFrame;
    window.requestAnimationFrame = () => 0;
    try {
      rudiment.queueScoreFeedback([judgement]);
      await new Promise<void>((resolve) => setTimeout(resolve, 0));
      await new Promise<void>((resolve) => setTimeout(resolve, 0));
      return document.querySelectorAll('#notation svg [data-judgement]').length;
    } finally {
      window.requestAnimationFrame = original;
      rudiment.clearScoreFeedback();
    }
  }, result);
  expect(painted, 'queued feedback is applied in its coalesced task').toBeGreaterThan(0);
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
