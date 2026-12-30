import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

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

// One dispatched schedule entry and the score note its strike judgement
// landed on. `targetBeat` is the judged note's written `data-beat`; it stays
// null until a strike paint is attributed to the entry. `strikes` counts the
// strike paints observed on that note within the entry's attempt generation,
// so exactly one is the contract. `settled` marks an entry whose observation
// window elapsed without any attributable strike (a lost hit).
interface ContinuityEntry {
  key: string;
  beat: number;
  performanceTime: number;
  attempt: number;
  targetBeat: number | null;
  strikes: number;
  settled: boolean;
}

// Strike-paint accounting for one attempt generation: the paints must equal
// the entries dispatched into the attempt, so no strike feedback exists that
// no dispatched hit explains.
interface ContinuityAttemptSummary {
  index: number;
  dispatched: number;
  strikePaints: number;
  units: { beat: string | null; strikes: number }[];
}

interface ContinuityStatus {
  entries: ContinuityEntry[];
  attempts: ContinuityAttemptSummary[];
  dispatched: number;
  settled: boolean;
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
  await setCountIn(page, '0');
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

test('adopted later-bar continuation does not announce a count-in at the seam', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/');
  await disableCountIn(page);
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await page.evaluate(() => {
    const labels: string[] = [];
    (window as any).__handoffLabels = labels;
    const root = document.querySelector('#visual-metronome')!;
    new MutationObserver(() => {
      const diagnostics = (window as any).rudiment?.audioDiagnostics?.();
      if (diagnostics?.continuationAdoptions > 0) labels.push(root.getAttribute('aria-label') ?? '');
    }).observe(root, { attributes: true, attributeFilter: ['aria-label'] });
  });
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().continuationAdoptions), {
      timeout: 30_000,
    })
    .toBeGreaterThan(0);
  await expect.poll(() => page.evaluate(() => (window as any).__handoffLabels.length)).toBeGreaterThan(1);
  expect(await page.evaluate(() => (window as any).__handoffLabels)).not.toContainEqual(
    expect.stringMatching(/count-in/),
  );
});

test('repeated failing adaptive bars keep consecutive downbeats one bar duration apart', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);

  await page.getByRole('button', { name: 'Coach' }).click();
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
    //
    // The initial attempt's scoring origin is provisional and reconciled
    // once against the output clock (issue 347 F1): its logged clicks
    // predate that one-shot correction, so the first gap carries the
    // correction offset instead of measuring a transport pause. Repeat
    // continuity - the regression this guards - starts at the first
    // successor.
    if (index === 0) continue;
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
  test.setTimeout(120_000);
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
      // Every hit is delivered with the scheduled onset it represents (the
      // metronome entry's performanceTime); no caller may fall back to the
      // wall clock, which would turn a late frame into a late strike.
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

  await page.getByRole('button', { name: 'Coach' }).click();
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
  // Observation is durable and per-dispatch (issue 266 review): every
  // dispatched schedule entry is attributed to the score-note element whose
  // strike judgement it produced. A MutationObserver records each strike
  // paint (`data-judgement` gaining perfect/good/early/late on a
  // `.score-note` group or its notehead) bucketed by attempt generation;
  // generations are detected from the feedback clear at each attempt
  // transition (the scorer removes those attributes when it closes an
  // attempt's ledger), so strikes are counted separately per attempt.
  // Because the beats are at least one beat apart, at most one entry becomes
  // due per frame: the strike that appears is attributed to the dispatched
  // entry whose schedule beat matches the painted note's written beat (the
  // most recently dispatched still-unresolved match inside the same attempt
  // generation), and later paints on an already-attributed note count as
  // duplicate strikes. Only real strike judgements count: the scorer's
  // confirmation ticks also paint
  // `data-judgement="missed"` when an expected note's window closes without
  // a strike, and unmatched-strike markers live outside `.score-note`, so
  // neither can satisfy the assertions below.
  await page.evaluate(() => {
    const runtime = window as unknown as {
      rudiment: { audioDiagnostics(): AudioDiagnostics };
      __continuityInput: { dispatch: (data: number[], timestamp?: number) => void };
      __continuityDispatched: Set<string>;
      __continuityStatus: () => ContinuityStatus;
      __continuityStop: () => void;
    };
    runtime.__continuityDispatched = new Set();
    const entries: ContinuityEntry[] = [];
    const strikeJudgement = /perfect|good|early|late/;
    // Strike-paint events per attempt generation. The key is the `.score-note`
    // group: a judgement is painted on the group and/or its notehead, which
    // belong to the same written note and must not count twice.
    const strikeUnits = new Map<number, Map<Element, number>>();
    let attempt = 0;
    let claimedUnits = new Map<Element, ContinuityEntry>();
    let pendingBatch: { entries: ContinuityEntry[]; snapshot: Set<Element>; dispatchedAt: number } | null = null;
    let rafId = 0;
    let running = true;

    const strikeUnitOf = (element: Element): Element | null => element.closest('.score-note');

    const closeAttempt = () => {
      // A closed generation can no longer be attributed (issue 267 review):
      // entries dispatched into the closing generation whose judgement never
      // appeared before the ledger clear are settled as unobserved — they
      // still fail the exactly-once assertion below — instead of lingering
      // unresolved forever, and no later paint may claim them.
      for (const entry of entries) {
        if (entry.attempt === attempt && entry.targetBeat === null && !entry.settled) entry.settled = true;
      }
      attempt += 1;
      claimedUnits = new Map();
      pendingBatch = null;
    };

    const observer = new MutationObserver((records) => {
      // Transition-order accounting (issue 267 review): each record's
      // post-write value is resolved in order — the following record's
      // oldValue for the same element, or the live attribute value for the
      // element's last record — so a ledger clear followed by a fresh strike
      // paint inside one observer batch is processed as two ordered
      // transitions instead of collapsing into the final attribute value.
      // Paints are counted and claimed against the generation in effect when
      // they were written, so a predecessor-attempt strike painted after the
      // attempt transition can no longer be deduplicated into the
      // successor's claim and pass the exactly-once assertion: it is counted
      // in the successor generation, where it either surfaces as a duplicate
      // strike or fails the per-attempt accounting below. Residual
      // ambiguity: a paint whose DOM write lands after the clear cannot be
      // distinguished from a successor-attempt strike by mutation timing
      // alone, so it is refused attribution to the closed generation and
      // becomes visible evidence — never silently merged.
      const paintedUnits = new Set<Element>();
      const nextOldValue = new Map<Element, string>();
      for (let index = records.length - 1; index >= 0; index -= 1) {
        const record = records[index];
        const element = record.target as Element;
        const from = record.oldValue ?? '';
        const to = nextOldValue.get(element) ?? element.getAttribute('data-judgement') ?? '';
        nextOldValue.set(element, from);
        const unit = strikeUnitOf(element);
        if (!unit) continue;
        const hadStrike = strikeJudgement.test(from);
        const hasStrike = strikeJudgement.test(to);
        if (hadStrike && !hasStrike) {
          // The unit's previous judgement ended: the ledger clear at an
          // attempt transition. Close the generation before any paint that
          // follows this record in the batch. A clear that happens before
          // this driver has dispatched anything (or after the previous
          // closure, within the same clear batch) has no activity to split
          // and must not advance the generation.
          paintedUnits.delete(unit);
          const active =
            (strikeUnits.get(attempt)?.size ?? 0) > 0 || entries.some((entry) => entry.attempt === attempt);
          if (active) closeAttempt();
          continue;
        }
        if (!hasStrike || paintedUnits.has(unit)) continue;
        // A strike paint (fresh, or repainted over an earlier judgement).
        // One judgement is painted on the group and/or its notehead, so only
        // the unit's first paint since its last in-batch clear counts; a
        // later batch counts again, which is how a duplicate strike stays
        // visible.
        paintedUnits.add(unit);
        const counts = strikeUnits.get(attempt) ?? new Map<Element, number>();
        strikeUnits.set(attempt, counts);
        counts.set(unit, (counts.get(unit) ?? 0) + 1);
        const claimed = claimedUnits.get(unit);
        if (claimed && claimed.attempt === attempt) {
          claimed.strikes += 1;
          continue;
        } else {
          // Attribution must survive delayed observation (issue 267 review):
          // under runner contention a strike paint can arrive after the
          // dispatch round that produced it was superseded or its batch
          // settled, and FIFO batch attribution would hand the paint to the
          // wrong entry - leaving the real owner unresolved and double-counting
          // the wrong one. Instead, attribute to the most recently dispatched
          // still-unresolved entry of the same attempt generation whose
          // schedule beat matches the painted note's written beat. Beats
          // repeat across attempts, but generations are separated above, and
          // entries are at least one beat apart, so a match is unambiguous.
          const writtenBeat = Number(unit.getAttribute('data-beat'));
          let attribution: ContinuityEntry | null = null;
          if (Number.isFinite(writtenBeat)) {
            const matching = entries.filter(
              (entry) =>
                entry.attempt === attempt &&
                entry.targetBeat === null &&
                !entry.settled &&
                entry.beat === ((writtenBeat % 4) + 4) % 4,
            );
            if (matching.length > 0) {
              attribution = matching.reduce((latest, entry) =>
                entry.performanceTime > latest.performanceTime ? entry : latest,
              );
            }
          }
          if (!attribution) {
            // Defensive fallback only when the written beat yields no match:
            // stay inside the still-open batch and behind the snapshot guard,
            // so a note already judged before this batch was dispatched cannot
            // be claimed as evidence for it. No cross-batch or cross-attempt
            // attribution is attempted; an unexplained paint remains
            // unattributed and fails the per-attempt accounting below.
            if (
              pendingBatch &&
              pendingBatch.entries[0]?.attempt === attempt &&
              !pendingBatch.snapshot.has(unit) &&
              !claimedUnits.has(unit)
            ) {
              attribution = pendingBatch.entries.find((entry) => entry.targetBeat === null && !entry.settled) ?? null;
            }
          }
          if (attribution) {
            attribution.targetBeat = Number.isFinite(writtenBeat) ? writtenBeat : attribution.targetBeat;
            attribution.strikes = 1;
            attribution.settled = false;
            claimedUnits.set(unit, attribution);
          }
        }
      }
    });
    observer.observe(document.documentElement, {
      subtree: true,
      attributes: true,
      attributeFilter: ['data-judgement'],
      // oldValue resolves each record's transition in order (issue 267
      // review); without it a clear followed by a fresh paint in one batch
      // collapses into the final attribute value.
      attributeOldValue: true,
    });

    const driveHits = () => {
      if (!running) return;
      const now = performance.now();
      const diagnostics = runtime.rudiment.audioDiagnostics();
      if (diagnostics.continuationAdoptions >= 2) {
        // Adaptive guided practice repeats one 4/4 bar, so the successor's
        // own beats are 0..3. Only dispatch beats that became due recently.
        const due: { beat: number; performanceTime: number; key: string }[] = [];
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
          due.push({ beat: entry.beat, performanceTime: entry.performanceTime, key });
        }
        if (due.length > 0) {
          // Snapshot the strike-judged notes before dispatching so a new
          // strike is attributable to these entries and never to feedback
          // that was already on screen.
          const snapshot = new Set<Element>();
          for (const element of document.querySelectorAll(
            '.score-note[data-judgement], .score-note .vf-notehead[data-judgement]',
          )) {
            const value = element.getAttribute('data-judgement');
            if (value && strikeJudgement.test(value)) {
              const unit = strikeUnitOf(element);
              if (unit) snapshot.add(unit);
            }
          }
          if (pendingBatch) {
            // A still-unresolved older batch can no longer be claimed
            // (attribution must not cross dispatch rounds).
            for (const entry of pendingBatch.entries) if (entry.targetBeat === null) entry.settled = true;
          }
          const batch: ContinuityEntry[] = [];
          for (const entry of due) {
            runtime.__continuityDispatched.add(entry.key);
            runtime.__continuityInput.dispatch([0x99, 38, 108], entry.performanceTime);
            const record: ContinuityEntry = {
              key: entry.key,
              beat: entry.beat,
              performanceTime: entry.performanceTime,
              attempt,
              targetBeat: null,
              strikes: 0,
              settled: false,
            };
            entries.push(record);
            batch.push(record);
          }
          pendingBatch = { entries: batch, snapshot, dispatchedAt: now };
        }
      }
      if (pendingBatch && now - pendingBatch.dispatchedAt > 2000) {
        for (const entry of pendingBatch.entries) if (entry.targetBeat === null) entry.settled = true;
        pendingBatch = null;
      }
      rafId = requestAnimationFrame(driveHits);
    };
    requestAnimationFrame(driveHits);

    runtime.__continuityStatus = () => {
      const attempts: ContinuityAttemptSummary[] = [];
      for (const [index, counts] of strikeUnits) {
        attempts.push({
          index,
          dispatched: entries.filter((entry) => entry.attempt === index).length,
          strikePaints: [...counts.values()].reduce((sum, count) => sum + count, 0),
          units: [...counts.entries()].map(([unit, strikes]) => ({ beat: unit.getAttribute('data-beat'), strikes })),
        });
      }
      return {
        entries: entries.map((entry) => ({ ...entry })),
        attempts,
        dispatched: runtime.__continuityDispatched.size,
        settled:
          entries.length > 0 &&
          entries.every((entry) => entry.targetBeat !== null || entry.settled) &&
          entries.filter((entry) => entry.beat === 0).length >= 2 &&
          new Set(entries.map((entry) => entry.attempt)).size >= 2,
      };
    };
    runtime.__continuityStop = () => {
      running = false;
      cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  });
  await expect
    .poll(
      () =>
        page.evaluate(
          () => (window as unknown as { __continuityStatus(): ContinuityStatus }).__continuityStatus().settled,
        ),
      {
        // Two full-selection attempts at the assessment tempo are enough for
        // the successor downbeat to be dispatched on a second attempt
        // generation; the slower learning policy may hold the whole sheet for
        // several attempts, so allow more than one attempt duration.
        timeout: 75_000,
        intervals: [100],
      },
    )
    .toBe(true);
  // Stop the driver so the page is quiescent while the collected log is
  // examined, then read the full accounting.
  const status = await page.evaluate(() => {
    const runtime = window as unknown as {
      __continuityStatus(): ContinuityStatus;
      __continuityStop(): void;
    };
    const summary = runtime.__continuityStatus();
    runtime.__continuityStop();
    return summary;
  });
  // The assertions must reflect real strike feedback, not the scorer's
  // missed-note confirmation ticks or a vacuous pass (issue 266): the driver
  // must have dispatched successor-attempt beats at their audible times, and
  // every dispatch must be logged with its judgement outcome.
  expect(status.dispatched).toBeGreaterThan(0);
  expect(status.entries).toHaveLength(status.dispatched);
  // Every dispatched schedule entry must be attributed to exactly one score
  // note and have received exactly one strike judgement in its attempt
  // (issue 266 review): a lost boundary hit (dispatched but never scored)
  // has no target, and a duplicate scoring repaints its note a second time,
  // so neither can hide behind a bare "some element was judged" count.
  for (const entry of status.entries) {
    expect(entry.targetBeat, `dispatched ${entry.key} was never linked to a strike judgement`).not.toBeNull();
    expect(
      entry.strikes,
      `dispatched ${entry.key} (score note ${entry.targetBeat}) received ${entry.strikes} strike judgements, expected exactly 1`,
    ).toBe(1);
  }
  // The successor attempt's first downbeat specifically (issue 127/158/266):
  // the boundary hit belongs to the successor attempt exactly once, judged
  // on the written downbeat note — never an arbitrary later note.
  const boundaryEntries = status.entries.filter((entry) => entry.beat === 0);
  expect(boundaryEntries.length).toBeGreaterThanOrEqual(2);
  for (const entry of boundaryEntries) {
    expect(
      (entry.targetBeat as number) % 4,
      `boundary downbeat ${entry.key} was judged on note ${entry.targetBeat}, which is not a written downbeat`,
    ).toBe(0);
  }
  // No unaccounted strikes: per attempt generation, strike paints must equal
  // the entries dispatched into that attempt, so no strike feedback exists
  // that no dispatched hit explains.
  for (const attempt of status.attempts) {
    const dispatchedIntoAttempt = status.entries.filter((entry) => entry.attempt === attempt.index).length;
    expect(
      attempt.strikePaints,
      `attempt ${attempt.index} recorded ${attempt.strikePaints} strike paints for ${dispatchedIntoAttempt} dispatched hits`,
    ).toBe(dispatchedIntoAttempt);
  }
});
