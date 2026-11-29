import { test, expect } from './fixtures';
import { startPractice } from './metronome-visuals.spec';

// Issue 74: isolate the residual visual-metronome workload.
//
// - The aggregate visual-off switch must suppress every optional visual
//   channel (hit feedback, beat lights, needle, pulses, auto-scroll) with one
//   switch while the audible click, the transport and the playhead keep
//   running, and it must be reversible without rebuilding the bisection state.
// - The prototype beat indicator must run as the ONLY beat visual: a single
//   stationary dot whose animation touches opacity alone, pre-armed on the
//   animation timeline at the click's output timestamp, with the same
//   scheduled-vs-observed timing channel the pulse e2e observes.

type RudimentBridge = { rudiment: { setDiagnostic(name: string, value: boolean): void; currentAudioBeat(): number } };
const bridge = () => (window as unknown as RudimentBridge).rudiment;

test('aggregate visual-off stops visual metronome work but the transport keeps beating', async ({ page }) => {
  await startPractice(page, { bpm: '120' });
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/);
  const running = await page.evaluate(() => bridge().currentAudioBeat());
  expect(running).toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('All visuals off aggregate').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // The stop path cancels the compositor needle animation outright.
  await expect
    .poll(() => page.evaluate(() => document.querySelector('.visual-metronome-sweep i')!.getAnimations().length))
    .toBe(0);
  // The frame-time label bookkeeping stops: data-beat no longer advances.
  const frozen = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const beat = root.dataset.beat ?? '';
        const startedAt = performance.now();
        const tick = () => {
          if (performance.now() - startedAt >= 1500) {
            resolve(beat === (root.dataset.beat ?? ''));
            return;
          }
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      }),
  );
  expect(frozen).toBe(true);
  // The audible clock is untouched by the visual-off override.
  const stillRunning = await page.evaluate(() => bridge().currentAudioBeat());
  expect(stillRunning).toBeGreaterThan(running);
  // Reversibility: switching the aggregate off resumes the visual channels
  // through their unchanged per-switch enables, without touching them.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('All visuals off aggregate').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/, { timeout: 5000 });
});

test('prototype indicator runs alone as a stationary opacity-only beat visual', async ({ page }) => {
  await page.goto('/');
  // Prototype-only configuration before the transport starts: every shipped
  // visual channel off, prototype on. This is the device-comparison setup.
  await page.evaluate(() => {
    bridge().setDiagnostic('metronomeVisual', false);
    bridge().setDiagnostic('metronomeNeedle', false);
    bridge().setDiagnostic('metronomePulses', false);
    bridge().setDiagnostic('visualFeedback', false);
    bridge().setDiagnostic('metronomePrototype', true);
  });
  await startPractice(page, { bpm: '120' });
  await expect(page.locator('#visual-metronome .visual-metronome-proto')).toHaveCount(1);
  // The dot is pre-armed at schedule time and the observation channel
  // timestamps the scheduled-vs-observed onset exactly like the pulses.
  await expect
    .poll(() => page.evaluate(() => document.querySelector('#visual-metronome')!.getAttribute('data-protoBeat') ?? ''))
    .not.toBe('');
  const firstScheduled = await page.evaluate(() =>
    document.querySelector('#visual-metronome')!.getAttribute('data-protoScheduledAt'),
  );
  const observations = await page.evaluate(
    () =>
      new Promise<{ steps: string[]; scheduled: number[] }>((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const steps: string[] = [],
          scheduled: number[] = [];
        const startedAt = performance.now();
        const tick = () => {
          if (performance.now() - startedAt >= 1500) {
            resolve({ steps, scheduled });
            return;
          }
          const step = root.getAttribute('data-protoBeat');
          const at = Number(root.getAttribute('data-protoScheduledAt'));
          if (step !== null && steps[steps.length - 1] !== step) {
            steps.push(step);
            if (at) scheduled.push(at);
          }
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      }),
  );
  expect(observations.steps.length).toBeGreaterThan(1);
  expect(observations.scheduled.every((at) => at > Number(firstScheduled))).toBe(true);
  // Isolation: opacity is the only animated property, no shipped channel
  // writes anything while the prototype runs.
  const animation = await page.evaluate(() => {
    const dot = document.querySelector('.visual-metronome-proto')!;
    const effects = dot.getAnimations().map((a) => a.effect as KeyframeEffect);
    const properties = effects.flatMap((effect) => effect.getKeyframes().flatMap((frame) => Object.keys(frame)));
    return {
      properties: [...new Set(properties)],
      count: effects.length,
      needleAnimations: (document.querySelector('.visual-metronome-sweep i') as HTMLElement).getAnimations().length,
      beatLabel: (document.querySelector('#visual-metronome') as HTMLElement).getAttribute('data-beat'),
    };
  });
  expect(animation.count).toBe(1);
  for (const property of animation.properties) {
    expect(['offset', 'composite', 'easing', 'opacity'].includes(property)).toBe(true);
  }
  expect(animation.needleAnimations).toBe(0);
  expect(animation.beatLabel).toBeNull();
});
