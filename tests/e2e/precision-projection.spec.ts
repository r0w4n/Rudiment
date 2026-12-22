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

const transportActive = (page: Page) =>
  page.evaluate(
    () =>
      (
        window as unknown as {
          rudiment?: { audioDiagnostics?: () => { activeRun?: boolean } };
        }
      ).rudiment?.audioDiagnostics?.().activeRun ?? false,
  );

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
        rudiment?: { identifyMetronomeBuffer(buffer: AudioBuffer): boolean; currentAudioBeat(): number };
      }).rudiment;
      if (app?.identifyMetronomeBuffer(this.buffer)) {
        const audible =
          performance.now() + (((args[0] as number | undefined) ?? 0) - this.context.currentTime + .24) * 1000;
        setTimeout(() => {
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

  // Pause before switching so no metronome callback already scheduled by the
  // simulated input can arrive in the idle state and auto-start a new run.
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();

  // Adaptive Learning on (the practice-only projection applies to the same
  // matched hits without changing their canonical judgements): a fresh attempt
  // shows the combined Good instead of Perfect.
  //
  // Issue 563: toggling Coach during an active attempt stops and resets it
  // rather than continuing under the changed coaching state.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.adaptive-button')).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.start-button')).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause|Resume/ })).toHaveCount(0);
  await expect.poll(() => transportActive(page)).toBe(false);
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);

  await page.locator('.start-button').click();
  await expect.poll(() => page.evaluate(() => Math.abs((window as unknown as { __beatError?: number }).__beatError ?? 1)))
    .toBeLessThan(.035);
  const adaptiveGood = page.locator('.score-note[data-judgement="good"]').first();
  await expect(adaptiveGood).toBeVisible();
  await expect(perfectFeedback(page)).toHaveCount(0);

  // Leaving adaptive training mid-attempt also stops and resets: the Coach
  // setting is applied, but no stale feedback, transport, metronome or scoring
  // from the interrupted attempt survives.
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.adaptive-button')).toHaveAttribute('aria-pressed', 'false');
  await expect(page.locator('.start-button')).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause|Resume/ })).toHaveCount(0);
  await expect.poll(() => transportActive(page)).toBe(false);
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);

  // A fresh explicit Start with Coach off judges canonically again.
  await page.locator('.start-button').click();
  await expect(perfectFeedback(page).first()).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
});
