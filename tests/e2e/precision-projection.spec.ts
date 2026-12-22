import type { Page } from '@playwright/test';
import { test, expect, setCountIn, setLatencyOffset} from './fixtures';

// These precision checks start from a fresh profile so the startup MIDI
// setup's calibration surface is available (issue 345).
test.use({ skipOnboarding: false });

// Issue 209: adaptive timing precision is a practice-only projection of the
// fixed canonical scoring. With Adaptive Learning enabled the visible
// feedback collapses Perfect/Good into one combined Good category for
// matched in-window hits; with it off the standard feedback keeps Perfect.
// Canonical scoring, stars, high scores and progression are never modified
// (covered by Rust unit tests in crates/core/src/precision.rs and
// web/src/main.rs); these specs verify the visible mapping and the
// mode-switch behaviour in the real app with precisely aligned MIDI input.

const perfectFeedback = (page: Page) => page.locator('.score-note[data-judgement="perfect"]');

async function installMidiKit(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'precision-kit', name: 'Precision Kit', manufacturer: 'Rudiment', type: 'input',
      state: 'connected', connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void), onstatechange: null,
      open: async () => input, close: async () => input,
      addEventListener: () => {}, removeEventListener: () => {},
      // Callers pass the scheduled audible time; the wall clock is not a
      // strike time.
      dispatch: (data: number[], timestamp: number) =>
        input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
    };
    const access = {
      inputs: new Map([[input.id, input]]), outputs: new Map(), sysexEnabled: false,
      onstatechange: null, addEventListener: () => {}, removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true, value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __precisionInput: input });
  });
}

async function installAlignedInput(page: Page) {
  await page.addInitScript(() => {
    // Model the hardware output independently of Rudiment's clock conversion
    // (same calibration model as performance-correctness.spec.ts).
    Object.defineProperty(AudioContext.prototype, 'outputLatency', { get: () => .24 });
    AudioContext.prototype.getOutputTimestamp = function () {
      return this.currentTime < .24
        ? { contextTime: 0, performanceTime: 0 }
        : { contextTime: this.currentTime - .24, performanceTime: performance.now() };
    };
    // Every audible metronome click is a beat boundary: measure the clock
    // error against it and strike 150 ms after the audible beat, which with
    // the 150 ms manual offset lands on the beat with ~0 ms timing error.
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (this: AudioBufferSourceNode & { buffer: AudioBuffer }, ...args: unknown[]) {
      const app = (window as unknown as {
        rudiment?: {
          identifyMetronomeBuffer(buffer: AudioBuffer): boolean;
          currentAudioBeat(): number;
          audioDiagnostics(): { activeRun: boolean };
        };
      }).rudiment;
      if (app?.identifyMetronomeBuffer(this.buffer)) {
        const audible =
          performance.now() + (((args[0] as number | undefined) ?? 0) - this.context.currentTime + .24) * 1000;
        setTimeout(() => {
          // A strike models a player only while the attempt is running. After
          // a stop/reset a pending click timer must not dispatch a hit, which
          // would start a new run and mask the reset being verified.
          if (!app.audioDiagnostics().activeRun) return;
          (window as unknown as { __beatError?: number }).__beatError =
            app.currentAudioBeat() - 1 - (performance.now() - audible) / 1000;
          (window as unknown as { __precisionInput: { dispatch(data: number[], at: number): void } })
            .__precisionInput.dispatch([0x99, 38, 100], audible + 150);
        }, (audible + 150) - performance.now());
      }
      return start.apply(this, args as Parameters<typeof start>);
    };
  });
}

async function disableCountIn(page: Page) {
  await setLatencyOffset(page, '150');
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('adaptive mode shows the combined Good projection and standard practice keeps Perfect', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiKit(page);
  await installAlignedInput(page);
  await page.goto('/');
  await disableCountIn(page);

  // Standard practice: an on-beat strike is judged canonically as Perfect.
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => Math.abs((window as unknown as { __beatError?: number }).__beatError ?? 1)))
    .toBeLessThan(.035);
  // Individual metronome callbacks can shift a hit within the Good window
  // under parallel browser load. Use a confirmed Perfect hit to verify the
  // projection of the same canonical judgement across mode switches.
  const perfectNote = perfectFeedback(page).first();
  await expect(perfectNote).toBeVisible();
  const beat = await perfectNote.getAttribute('data-beat');
  const bar = await perfectNote.getAttribute('data-score-bar');
  const assessedNote = page.locator(`.score-note[data-score-bar="${bar}"][data-beat="${beat}"]`);
  await expect(assessedNote).toHaveAttribute('data-judgement', 'perfect');

  // Turning Adaptive Learning on mid-attempt stops and resets that attempt
  // instead of continuing under the changed coaching state (issue 563).
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.adaptive-button')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.start-button')).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);

  // A fresh Coach attempt applies the practice-only projection to the same
  // matched hits without changing their canonical judgements: the same ~0 ms
  // in-window hits collapse Perfect/Good into the single visible Good.
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  const adaptiveNote = page.locator('.score-note[data-judgement="good"]').first();
  await expect(adaptiveNote).toBeVisible();
  const adaptiveBeat = await adaptiveNote.getAttribute('data-beat');
  const adaptiveBar = await adaptiveNote.getAttribute('data-score-bar');
  const adaptiveAssessedNote = page.locator(
    `.score-note[data-score-bar="${adaptiveBar}"][data-beat="${adaptiveBeat}"]`,
  );
  await expect(adaptiveAssessedNote).toHaveAttribute('data-judgement', 'good');
  await expect(perfectFeedback(page)).toHaveCount(0);

  // Turning Adaptive Learning off mid-attempt stops and resets it too (issue
  // 563): the ready-to-start controls return and no stale feedback, transport,
  // metronome or scoring survives the reset.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.adaptive-button')).toHaveAttribute('aria-pressed', 'false');
  await expect(page.locator('.start-button')).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await expect(page.locator('#result-dialog')).not.toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun))
    .toBe(false);
  expect(
    await page.evaluate(() => {
      const diagnostics = (window as any).rudiment.audioDiagnostics();
      return { activeRun: diagnostics.activeRun, runMetronome: diagnostics.runMetronome };
    }),
  ).toEqual({ activeRun: false, runMetronome: false });

  // A fresh standard attempt keeps canonical Perfect again.
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  const standardNote = perfectFeedback(page).first();
  await expect(standardNote).toBeVisible();
  const standardBeat = await standardNote.getAttribute('data-beat');
  const standardBar = await standardNote.getAttribute('data-score-bar');
  await expect(
    page.locator(`.score-note[data-score-bar="${standardBar}"][data-beat="${standardBeat}"]`),
  ).toHaveAttribute('data-judgement', 'perfect');

  await page.getByRole('button', { name: /Pause/ }).click();
});
