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
//
// Both tests configure while idle and run against an endless loop, so no
// assertion can race a completed run tearing the metronome down.

type RudimentBridge = { rudiment: { setDiagnostic(name: string, value: boolean): void; currentAudioBeat(): number } };

async function startLoopedPractice(
  page: import('@playwright/test').Page,
  options: { bpm?: string; aggregateOff?: boolean } = {},
) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  if (options.aggregateOff) {
    await page.getByLabel('All visuals off aggregate').check();
  }
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  if (options.bpm) {
    await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(options.bpm);
  }
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /LOOPS/ }).click();
  await page.getByRole('button', { name: '∞ LOOPS' }).click();
  await page.getByRole('button', { name: /Start practice/ }).click();
}

test('aggregate visual-off stops visual metronome work but the transport keeps beating', async ({ page }) => {
  // Configure while idle: the Settings drawer's aggregate toggle is the real
  // UI path, and a control click during playback pauses the run by design.
  await startLoopedPractice(page, { bpm: '120', aggregateOff: true });
  // The transport keeps beating with every optional visual channel off.
  await expect
    .poll(() => page.evaluate(() => (window as unknown as RudimentBridge).rudiment.currentAudioBeat()))
    .toBeGreaterThan(0);
  const seeded = await page.evaluate(() => {
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    return {
      needleAnimations: (root.querySelector('.visual-metronome-sweep i') as HTMLElement).getAnimations().length,
      beatLabel: root.getAttribute('data-beat'),
      pulseLabel: root.getAttribute('data-pulse'),
      className: root.className,
    };
  });
  expect(seeded.needleAnimations).toBe(0);
  expect(seeded.beatLabel).toBeNull();
  expect(seeded.pulseLabel).toBeNull();
  expect(seeded.className).not.toContain('active');
  // The aggregate is an override, not a preset: disabling it restores the
  // unchanged per-channel enables without rebuilding them. Runtime toggling
  // uses the same setDiagnostic call the drawer wires up.
  await page.evaluate(() => (window as unknown as RudimentBridge).rudiment.setDiagnostic('visualsOff', false));
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/, { timeout: 5000 });
  // Re-enabling mid-run stops the visual work in place through the same
  // teardown path, while the audible clock continues.
  await page.evaluate(() => (window as unknown as RudimentBridge).rudiment.setDiagnostic('visualsOff', true));
  await expect
    .poll(() => page.evaluate(() => document.querySelector('.visual-metronome-sweep i')!.getAnimations().length))
    .toBe(0);
  const beatAtStop = await page.evaluate(() => (window as unknown as RudimentBridge).rudiment.currentAudioBeat());
  const frozen = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const beat = root.dataset.beat ?? '';
        const startedAt = performance.now();
        const tick = () => {
          if (performance.now() - startedAt >= 1200) {
            resolve(beat === (root.dataset.beat ?? ''));
            return;
          }
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      }),
  );
  expect(frozen).toBe(true);
  const stillRunning = await page.evaluate(() => (window as unknown as RudimentBridge).rudiment.currentAudioBeat());
  expect(stillRunning).toBeGreaterThan(beatAtStop);
});

test('prototype indicator runs alone as a stationary opacity-only beat visual', async ({ page }) => {
  // Prototype-only configuration while idle, before the transport starts:
  // every shipped visual channel off, prototype on. This is the
  // device-comparison setup, driven through the same setDiagnostic calls the
  // Settings drawer wires up.
  await page.goto('/');
  await page.evaluate(() => {
    const rudiment = (window as unknown as RudimentBridge).rudiment;
    rudiment.setDiagnostic('metronomeVisual', false);
    rudiment.setDiagnostic('metronomeNeedle', false);
    rudiment.setDiagnostic('metronomePulses', false);
    rudiment.setDiagnostic('visualFeedback', false);
    rudiment.setDiagnostic('metronomePrototype', true);
  });
  await startLoopedPractice(page, { bpm: '120' });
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
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    const dot = document.querySelector('.visual-metronome-proto')!;
    const effects = dot.getAnimations().map((a) => a.effect as KeyframeEffect);
    const properties = effects.flatMap((effect) => effect.getKeyframes().flatMap((frame) => Object.keys(frame)));
    return {
      properties: [...new Set(properties)],
      count: effects.length,
      needleAnimations: (root.querySelector('.visual-metronome-sweep i') as HTMLElement).getAnimations().length,
      beatLabel: root.getAttribute('data-beat'),
      pulseLabel: root.getAttribute('data-pulse'),
    };
  });
  expect(animation.count).toBe(1);
  for (const property of animation.properties) {
    expect(['offset', 'composite', 'easing', 'opacity'].includes(property)).toBe(true);
  }
  expect(animation.needleAnimations).toBe(0);
  expect(animation.beatLabel).toBeNull();
  expect(animation.pulseLabel).toBeNull();
});
