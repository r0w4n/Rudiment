import {
  test,
  onboardingTest,
  expect,
  selectDisplayMode,
  setCountIn,
  setLatencyOffset,
  waitForWorkspaceBootRender,
} from './fixtures';
import type { Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { analyzePlayheadConsistency } from '../../scripts/performance/frame-metrics.mjs';

const manifest = JSON.parse(readFileSync('web/public/exercises/performance/manifest.json', 'utf8')) as {
  fixtures: Record<string, { name: string; bars: number; subdivision: number; noteCount: number }>;
};

test('deterministic performance fixtures preserve every onset and simultaneous drum', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const medium = manifest.fixtures.medium,
    mediumOnsets = medium.bars * 4 * medium.subdivision;
  await page.evaluate(
    ({ name }) => (window as any).rudiment.loadBundledFromLibrary('public/exercises/performance/medium.mid', name),
    medium,
  );
  await expect(page.locator('.score-note')).toHaveCount(mediumOnsets);
  await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count', String(medium.bars));
  await expect(page.locator('.score-measure-number')).toHaveCount(medium.bars);

  const dense = manifest.fixtures.dense,
    denseOnsets = dense.bars * 4 * dense.subdivision;
  await page.evaluate(
    ({ name }) => (window as any).rudiment.loadBundledFromLibrary('public/exercises/performance/dense.mid', name),
    dense,
  );
  await expect(page.locator('.score-note')).toHaveCount(denseOnsets);
  const simultaneous = page.locator('.score-note[data-midi-notes*="38,36"]');
  await expect(simultaneous).toHaveCount(denseOnsets / 4);
  expect(
    await page
      .locator('.score-note')
      .evaluateAll((notes) =>
        notes.reduce((sum, note) => sum + (note.getAttribute('data-midi-notes')?.split(',').length ?? 0), 0),
      ),
  ).toBe(dense.noteCount);
});

async function installMidiKit(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'perf-kit',
      name: 'Performance Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatch: (data: number[], timestamp: number) =>
        input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __performanceInput: input });
  });
}

// Starts from a fresh profile so the startup MIDI setup's calibration surface
// is available (issue 345); the other checks in this file start opted out so
// onboarding does not cover the workspace.
onboardingTest('buffered output and calibrated MIDI agree with the audible beat', async ({ page }) => {
  await installMidiKit(page);
  await page.addInitScript(() => {
    // Model the hardware output independently of Rudiment's clock conversion.
    Object.defineProperty(AudioContext.prototype, 'outputLatency', { get: () => 0.24 });
    AudioContext.prototype.getOutputTimestamp = function () {
      return this.currentTime < 0.24
        ? { contextTime: 0, performanceTime: 0 }
        : { contextTime: this.currentTime - 0.24, performanceTime: performance.now() };
    };
    let clicks = 0;
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (...args) {
      const app = (window as any).rudiment;
      // The first downbeat is placed directly on the audio timeline. Using
      // it isolates output-latency calibration from the later repeat click's
      // main-thread scheduling variation under parallel browser load.
      if (app?.identifyMetronomeBuffer(this.buffer) && ++clicks === 1) {
        const audible = performance.now() + ((args[0] ?? 0) - this.context.currentTime + 0.24) * 1000;
        setTimeout(() => {
          (window as any).__beatError = app.currentAudioBeat() - (performance.now() - audible) / 1000;
        }, audible - performance.now());
        const strike = audible + 150;
        setTimeout(
          () => (window as any).__performanceInput.dispatch([0x99, 38, 100], strike),
          strike - performance.now(),
        );
      }
      return start.apply(this, args);
    };
  });
  await page.goto('/');
  await setLatencyOffset(page, '150');
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => Math.abs((window as any).__beatError))).toBeLessThan(0.035);
  await expect(page.locator('.score-note[data-beat="0"]')).toHaveAttribute('data-judgement', 'perfect');
});

// Issue #347 F1: the scoring origin was pinned from the output-time fallback
// before getOutputTimestamp() became usable, so every expected note sat early
// relative to the audible grid (33-41 ms measured) and on-time hits scored
// Good. The bridge now reconciles the origin exactly once against the same
// correlation the playhead uses. This test models a cold start deterministically:
// the fallback reports zero output latency and the correlation is unusable
// until the first metronome source is scheduled, after which it reports the
// real 24 ms output latency. A hit dispatched at a note's audible time must
// then still score Perfect; without the reconciliation it is ~24 ms late.
test('cold-start scoring origin is reconciled with the usable output clock', async ({ page }) => {
  await installMidiKit(page);
  await page.addInitScript(() => {
    let warmed = false,
      pair: { contextTime: number; performanceTime: number } | null = null;
    Object.defineProperty(AudioContext.prototype, 'outputLatency', { get: () => (warmed ? 0.024 : 0) });
    AudioContext.prototype.getOutputTimestamp = function () {
      if (!warmed) return { contextTime: 0, performanceTime: 0 };
      // A real implementation holds a (contextTime, performanceTime) pair
      // between audio callbacks and callers extrapolate with their own
      // timestamp. Returning a fresh performanceTime on every call instead
      // quantises the projection to the audio render quantum (measured
      // ~8-11 ms spread), which is a mock artifact rather than correlation
      // jitter the assertion should absorb.
      pair ??= { contextTime: this.currentTime - 0.024, performanceTime: performance.now() };
      return pair;
    };
    // Independently model the first metronome click's audible time from the
    // scheduled audio time and the physical output latency.
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (...args) {
      const app = (window as any).rudiment;
      if (app?.identifyMetronomeBuffer(this.buffer) && (window as any).__coldAudible === undefined) {
        Object.assign(window, {
          __coldAudible: performance.now() + ((args[0] ?? 0) - this.context.currentTime + 0.024) * 1000,
        });
      }
      return start.apply(this, args);
    };
    // The correlation becomes usable only once audio is rendering; model that
    // as soon as the transport has advanced past its start, which is strictly
    // after the app pinned its scoring origin from the fallback.
    const warm = () => {
      if ((window as any).rudiment?.currentAudioBeat?.() > 0) warmed = true;
      else requestAnimationFrame(warm);
    };
    requestAnimationFrame(warm);
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // The origin is provisional until the correlation is usable, then corrected
  // exactly once.
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().originProvisional))
    .toBe(false);
  const origin = await page.evaluate(() => {
    const app = (window as any).rudiment,
      diagnostics = app.audioDiagnostics();
    // Independent projection of beat 0 from the playhead's own clock path
    // (current audible beat at the transport tempo), not from the scoring
    // origin the fix writes. One timestamp feeds both the projection and the
    // beat read, so the two values cannot straddle an audio callback.
    const now = performance.now(),
      projection = now - (app.currentAudioBeat(now) * 60000) / diagnostics.transportBpm;
    return { ...diagnostics, projection, audible: (window as any).__coldAudible };
  });
  expect(origin.originSource).toBe('fallback');
  expect(origin.originCorrectionMs).not.toBe(0);
  // The reconciled scoring origin must agree with the playhead's projection of
  // the same beat, not merely be non-zero. One frame (16.7 ms at 60 Hz) covers
  // the measured worst-case discrepancy (11.6 ms across 70 parallel repeats,
  // dominated by the audio-callback quantisation of the correlation pair); the
  // second assertion is scale-free and fails whenever the correction does not
  // move the origin strictly closer to the playhead, including when it is
  // disabled (both gaps then equal). Without the reconciliation the origin
  // sits ~24 ms early here (33-41 ms measured in #347).
  const correctedGap = Math.abs(origin.originPerformanceMs - origin.projection);
  const uncorrectedGap = Math.abs(origin.originPerformanceMs - origin.originCorrectionMs - origin.projection);
  expect(correctedGap).toBeLessThan(1000 / 60);
  // The applied correction must account for the discrepancy, not merely move
  // the origin in the right direction: the residual may not exceed half the
  // correction. With the one-shot correction (~20-26 ms here) this is
  // stricter than the one-frame bound above, and it still fails when the
  // reconciliation is disabled (residual equals the correction) or overshoots.
  expect(correctedGap).toBeLessThan(Math.abs(origin.originCorrectionMs) / 2);
  expect(correctedGap).toBeLessThan(uncorrectedGap);
  // A hit at the audible time of a future note is Perfect once the origin is
  // reconciled. The timestamp is the predicted audible time, so dispatch
  // jitter cannot move the scored event time.
  const scored = await page.evaluate(async () => {
    const app = (window as any).rudiment,
      input = (window as any).__performanceInput;
    const notes = [...document.querySelectorAll('.score-note')]
      .map((note) => ({
        beat: Number(note.getAttribute('data-beat')),
        midi: Number(note.getAttribute('data-midi-notes')?.split(',')[0]),
      }))
      .filter((note) => Number.isFinite(note.beat) && Number.isFinite(note.midi));
    const now = performance.now(),
      current = app.currentAudioBeat();
    const bpm = app.audioDiagnostics().transportBpm;
    const next = notes.filter((note) => note.beat > current + 1).sort((a, b) => a.beat - b.beat)[0];
    if (!next) throw new Error('no future score note');
    const { beat, midi } = next;
    const target = now + ((beat - current) * 60000) / bpm;
    await new Promise<void>((resolve) => {
      const wait = () => (performance.now() >= target - 4 ? resolve() : requestAnimationFrame(wait));
      wait();
    });
    input.dispatch([0x99, midi, 100], target);
    return { beat };
  });
  await expect(page.locator(`.score-note[data-beat="${scored.beat}"]`).first()).toHaveAttribute(
    'data-judgement',
    'perfect',
    { timeout: 10_000 },
  );
});

test('high-rate MIDI feedback paints by the next frame and Restart clears it', async ({ page }) => {
  await installMidiKit(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);
  // Stamp the stress hits ahead of delivery: the scoring watermark advances
  // with the wall clock, so a hit stamped "now" and delivered a frame late
  // under load can be rejected as a late delivery before it ever paints. The
  // hits are deliberately unmatched, so the lead changes no assertion.
  await page.evaluate(() => {
    const input = (window as any).__performanceInput;
    for (let index = 0; index < 64; index++)
      input.dispatch([0x99, index % 8 === 0 ? 36 : 38, 40 + (index % 88)], performance.now() + 600 + index * 0.1);
  });
  await expect(page.locator('.score-note[data-judgement],.unmatched-hit-marker').first()).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('feedback SVG paint runs as a task after the coalescing frame renders, not inside its rAF batch', async ({
  page,
}) => {
  await installMidiKit(page);
  // Discriminate the event-loop turn a feedback mutation happens in: rAF
  // callbacks are marked as an in-frame batch, and macrotasks (timers) clear
  // the mark before running. A MutationObserver microtask fires in the same
  // turn as the mutation, so the mark it reads is the turn the mutation
  // happened in - no timing or sampling involved.
  await page.addInitScript(() => {
    const turn = ((window as any).__feedbackPaintTurn = { inFrameBatch: false, frameBatch: 0, taskBatch: 0 });
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (callback: FrameRequestCallback) =>
      raf((now) => {
        turn.inFrameBatch = true;
        callback(now);
      });
    const timer = window.setTimeout.bind(window) as (handler: () => void) => number;
    window.setTimeout = ((handler: () => void) =>
      timer(() => {
        turn.inFrameBatch = false;
        handler();
      })) as typeof window.setTimeout;
    const observer = new MutationObserver((records) => {
      const bucket = turn.inFrameBatch ? 'frameBatch' : 'taskBatch';
      for (const record of records)
        if (
          record.attributeName === 'data-judgement' &&
          record.target instanceof Element &&
          record.target.getAttribute('data-judgement')
        )
          turn[bucket]++;
    });
    window.addEventListener('DOMContentLoaded', () =>
      observer.observe(document.documentElement, {
        subtree: true,
        attributes: true,
        attributeFilter: ['data-judgement'],
      }),
    );
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);
  // Stamp the stress hits ahead of delivery: the scoring watermark advances
  // with the wall clock, so a hit stamped "now" and delivered a frame late
  // under load can be rejected as a late delivery before it ever paints. The
  // hits are deliberately unmatched, so the lead changes no assertion.
  await page.evaluate(() => {
    const input = (window as any).__performanceInput;
    for (let index = 0; index < 64; index++)
      input.dispatch([0x99, index % 8 === 0 ? 36 : 38, 40 + (index % 88)], performance.now() + 600 + index * 0.1);
  });
  // The paint still happens (no dropped or stale feedback), and every
  // judgement mutation ran in a task after the coalescing frame's rendering
  // steps rather than inside the frame's callback batch, where it would
  // extend the same frame's critical path ahead of its paint.
  await expect(page.locator('.score-note[data-judgement],.unmatched-hit-marker').first()).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).__feedbackPaintTurn.taskBatch)).toBeGreaterThan(0);
  const turn = await page.evaluate(() => (window as any).__feedbackPaintTurn);
  expect(turn.frameBatch).toBe(0);
});

test('live hit feedback never rewinds the playhead within a bar', async ({ page }) => {
  await page.goto('/');
  // The x1 mirror this test observes on the hidden #playhead line is written
  // only while the opt-in perfCounters channel is enabled.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('120');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('#playhead')).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);
  const movement = await page.evaluate(
    () =>
      new Promise<{ deltas: number[]; feedbackCount: number }>((resolve) => {
        const playhead = document.querySelector('#playhead')!;
        const deltas: number[] = [];
        const observer = new MutationObserver((records) => {
          const current = Number(playhead.getAttribute('x1'));
          for (const record of records) if (record.oldValue !== null) deltas.push(current - Number(record.oldValue));
        });
        observer.observe(playhead, { attributes: true, attributeFilter: ['x1'], attributeOldValue: true });
        const hits = setInterval(
          () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', code: 'KeyJ', bubbles: true })),
          50,
        );
        setTimeout(() => {
          clearInterval(hits);
          observer.disconnect();
          resolve({
            deltas,
            feedbackCount: document.querySelectorAll('.score-note[data-judgement],.unmatched-hit-marker').length,
          });
        }, 650);
      }),
  );
  expect(movement.deltas.length).toBeGreaterThan(10);
  expect(movement.feedbackCount).toBeGreaterThan(0);
  expect(Math.min(...movement.deltas)).toBeGreaterThanOrEqual(-0.01);
});

test('dense MIDI traffic and a delayed frame recover both views to the audio timeline', async ({ page }) => {
  test.setTimeout(60_000);
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
    // The traffic below must arrive through the MIDI input path so its event
    // timestamps can be chosen explicitly (see the delivery note in the
    // sampling loop). This mirrors the simulated input used by
    // scripts/performance/run.mjs.
    const input: {
      id: string;
      name: string;
      manufacturer: string;
      type: string;
      state: string;
      connection: string;
      onmidimessage: ((event: { data: Uint8Array; timeStamp: number }) => void) | null;
      onstatechange: ((event: unknown) => void) | null;
      open: () => Promise<unknown>;
      close: () => Promise<unknown>;
      addEventListener: () => void;
      removeEventListener: () => void;
      dispatch: (data: number[], timestamp?: number) => void;
    } = {
      id: 'perf-kit',
      name: 'Performance Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatch: (data, timestamp = performance.now()) =>
        input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __rudimentPerfInput: input });
  });
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary('public/exercises/performance/dense.mid', 'Performance Dense'),
  );
  await expect(page.locator('.score-note')).toHaveCount(
    manifest.fixtures.dense.bars * 4 * manifest.fixtures.dense.subdivision,
  );
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);
  await page.waitForFunction(() => typeof (window as any).__rudimentPerfInput?.onmidimessage === 'function', null, {
    timeout: 15_000,
  });
  for (const view of ['notation', 'highway'] as const) {
    // Switching views via the header toggle (#100) no longer pauses the run,
    // so there is no Resume step before sampling.
    if (view === 'highway') {
      await selectDisplayMode(page, 'Highway');
    }
    const result = await page.evaluate(async (currentView) => {
      const app = (window as any).rudiment;
      const samples: { error: number; interval: number }[] = [];
      let previous = performance.now();
      const read = () => {
        if (currentView === 'notation') return Number(document.querySelector('#playhead')?.getAttribute('data-beat'));
        const svg = document.querySelector<SVGSVGElement>('.highway-svg')!;
        const translate = svg.querySelector<SVGGElement>('.highway-moving')!.transform.baseVal.consolidate()!.matrix.e;
        return (svg.viewBox.baseVal.width / 2 - translate) / Math.max(80, svg.viewBox.baseVal.width / 10);
      };
      // Hits are stamped 600 ms into the future on purpose: the scoring
      // watermark advances to (now − 32 ms delivery grace) every frame, so a
      // wall-clock-stamped hit queued before a long render frame — common at
      // 240 BPM with 2 560 notes — is rejected as a late delivery, which
      // deliberately stops the run and would end the measured session. A
      // future stamp keeps every hit deliverable across such frames without
      // changing any assertion below.
      const dispatchHits = () => {
        const lead = performance.now() + 600;
        const input = (window as any).__rudimentPerfInput;
        input.dispatch([0x99, 38, 96], lead);
        input.dispatch([0x99, 36, 96], lead + 1);
      };
      for (let index = 0; index < 32; index++) {
        if (index % 3 === 0) dispatchHits();
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
        const now = performance.now();
        samples.push({ error: Math.abs(read() - app.currentAudioBeat()), interval: now - previous });
        previous = now;
      }
      const before = read(),
        start = performance.now();
      while (performance.now() - start < 90) {
        /* Simulate a blocked main thread. */
      }
      dispatchHits();
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const after = read(),
        timeline = app.currentAudioBeat();
      return {
        before,
        after,
        timeline,
        samples,
        errorRow: document.querySelector('.error-row:not(.hidden)')?.textContent?.trim() ?? null,
      };
    }, view);
    // A stopped run would make every sync number meaningless, so fail with
    // the actual scoring error instead of a confusing sample count.
    expect(result.errorRow, `run stopped during ${view} sampling`).toBeNull();
    expect(result.samples.filter((sample) => sample.error < 0.12).length).toBeGreaterThan(24);
    expect(result.after - result.before).toBeGreaterThan(0.15);
    expect(Math.abs(result.after - result.timeline)).toBeLessThan(0.12);
  }
});

// Issue 382: the presentation-consistency analysis must run over the real
// elements, not only injected unit traces. The opt-in playhead debug channel
// records, per animation frame, the production playhead's rendered beat, the
// reference projection's beat and the independent authoritative transport, all
// in the same display coordinate. One cumulative run is reduced by the same
// analyzePlayheadConsistency used by the deterministic unit tests.
test('presentation consistency: production playhead and reference projection stay on the transport over a cumulative run', async ({
  page,
}) => {
  test.setTimeout(90_000);
  await page.goto('/?playhead-debug=1');
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('120');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect(page.locator('.playhead-reference-overlay')).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.05);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.playheadDebugSnapshot().frames.length))
    .toBeGreaterThan(120);

  const { samples, loopBeats } = await page.evaluate(() => {
    const snapshot = (window as any).rudiment.playheadDebugSnapshot();
    return {
      loopBeats: snapshot.loopBeats,
      samples: snapshot.frames.map((frame: any) => ({
        intervalMs: frame.frame_interval_ms,
        beat: frame.green_beat,
        referenceBeat: frame.blue_beat,
        transportBeat: frame.transport_beat,
      })),
    };
  });
  const usable = samples.filter(
    (sample: { beat?: number; referenceBeat?: number; transportBeat?: number }) =>
      Number.isFinite(sample.beat) && Number.isFinite(sample.referenceBeat) && Number.isFinite(sample.transportBeat),
  );
  // A cumulative window, not a handful of frames: the 7.6-beat question is
  // about accumulation, so a short trace could not settle it.
  expect(usable.length).toBeGreaterThan(100);
  expect(Number.isFinite(loopBeats)).toBe(true);

  const analysis = analyzePlayheadConsistency(usable, { loopBeats });
  expect(analysis.flags.projectionFault, JSON.stringify(analysis.production)).toBe(false);
  expect(analysis.flags.referenceFault, JSON.stringify(analysis.reference)).toBe(false);
  expect(analysis.flags.recoveryFault, JSON.stringify(analysis.recovery)).toBe(false);
  expect(analysis.monotonic.rewindFault).toBe(false);

  // The same real trace with a deliberately broken reference projection must
  // be flagged, so the assertion above is discriminating rather than vacuous.
  const broken = usable.map((sample: { referenceBeat: number }, index: number) =>
    index > usable.length / 2 ? { ...sample, referenceBeat: sample.referenceBeat + 1 } : sample,
  );
  expect(analyzePlayheadConsistency(broken, { loopBeats }).flags.referenceFault).toBe(true);

  await page.getByRole('button', { name: /Pause/ }).click();
});
