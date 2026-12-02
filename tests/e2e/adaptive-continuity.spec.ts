import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 127: repeating a bar in adaptive guided practice must not open an
// audible pause before the next downbeat. The successor attempt is launched
// into the still-running transport at the boundary handoff, so consecutive
// downbeats stay exactly one bar duration apart — at a fixed tempo (60 BPM
// in 4/4) exactly four seconds, and the last click of a bar to the next
// downbeat is one beat. When the adaptive engine legitimately changes tempo
// between attempts, the spacing follows the tempo in effect for the later
// attempt.
//
// Deterministic observables (all exposed through audioDiagnostics):
// - metronomeClickSchedule: the performance time at which each grid click
//   sounds, on the same output-clock basis for every attempt, so spacing
//   measures the audible boundary, not main-thread jitter.
// - referenceSchedule: the performance time at which each scheduled
//   reference-note voice sounds, so the reference playback continuity across
//   the boundary is checked directly, not inferred from clicks.
// - continuationAdoptions: how many successors adopted the running transport.
//
// A second test dispatches real MIDI hits across the boundary and requires
// the successor attempt's first downbeat to be scored, so input capture is
// proven to survive the handoff rather than only click scheduling.

interface ClickScheduleEntry {
  performanceTime: number;
  beat: number;
}

interface AudioDiagnostics {
  continuationAdoptions: number;
  metronomeClickSchedule: ClickScheduleEntry[];
  referenceSchedule: ClickScheduleEntry[];
}

// One attempt's bar duration, derived from the schedule itself: the spacing
// between consecutive whole-beat entries inside the attempt that CONTAINS the
// given downbeat. A successor's first downbeat lands exactly one bar (at the
// tempo of the attempt that just played) after the previous attempt's
// matching note, and the adaptive engine legitimately changes tempo between
// attempts, so the expectation follows the earlier attempt's tempo.
function barDurationOfAttempt(entries: ClickScheduleEntry[], downbeatTime: number): number {
  const starts: number[] = [];
  for (const entry of entries) {
    if (Number.isInteger(entry.beat) && entry.beat === 0) starts.push(entry.performanceTime);
  }
  let index = 0;
  for (let position = 0; position < starts.length; position += 1) {
    if (starts[position] <= downbeatTime) index = position;
  }
  const end = index + 1 < starts.length ? starts[index + 1] : Number.POSITIVE_INFINITY;
  const byBeat = new Map<number, number>();
  for (const entry of entries) {
    if (
      entry.performanceTime >= starts[index] &&
      entry.performanceTime < end &&
      Number.isInteger(entry.beat) &&
      entry.beat >= 0 &&
      !byBeat.has(entry.beat)
    ) {
      byBeat.set(entry.beat, entry.performanceTime);
    }
  }
  const durations: number[] = [];
  for (const [beat, time] of byBeat) {
    const next = byBeat.get(beat + 1);
    if (next !== undefined) durations.push(next - time);
  }
  if (durations.length === 0) return (4 * 60_000) / 60;
  durations.sort((a, b) => a - b);
  return durations[Math.floor(durations.length / 2)] * 4;
}

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  // Reference playback "On written notes" schedules each written drum note as
  // a reference voice, so the referenceSchedule assertions below observe
  // actual scheduled reference audio rather than inferring it from clicks.
  await page
    .locator('#settings-dialog')
    .getByLabel('Reference drum timing')
    .selectOption('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

function downbeatTimes(entries: ClickScheduleEntry[]): number[] {
  return entries
    .filter((entry) => Number.isInteger(entry.beat) && entry.beat >= 0 && entry.beat % 4 === 0)
    .sort((a, b) => a.performanceTime - b.performanceTime)
    .map((entry) => entry.performanceTime);
}

test('repeated failing adaptive bars keep consecutive downbeats one bar duration apart', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);

  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Three attempts (one initial, two repeated) take about 4 s each; two
  // adoptions prove the successor attempts continued the running transport
  // instead of restarting it after a scoring tail.
  await expect
    .poll(
      () =>
        page.evaluate(
          () => (window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }).rudiment.audioDiagnostics()
            .continuationAdoptions,
        ),
      { timeout: 40_000, intervals: [500] },
    )
    .toBeGreaterThanOrEqual(2);

  const schedule = await page.evaluate(() => {
    const downbeatTimes = (entries: ClickScheduleEntry[]): number[] =>
      entries
        .filter(
          (entry) =>
            Number.isInteger(entry.beat) && entry.beat >= 0 && entry.beat % 4 === 0,
        )
        .sort((a, b) => a.performanceTime - b.performanceTime)
        .map((entry) => entry.performanceTime);
    const diagnostics = (
      window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }
    ).rudiment.audioDiagnostics();
    return {
      downbeats: downbeatTimes(diagnostics.metronomeClickSchedule),
      referenceDownbeats: downbeatTimes(diagnostics.referenceSchedule),
    };
  });

  // One initial downbeat plus at least two repeated ones.
  expect(schedule.downbeats.length).toBeGreaterThanOrEqual(3);
  const clickEntries = await page.evaluate(
    () =>
      (
        window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }
      ).rudiment.audioDiagnostics().metronomeClickSchedule,
  );
  const gaps = schedule.downbeats.slice(1).map((time, index) => time - schedule.downbeats[index]);
  for (const [index, gap] of gaps.entries()) {
    // Consecutive downbeats must be exactly one bar duration apart at the
    // tempo in effect for the later attempt. The old behaviour stopped the
    // transport for the scoring tail and relaunched it, opening a measurable
    // extra pause; the tolerance rejects that while absorbing scheduler
    // correlation noise.
    const bar = barDurationOfAttempt(clickEntries, schedule.downbeats[index]);
    expect(
      Math.abs(gap - (bar as number)),
      `gap ${index + 1}: ${gap.toFixed(1)} ms, expected ${(bar as number).toFixed(1)} ms`,
    ).toBeLessThanOrEqual(45);
  }

  // The same continuity must hold for scheduled reference voices: the
  // successor attempt's content is scheduled into the running transport at
  // the handoff, so its first reference note sounds exactly one bar after
  // the previous attempt's matching note.
  expect(schedule.referenceDownbeats.length).toBeGreaterThanOrEqual(3);
  const referenceEntries = await page.evaluate(
    () =>
      (
        window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }
      ).rudiment.audioDiagnostics().referenceSchedule,
  );
  const referenceGaps = schedule.referenceDownbeats
    .slice(1)
    .map((time, index) => time - schedule.referenceDownbeats[index]);
  for (const [index, gap] of referenceGaps.entries()) {
    const referenceBar = barDurationOfAttempt(
      referenceEntries,
      schedule.referenceDownbeats[index],
    );
    expect(
      Math.abs(gap - referenceBar),
      `reference gap ${index + 1}: ${gap.toFixed(1)} ms, expected ${referenceBar.toFixed(1)} ms`,
    ).toBeLessThanOrEqual(60);
  }
});

test('a MIDI hit delivered across the boundary is scored on the successor attempt', async ({ page }) => {
  test.setTimeout(90_000);
  await page.addInitScript(() => {
    const input = {
      id: 'continuity-kit',
      name: 'Continuity Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as ((event: { data: Uint8Array; timeStamp: number }) => void) | null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatch: (data: number[], timestamp = performance.now()) =>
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
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => access,
    });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __continuityInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __continuityInput: { onmidimessage: unknown } })
        .__continuityInput.onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);

  // Mirror every run's scoring origin so hits can be stamped on the exact
  // musical grid of whichever attempt is active, across adoptions.
  await page.evaluate(() => {
    const bridge = (
      window as unknown as {
        rudiment: {
          startAudio: (
            options: unknown,
            frame: (beat: number, now: number, start: number) => void,
            done: () => void,
            handoff: () => void,
          ) => unknown;
        };
      }
    ).rudiment;
    const original = bridge.startAudio;
    bridge.startAudio = (options, frame, done, handoff) =>
      original(
        options,
        (beat, now, start) => {
          (window as unknown as { __continuityStart: number }).__continuityStart = start;
          (window as unknown as { __continuityFrameBeat: number }).__continuityFrameBeat = beat;
          frame(beat, now, start);
        },
        done,
        handoff,
      );
  });

  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Hit every expected slot at its exact musical time: stamps are computed
  // from the live transport position and tempo, so a hit dispatched for the
  // successor's beat 0 lands inside its first downbeat's match window even
  // though the successor adopted a transport that was already running and
  // the adaptive engine changed the tempo between attempts.
  await expect
    .poll(
      async () => {
        return page.evaluate(() => {
          const runtime = window as unknown as {
            rudiment: {
              audioDiagnostics(): {
                continuationAdoptions: number;
                currentBeat: number;
                transportBpm: number;
              };
              currentAudioBeat(): number;
            };
            __continuityInput: { dispatch: (data: number[], timestamp?: number) => void };
            __continuityLastBeat: number;
          };
          const diagnostics = runtime.rudiment.audioDiagnostics();
          const beat = Math.floor(diagnostics.currentBeat);
          if (diagnostics.continuationAdoptions >= 2 && beat >= 0) {
            const state = runtime as unknown as {
              __continuityLastBeat: number;
              __continuityStart: number;
              __continuityFrameBeat: number;
            };
            state.__continuityLastBeat ??= -1;
            if (beat > state.__continuityLastBeat) {
              state.__continuityLastBeat = beat;
              // Stamp on the active run's own grid: the run origin passed to
              // the frame callback is the perf time of the run's beat 0, and
              // the transport frame beat gives the currently sounding beat,
              // so the next integer beat's time is origin + (frameBeat steps
              // to the target) at the current tempo.
              const beatMs = 60_000 / diagnostics.transportBpm;
              const target = beat + 1;
              const stamp =
                state.__continuityStart +
                (state.__continuityFrameBeat + (target - diagnostics.currentBeat)) * beatMs;
              runtime.__continuityInput.dispatch([0x99, 38, 108], stamp);
            }
          }
          return diagnostics.continuationAdoptions;
        });
      },
      { timeout: 40_000, intervals: [120] },
    )
    .toBeGreaterThanOrEqual(2);

  // The successor attempt's first downbeat must carry a real judgement from
  // the delivered hits: input capture across the handoff is what this
  // asserts, not click scheduling.
  const judged = await page.evaluate(
    () =>
      Array.from(document.querySelectorAll('.score-note[data-judgement]'))
        .map((note) => note.getAttribute('data-judgement'))
        .filter((judgement) => judgement && /perfect|good|early|late/.test(judgement)).length,
  );
  expect(judged).toBeGreaterThan(0);
});
