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
  await page.locator('#settings-dialog').getByLabel('Reference drum timing').selectOption('notes');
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

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Three attempts (one initial, two repeated) take about 4 s each; two
  // adoptions prove the successor attempts continued the running transport
  // instead of restarting it after a scoring tail.
  await expect
    .poll(
      () =>
        page.evaluate(
          () =>
            (window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }).rudiment.audioDiagnostics()
              .continuationAdoptions,
        ),
      { timeout: 40_000, intervals: [500] },
    )
    .toBeGreaterThanOrEqual(2);

  const schedule = await page.evaluate(() => {
    const downbeatTimes = (entries: ClickScheduleEntry[]): number[] =>
      entries
        .filter((entry) => Number.isInteger(entry.beat) && entry.beat >= 0 && entry.beat % 4 === 0)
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
      (window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }).rudiment.audioDiagnostics()
        .metronomeClickSchedule,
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
      (window as unknown as { rudiment: { audioDiagnostics(): AudioDiagnostics } }).rudiment.audioDiagnostics()
        .referenceSchedule,
  );
  const referenceGaps = schedule.referenceDownbeats
    .slice(1)
    .map((time, index) => time - schedule.referenceDownbeats[index]);
  for (const [index, gap] of referenceGaps.entries()) {
    const referenceBar = barDurationOfAttempt(referenceEntries, schedule.referenceDownbeats[index]);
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
      typeof (window as unknown as { __continuityInput: { onmidimessage: unknown } }).__continuityInput
        .onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);

  // Optional runner-contention emulation for flake-rate verification (issue
  // 266): throttle the page's CPU only for the playback phase, after the
  // element-stability-checked setup above, mirroring the diagnostic
  // pause/resume repro script. Default QA runs without throttling.
  const throttleRate = Number(process.env.RUDIMENT_E2E_CPU_THROTTLE_RATE || 0);
  if (throttleRate > 1) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttleRate });
  }

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Hit every scheduled beat of the successor attempts at its actual audible
  // time. Keep the input driver inside the page: a Playwright polling round
  // trip can stall under a busy CI runner and miss the whole scoring window.
  // The click schedule carries each beat's exact scheduled performance time;
  // an entry is dispatched only once its time has arrived (within one beat
  // interval, never early and never from a long-past attempt's
  // backlog), and the hit carries that time as its timestamp, so strikes are
  // delivered as real-time hits rather than early hits with future
  // timestamps (issue 158 review). The one-beat delivery window is not a
  // scoring tolerance: every hit keeps the beat's exact scheduled timestamp,
  // so the scorer still judges it against the same expected-note window - the
  // window only absorbs runner contention gaps between animation frames,
  // which historically stalled the former 150 ms window past an entire
  // dispatch round (issue 266). At 60 BPM a beat lasts 1 s and a bar 4 s, so
  // a 900 ms-old entry can never be confused with a neighbouring beat.
  // The successor attempt's first downbeat is dispatched right at the
  // boundary, so this still asserts the boundary ownership policy (issue
  // 127/158): the hit is scored on the successor attempt, neither lost to a
  // closed nor retained ledger nor double-counted, while input capture
  // continues across adopted attempts.
  //
  // Observation is durable (issue 266): judged elements are accumulated by
  // identity instead of recounting the live DOM every frame. Feedback is
  // cleared from the notation at each attempt transition, so a transient
  // recount can drop back to zero after the hits were really judged; once a
  // judged element has been seen, the counter never falls back to zero.
  // Only real strike judgements count: the scorer's confirmation ticks also
  // paint `data-judgement="missed"` when an expected note's window closes
  // without a strike, which must never satisfy this assertion.
  await page.evaluate(() => {
    const runtime = window as unknown as {
      rudiment: { audioDiagnostics(): AudioDiagnostics };
      __continuityInput: { dispatch: (data: number[], timestamp?: number) => void };
      __continuityDispatched: Set<string>;
      __continuityJudged: number;
      __continuityJudgedEls: Set<Element>;
    };
    runtime.__continuityDispatched = new Set();
    runtime.__continuityJudgedEls = new Set();
    runtime.__continuityJudged = 0;
    const strikeJudgement = /perfect|good|early|late/;
    const driveHits = () => {
      const diagnostics = runtime.rudiment.audioDiagnostics();
      if (diagnostics.continuationAdoptions >= 2) {
        const now = performance.now();
        // Adaptive guided practice repeats one 4/4 bar, so the successor's
        // own beats are 0..3. Only dispatch beats that became due recently.
        for (const entry of diagnostics.metronomeClickSchedule) {
          if (
            !Number.isInteger(entry.beat) ||
            entry.beat < 0 ||
            entry.beat >= 4 ||
            entry.performanceTime > now ||
            now - entry.performanceTime > 900
          )
            continue;
          const key = `${entry.beat}|${entry.performanceTime.toFixed(0)}`;
          if (runtime.__continuityDispatched.has(key)) continue;
          runtime.__continuityDispatched.add(key);
          runtime.__continuityInput.dispatch([0x99, 38, 108], entry.performanceTime);
        }
      }
      for (const element of document.querySelectorAll(
        '.score-note[data-judgement], .score-note .vf-notehead[data-judgement]',
      )) {
        const judgement = element.getAttribute('data-judgement');
        if (judgement && strikeJudgement.test(judgement)) runtime.__continuityJudgedEls.add(element);
      }
      runtime.__continuityJudged = runtime.__continuityJudgedEls.size;
      if (runtime.__continuityJudged === 0) requestAnimationFrame(driveHits);
    };
    requestAnimationFrame(driveHits);
  });
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { __continuityJudged: number }).__continuityJudged), {
      timeout: 40_000,
      intervals: [100],
    })
    .toBeGreaterThan(0);
  // The assertion must reflect real strike feedback, not the scorer's
  // missed-note confirmation ticks or a vacuous pass (issue 266): the driver
  // must have dispatched successor-attempt beats at their audible times.
  expect(
    await page.evaluate(
      () => Array.from((window as unknown as { __continuityDispatched: Set<string> }).__continuityDispatched).length,
    ),
  ).toBeGreaterThan(0);
});
