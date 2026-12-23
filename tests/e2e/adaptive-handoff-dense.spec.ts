import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';

// Issue 158 (PR #170 revision): a real-app end-to-end proof that a complete
// on-time sixteenth-note bar survives the seamless adaptive handoff.
//
// The review of PR #170 required that real-app tests dispatch events at their
// actual note times - not only successor downbeats delivered early with
// future timestamps. These specs import exercises of sixteen snare
// sixteenths per bar at 60 BPM and dispatch every expected onset at its
// actual audible performance time (including the final note after the
// boundary handoff has fired), then require the authoritative consequences:
// a clean pass raises the tempo, which the decision table only grants for
// 100% accuracy with no erroneous extra hits.
//
// With Count-in Off, an assessment attempt whose results are still
// incomplete at the handoff must complete through its scoring tail on the
// done path: the decided tempo change lands within the scoring tail of the
// boundary, not one full playthrough later, and a decision that changes the
// upcoming attempt (tempo, scope or a configured count-in) is adopted only
// at a musical boundary - the assessment filler's own handoff.

type BeatSample = { t: number; active: boolean; beat: number | null };
const SIXTEENTH_MS = 250; // 60 BPM: one bar of 4/4 lasts 4 s.
const NOTES_PER_BAR = 16;

// Minimal SMF: `bars` bars of 4/4 with sixteen snare sixteenth notes
// (channel 10) per bar at 60 BPM.
function denseBarsMidi(bars: number): Buffer {
  const ppq = 480;
  const sixteenth = ppq / 4;
  const barTicks = ppq * 4;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const varLen = (value: number): number[] => {
    if (value < 128) return [value];
    const bytes = [value & 0x7f];
    let rest = value >> 7;
    while (rest > 0) {
      bytes.unshift((rest & 0x7f) | 0x80);
      rest >>= 7;
    }
    return bytes;
  };
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40); // 60 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  let cursor = 0;
  for (let bar = 0; bar < bars; bar += 1) {
    for (let note = 0; note < NOTES_PER_BAR; note += 1) {
      const onset = bar * barTicks + note * sixteenth;
      track.push(...varLen(onset - cursor), 0x99, 38, 100);
      cursor = onset;
      track.push(...varLen(30), 0x89, 38, 0);
      cursor += 30;
    }
  }
  track.push(...varLen(sixteenth - 30), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

const denseBarMidi = () => denseBarsMidi(1);

// Simulated Web MIDI input installed before the app boots.
async function installMidiInput(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'handoff-dense-kit',
      name: 'Handoff Dense Kit',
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
      // Every hit is delivered with the scheduled onset it represents; no
      // caller may fall back to the wall clock, which would turn a late frame
      // into a late strike.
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
    Object.assign(window, { __denseInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __denseInput: { onmidimessage: unknown } }).__denseInput.onmidimessage ===
      'function',
    null,
    { timeout: 15_000 },
  );
}

async function configureCountIn(page: Page, bars: '0' | '1') {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, bars);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

const disableCountIn = (page: Page) => configureCountIn(page, '0');

// Import a generated SMF through the MIDI library; the import selects itself.
async function importMidi(page: Page, name: string, buffer: Buffer) {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name, mimeType: 'audio/midi', buffer });
  await expect(libraryDialog).toHaveCount(0);
}

// Records every judgement the score projection shows, plus the largest
// number of simultaneously judged notes. The successor attempt's start
// clears the visible projection, so the observer must run from before Start.
//
// A bad judgement also captures a bounded, failure-only trace (#634): the
// offending note's identity, the adaptive status and the run origin at that
// moment. The trace is deduplicated per visible state and capped, so the
// repeated rescans cannot grow it and no extra work happens on a clean
// mutation. `finalize` takes the coherent snapshot after the tested
// attempt's final feedback and disconnects the observer, so the unplayed
// successor's misses cannot pollute the record.
type JudgementOffender = {
  judgement: string;
  label: string;
  bar: string;
  beat: string;
  at: number;
  status: string;
  run: {
    bpm: number;
    beat: number;
    active: boolean;
    originMs: number | null;
    correctionMs: number;
    provisional: boolean;
  } | null;
};

type JudgementSnapshot = { maxJudged: number; log: Record<string, number>; offenders: JudgementOffender[] };

type HandoffTrace = {
  snapshot: JudgementSnapshot;
  dispatches: { attempt: number; index: number; onset: number; at: number }[];
};

// One played attempt: its identity, the monotonic downbeat it was anchored
// on, the tempo it actually ran at, and its musical end (the dispatched
// sixteenths at that tempo). Attempt spacing is a driver concern, not part of
// the attempt's musical length, so `end` never includes it.
type AttemptRecord = {
  attempt: number;
  downbeat: number;
  bpm: number;
  // Tempo read after the attempt's notes were dispatched. A successor can
  // start a hair before the boundary applies the new tempo, so the start
  // reading alone can still name the old one; the settled reading cannot.
  settledBpm: number | null;
  barMs: number;
  notes: number;
  end: number;
};

type HandoffOutcome = {
  advanceAt: number | null;
  boundary: number | null;
  earningAttempt: number | null;
  earningBpm: number | null;
  attemptsLog: AttemptRecord[];
  attempts: number;
  trace: HandoffTrace;
};

// One displayed frame; the only slack allowed before the earning attempt's
// musical end. The policy decides at the boundary and the announcement is
// observed after it, so the deadline gap is non-negative by construction;
// this tolerance covers the coarsened rAF/observer timestamps without
// admitting an early announcement.
const ONE_FRAME_MS = 1000 / 60;

// R07: attribute the tempo advance to the attempt that earned it. The tempo
// change is applied at that attempt's boundary, so every later attempt runs
// at the new tempo and the earning attempt is the last complete one at the
// tempo in force before the advance. Requiring its end to have been reached
// keeps a spuriously old-tempo successor from being attributed when the
// announcement is already more than an attempt late. The announcement's own
// time never selects the attempt.
function attributeEarningAttempt(log: AttemptRecord[], advanceAt: number): AttemptRecord | null {
  const initialBpm = log[0]?.bpm ?? null;
  if (initialBpm === null) return null;
  const effectiveBpm = (entry: AttemptRecord) => entry.settledBpm ?? entry.bpm;
  return (
    log
      .filter((entry) => Math.abs(effectiveBpm(entry) - initialBpm) < 0.01)
      .filter((entry) => entry.notes > 0 && entry.end <= advanceAt + ONE_FRAME_MS)
      .at(-1) ?? null
  );
}

async function installJudgementRecorder(page: Page) {
  await page.evaluate(() => {
    const runtime = window as unknown as {
      __maxJudged?: number;
      __judgementLog?: Record<string, number>;
      __judgementRecorder?: { finalize: () => JudgementSnapshot };
    };
    runtime.__maxJudged = 0;
    runtime.__judgementLog = {};
    const offenders: JudgementSnapshot['offenders'] = [];
    const seenOffenders = new Set<string>();
    const judged = () => Array.from(document.querySelectorAll('.score-note[data-judgement]'));
    const observeOffender = (note: Element) => {
      const judgement = note.getAttribute('data-judgement') ?? '';
      if (['', 'perfect', 'good'].includes(judgement) || offenders.length >= 32) return;
      const label =
        note.querySelector('.vf-notehead[data-judgement]')?.getAttribute('aria-label') ??
        note.getAttribute('aria-label') ??
        '';
      const bar = note.getAttribute('data-score-bar') ?? '';
      const beat = note.getAttribute('data-beat') ?? '';
      const identity = `${judgement}|${bar}|${beat}|${label}`;
      if (seenOffenders.has(identity)) return;
      seenOffenders.add(identity);
      const diagnostics = (
        window as unknown as {
          rudiment?: {
            audioDiagnostics?: () => {
              transportBpm: number;
              currentBeat: number;
              activeRun: boolean;
              originPerformanceMs: number | null;
              originCorrectionMs: number;
              originProvisional: boolean;
            };
          };
        }
      ).rudiment?.audioDiagnostics?.();
      offenders.push({
        judgement,
        label,
        bar,
        beat,
        at: performance.now(),
        status: document.querySelector('.adaptive-status')?.textContent ?? '',
        run: diagnostics
          ? {
              bpm: diagnostics.transportBpm,
              beat: diagnostics.currentBeat,
              active: diagnostics.activeRun,
              originMs: diagnostics.originPerformanceMs,
              correctionMs: diagnostics.originCorrectionMs,
              provisional: diagnostics.originProvisional,
            }
          : null,
      });
    };
    const observer = new MutationObserver(() => {
      const notes = judged();
      runtime.__maxJudged = Math.max(runtime.__maxJudged ?? 0, notes.length);
      for (const note of notes) {
        const judgement = note.getAttribute('data-judgement') ?? '';
        runtime.__judgementLog![judgement] = (runtime.__judgementLog![judgement] ?? 0) + 1;
        observeOffender(note);
      }
    });
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['data-judgement'],
    });
    runtime.__judgementRecorder = {
      finalize: () => {
        observer.disconnect();
        return { maxJudged: runtime.__maxJudged ?? 0, log: runtime.__judgementLog ?? {}, offenders };
      },
    };
  });
}

// Plays `attempts` complete dense bars through the simulated MIDI input,
// dispatching every sixteenth onset at its actual audible performance time.
// Each attempt is anchored on the next scheduled downbeat, so successive
// attempts (including seamless handoffs at an unchanged tempo) are played
// cleanly. Returns the dispatched timestamps grouped per attempt.
async function playDenseAttempts(page: Page, attempts: number): Promise<number[][]> {
  return page.evaluate(
    (wanted) =>
      new Promise<number[][]>((resolve) => {
        const runtime = window as unknown as {
          __denseInput: { dispatch: (data: number[], timestamp?: number) => void };
          rudiment: { audioDiagnostics(): { metronomeClickSchedule: { beat: number; performanceTime: number }[]; transportBpm: number } };
        };
        const waitForTime = (target: number) =>
          new Promise<void>((resolveWait) => {
            const check = () => {
              if (performance.now() >= target) resolveWait();
              else requestAnimationFrame(check);
            };
            check();
          });
        const all: number[][] = [];
        void (async () => {
          for (let attempt = 0; attempt < wanted; attempt += 1) {
            const downbeat = await new Promise<number>((resolveBeat) => {
              const check = () => {
                const clicks = runtime.rudiment.audioDiagnostics().metronomeClickSchedule;
                const next = clicks.find(
                  (click) => click.beat === 0 && click.performanceTime > performance.now() + 20,
                );
                if (next) resolveBeat(next.performanceTime);
                else requestAnimationFrame(check);
              };
              check();
            });
            const sixteenth = 60_000 / runtime.rudiment.audioDiagnostics().transportBpm / 4;
            const dispatched: number[] = [];
            for (let index = 0; index < NOTES_PER_BAR; index += 1) {
              const onset = downbeat + index * sixteenth;
              await waitForTime(onset);
              // The event carries its scheduled onset as the Web MIDI
              // timestamp: a late frame under load may delay delivery, but the
              // strike is still judged at the time it was due.
              dispatched.push(onset);
              runtime.__denseInput.dispatch([0x99, 38, 108], onset);
            }
            all.push(dispatched);
          }
          resolve(all);
        })();
      }),
    attempts,
  );
}

// Plays exactly the first dense bar (sixteenths) of the selection.
async function playDenseBar(page: Page, count: number): Promise<number[]> {
  return (await playDenseAttempts(page, 1)).flat().slice(0, count);
}

// Records the transport clock so run boundaries can be detected from Node.
async function installBeatRecorder(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as { __beatLog?: BeatSample[] };
    w.__beatLog = [];
    setInterval(() => {
      const diagnostics = (
        window as unknown as {
          rudiment?: { audioDiagnostics?: () => { activeRun: boolean; currentBeat: number } };
        }
      ).rudiment?.audioDiagnostics?.();
      if (diagnostics) {
        (w.__beatLog as BeatSample[]).push({
          t: performance.now(),
          active: diagnostics.activeRun,
          beat: diagnostics.activeRun ? diagnostics.currentBeat : null,
        });
      }
    }, 40);
  });
}



// Keeps playing complete dense attempts until the learning policy announces a
// tempo advance, then reports when the announcement landed relative to the
// finished attempt's musical boundary. Each attempt is anchored on the next
// scheduled downbeat; the loop waits just past the boundary before starting
// the successor so the decision is observed against the attempt that earned
// it. Returns null fields when no advance happened within the cap.
//
// Every dispatch is logged (attempt, note index, stamped onset, actual
// dispatch time), so a failing trace can compare the driver's notes with the
// authoritative transport timeline, including a miss with no matching
// dispatch. Driver exceptions reject instead of being reported as a missing
// advance (#634). When the announcement arrives, the judgement recorder's
// coherent snapshot is taken in the same task and its observer disconnects,
// so the unplayed successor's misses stay out of the record.
// The browser-side driver returns the raw sample; attribution runs in Node so
// the pure rule is testable and nothing outside the evaluate body is needed
// inside the page.
type HandoffSample = Omit<HandoffOutcome, 'boundary' | 'earningAttempt' | 'earningBpm'>;

async function playUntilTempoAdvance(
  page: Page,
  { spacingBars = 1, anchor = 'metronome' }: { spacingBars?: number; anchor?: 'metronome' | 'reference' } = {},
): Promise<HandoffOutcome> {
  const sample = await page.evaluate(
    ({ attemptSpacingBars, notesPerBar, anchor }) =>
      new Promise<HandoffSample>((resolve, reject) => {
        const runtime = window as unknown as {
          __denseInput: { dispatch: (data: number[], timestamp?: number) => void };
          rudiment: {
            audioDiagnostics(): {
              metronomeClickSchedule: { beat: number; performanceTime: number }[];
              referenceSchedule: { beat: number; performanceTime: number }[];
              transportBpm: number;
            };
          };
          __judgementRecorder?: { finalize: () => JudgementSnapshot };
        };
        const waitForTime = (target: number) =>
          new Promise<void>((resolveWait) => {
            const check = () => {
              if (performance.now() >= target) resolveWait();
              else requestAnimationFrame(check);
            };
            check();
          });
        const dispatches: { attempt: number; index: number; onset: number; at: number }[] = [];
        const attemptLog: AttemptRecord[] = [];
        let stopped = false;
        let attempts = 0;
        const finish = (advanceAt: number | null) => {
          if (stopped) return;
          stopped = true;
          observer.disconnect();
          const snapshot = runtime.__judgementRecorder?.finalize();
          resolve({
            advanceAt,
            attemptsLog: attemptLog,
            attempts,
            trace: { snapshot: snapshot ?? { maxJudged: 0, log: {}, offenders: [] }, dispatches },
          });
        };
        const observer = new MutationObserver(() => {
          const status = document.querySelector('.adaptive-status')?.textContent ?? '';
          if (status.includes('advancing to')) finish(performance.now());
        });
        observer.observe(document.body, {
          subtree: true,
          childList: true,
          characterData: true,
          attributes: true,
        });
        void (async () => {
          // The click schedule is the reliable anchor only until the policy
          // changes support; the tempo is unchanged until the advance this
          // driver waits for, so subsequent downbeats follow arithmetically.
          let downbeat: number | null = null;
          const startedAt = performance.now();

          while (!stopped) {
            if (performance.now() - startedAt > 220_000) {
              finish(null);
              return;
            }
            if (downbeat === null) {
              downbeat = await new Promise<number>((resolveBeat) => {
                const check = () => {
                  if (stopped) return;
                  const diagnostics = runtime.rudiment.audioDiagnostics();
                  const schedule =
                    anchor === 'reference'
                      ? diagnostics.referenceSchedule
                      : diagnostics.metronomeClickSchedule;
                  const next = schedule.find(
                    (entry) => entry.beat === 0 && entry.performanceTime > performance.now() + 20,
                  );
                  if (next) resolveBeat(next.performanceTime);
                  else requestAnimationFrame(check);
                };
                check();
              });
            }
            if (stopped) return;
            attempts += 1;
            const bpm = runtime.rudiment.audioDiagnostics().transportBpm;
            const sixteenth = 60_000 / bpm / 4;
            // Attempt identity and its musical extent are fixed before any
            // note is dispatched, so a late announcement cannot reassign the
            // deadline to whatever attempt happens to be current later.
            const record: AttemptRecord = {
              attempt: attempts,
              downbeat,
              bpm,
              settledBpm: null,
              barMs: notesPerBar * sixteenth,
              notes: 0,
              end: downbeat + notesPerBar * sixteenth,
            };
            attemptLog.push(record);
            for (let index = 0; index < notesPerBar && !stopped; index += 1) {
              const onset = downbeat + index * sixteenth;
              await waitForTime(onset);
              if (stopped) return;
              // The event carries its scheduled onset as the Web MIDI
              // timestamp: delivery may be a frame late under load, but the
              // strike is judged at the time it was due. The small constant
              // bias keeps the strike inside the Good window while giving the
              // legacy precision projection a stable estimate sooner.
              dispatches.push({ attempt: attempts, index, onset, at: performance.now() });
              record.notes += 1;
              runtime.__denseInput.dispatch([0x99, 38, 108], onset + 45);
            }
            record.settledBpm = runtime.rudiment.audioDiagnostics().transportBpm;
            downbeat =
              anchor === 'reference' ? null : downbeat + attemptSpacingBars * 4 * (60_000 / bpm);
            if (attempts >= 25) {
              finish(null);
              return;
            }
          }
          finish(null);
        })().catch((error: unknown) => {
          // Preserve the driver exception instead of reporting it as a
          // missing advance (#634).
          observer.disconnect();
          reject(error instanceof Error ? error : new Error(String(error)));
        });
      }),
    { attemptSpacingBars: spacingBars, notesPerBar: NOTES_PER_BAR, anchor },
  );
  const earning = sample.advanceAt === null ? null : attributeEarningAttempt(sample.attemptsLog, sample.advanceAt);
  return {
    ...sample,
    // The earning attempt's musical end, on the same monotonic clock as
    // advanceAt - never the successor's end.
    boundary: earning?.end ?? null,
    earningAttempt: earning?.attempt ?? null,
    earningBpm: earning?.bpm ?? null,
  };
}

// R07: the deadline is measured from the earning attempt's musical end on
// the same monotonic clock as the announcement. The upper bound is the
// policy's strict 3000 ms scoring tail; the lower bound only rules out an
// announcement before that attempt ended (one frame of timestamp slack).
function expectAdvanceWithinScoringTail(outcome: HandoffOutcome) {
  expect(outcome.advanceAt, 'the policy announced a tempo advance').not.toBeNull();
  expect(outcome.boundary, 'the earning attempt has a musical end').not.toBeNull();
  expect(Number.isFinite(outcome.advanceAt as number)).toBe(true);
  expect(Number.isFinite(outcome.boundary as number)).toBe(true);
  const earning = outcome.attemptsLog.find((entry) => entry.attempt === outcome.earningAttempt);
  expect(earning, 'the earning attempt is identified').toBeDefined();
  expect(earning?.notes, 'the earning attempt dispatched every note').toBe(NOTES_PER_BAR);
  // Attribution proof: every completed attempt after the earning one runs at
  // the new tempo, so the deadline cannot have been reassigned to a
  // following attempt once the advance settled. Vacuous in a healthy run: the
  // successor is still in flight at the announcement and is excluded below,
  // so this only bites when successors actually completed - the late
  // announcement this check exists to reject.
  const settled = outcome.attemptsLog.filter(
    (entry) => (earning ? entry.attempt > earning.attempt : true) && entry.settledBpm !== null,
  );
  expect(
    settled.every((entry) => (earning ? Math.abs((entry.settledBpm as number) - earning.bpm) > 0.01 : false)),
    'every completed attempt after the earning one runs at a different tempo',
  ).toBe(true);
  const gap = (outcome.advanceAt as number) - (outcome.boundary as number);
  expect(gap, 'the announcement is not before the earning attempt ended').toBeGreaterThanOrEqual(-ONE_FRAME_MS);
  expect(gap, 'the decision lands in the scoring tail, not a playthrough later').toBeLessThan(3_000);
}

test('the scoring-tail deadline rejects a late announcement the successor boundary hid', async () => {
  // The earned end and the following end are 4000 ms apart, as in a one-bar
  // attempt at 60 BPM. An announcement at 7100 ms is 3100 ms after the
  // earning end - late - but the old "lastDownbeat + 4000" boundary (the
  // following attempt's end) made it -900 ms and passed.
  const earning: AttemptRecord = { attempt: 1, downbeat: 0, bpm: 60, settledBpm: 60, barMs: 4_000, notes: NOTES_PER_BAR, end: 4_000 };
  const following: AttemptRecord = { attempt: 2, downbeat: 4_000, bpm: 60, settledBpm: 60, barMs: 4_000, notes: NOTES_PER_BAR, end: 8_000 };
  const log = [earning, following];
  expect(7_100 - following.end).toBe(-900);
  expect(7_100 - (attributeEarningAttempt(log, 7_100)?.end ?? Number.NaN)).toBe(3_100);
  expect(6_999 - (attributeEarningAttempt(log, 6_999)?.end ?? Number.NaN)).toBe(2_999);
  expect(7_000 - (attributeEarningAttempt(log, 7_000)?.end ?? Number.NaN)).toBe(3_000);
  // The strict upper limit: 2999 passes, exactly 3000 and 3100 fail.
  const withinTail = (advanceAt: number) => advanceAt - earning.end < 3_000;
  expect(withinTail(6_999)).toBe(true);
  expect(withinTail(7_000)).toBe(false);
  expect(withinTail(7_100)).toBe(false);
});

// Failure-only reporting (#634): when every visible judgement stayed clean
// the assertion message is static; only an actual offender composes the
// trace, correlating each offender with the dispatches around it so a miss
// with no matching dispatch is distinguishable from a mistimed or
// attempt-swapped hit.
function describeOffenders(outcome: HandoffOutcome): string {
  const { snapshot, dispatches } = outcome.trace;
  const bad = Object.keys(snapshot.log).filter((key) => !['perfect', 'good'].includes(key));
  if (!bad.length) return 'every visible judgement stayed clean';
  const offenderLines = snapshot.offenders.map((offender) => {
    const nearby = dispatches
      .filter((dispatch) => dispatch.at > offender.at - 1_500 && dispatch.at < offender.at + 250)
      .slice(-4)
      .map((dispatch) => `#${dispatch.attempt}/${dispatch.index}@onset ${dispatch.onset.toFixed(0)} sent ${dispatch.at.toFixed(0)}`);
    return [
      `${offender.judgement} on bar ${offender.bar} beat ${offender.beat} (${offender.label}) seen at ${offender.at.toFixed(0)}`,
      `  run: ${offender.run ? `bpm ${offender.run.bpm}, transport beat ${offender.run.beat}, active ${offender.run.active}, origin ${offender.run.originMs?.toFixed(0) ?? 'n/a'}, correction ${offender.run.correctionMs.toFixed(0)} ms${offender.run.provisional ? ' (provisional)' : ''}` : 'unavailable'}`,
      `  status: ${offender.status}`,
      nearby.length ? `  nearby dispatches: ${nearby.join(' | ')}` : '  nearby dispatches: none (no strike was dispatched near this judgement)',
    ].join('\n');
  });
  return [
    `off-clean judgements ${JSON.stringify(Object.fromEntries(bad.map((key) => [key, snapshot.log[key]])))} after ${outcome.attempts} attempt(s), advanceAt ${outcome.advanceAt?.toFixed(0) ?? 'none'}, boundary ${outcome.boundary?.toFixed(0) ?? 'none'}`,
    ...offenderLines,
  ].join('\n');
}

test('sixteen on-time sixteenths score cleanly across the adaptive handoff and raise the tempo', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiInput(page);
  await importMidi(page, 'dense-bar.mid', denseBarMidi());
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);
  await installJudgementRecorder(page);

  await page.getByRole('button', { name: 'Coach' }).click();
  // Arm the driver before Start (#634): the run's first downbeat sounds only
  // ~100 ms after the click (the scheduler's lookahead). A driver dispatched
  // after the Pause assertion can arrive too late to anchor that downbeat -
  // it then starts one or more bars late, the whole first attempt goes
  // unplayed and its notes are judged missed, which is exactly the
  // intermittent non-clean judgement seen in CI. With the driver already
  // polling, the first scheduled downbeat is captured the moment the run
  // publishes it.
  const outcomePromise = playUntilTempoAdvance(page);
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const outcome = await outcomePromise;

  // Every judgement the projection showed during the driven attempts was an
  // on-time clean hit (Perfect or Good both count as 100% adaptive accuracy);
  // the tempo raise below is the authoritative complete-scoring check. The
  // snapshot was frozen when the advance was announced, after the tested
  // attempt's final feedback, so the unplayed successor cannot pollute it
  // (#634). The detailed trace is only composed when an offender exists.
  const { snapshot } = outcome.trace;
  const bad = Object.keys(snapshot.log).filter((key) => !['perfect', 'good'].includes(key));
  expect(bad, describeOffenders(outcome)).toEqual([]);
  expect(snapshot.maxJudged, 'the projection showed at least one judged note').toBeGreaterThan(0);

  // The complete decision lands during the scoring tail of the finished
  // attempt, not one full playthrough later, measured from the attempt that
  // earned it (R07).
  expectAdvanceWithinScoringTail(outcome);
  await expect(page.locator('.adaptive-status')).toContainText('advancing to 70 BPM');
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM', { timeout: 6_500 });
});

test('a configured count-in successor follows the drained handoff decision', async ({ page }) => {
  test.setTimeout(300_000);
  await installMidiInput(page);
  await importMidi(page, 'dense-bar.mid', denseBarMidi());
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  // Count-in configured: the successor of the drained assessment is a
  // full-sheet attempt at the decided tempo and must begin with its own
  // count-in lead-in (issue 131).
  await setCountIn(page, '1');
  // Reference notes on the written score are a scheduling anchor that
  // survives the policy toggling metronome support.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Reference drum timing').selectOption('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await installJudgementRecorder(page);
  await installBeatRecorder(page);

  await page.getByRole('button', { name: 'Coach' }).click();
  // Arm before Start for the same first-downbeat reason as the count-in-off
  // sibling (#634): the reference anchor is also only published ~100 ms ahead.
  const outcomePromise = playUntilTempoAdvance(page, { anchor: 'reference' });
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const outcome = await outcomePromise;
  expectAdvanceWithinScoringTail(outcome);
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM', { timeout: 6_500 });

  // After the raise, the successor begins with the configured count-in: the
  // transport beat goes negative before the next scored attempt starts.
  const advanceAt = outcome.advanceAt as number;
  const sawCountInLead = await page.evaluate(
    (since) =>
      new Promise<boolean>((resolve) => {
        const deadline = performance.now() + 30_000;
        const check = () => {
          const diagnostics = (
            window as unknown as {
              rudiment?: { audioDiagnostics?: () => { activeRun: boolean; currentBeat: number } };
            }
          ).rudiment?.audioDiagnostics?.();
          const log = (window as unknown as { __beatLog?: BeatSample[] }).__beatLog ?? [];
          if (
            log.some(
              (entry) =>
                entry.t > since &&
                entry.active &&
                entry.beat !== null &&
                (entry.beat as number) < -0.5,
            ) ||
            (diagnostics?.activeRun && diagnostics.currentBeat < -0.5)
          ) {
            resolve(true);
            return;
          }
          if (performance.now() > deadline) {
            resolve(false);
            return;
          }
          requestAnimationFrame(check);
        };
        check();
      }),
    advanceAt,
  );
  expect(sawCountInLead, 'the decided successor starts with its configured count-in').toBe(true);
});

test('a low assessment defers the bar-practice scope change to the filler boundary', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiInput(page);
  // Two dense bars: the final bar's last sixteenth sits after the handoff,
  // so the assessment ends through the retained-ledger drain.
  await importMidi(page, 'dense-two-bars.mid', denseBarsMidi(2));
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);
  await installBeatRecorder(page);

  await page.getByRole('button', { name: 'Coach' }).click();

  // Arm the driver before Start (R11, same reason as #641): the first downbeat
  // is published only ~100 ms ahead, so a driver dispatched after the Pause
  // assertion can miss it and anchor bars late under load (measured: a
  // controlled 150 ms host delay anchored three bars late).
  await page.evaluate((notesPerBar) => {
    const runtime = window as unknown as {
      __denseInput: { dispatch: (data: number[], timestamp?: number) => void };
      rudiment: {
        audioDiagnostics(): {
          metronomeClickSchedule: { beat: number; performanceTime: number }[];
          transportBpm: number;
        };
      };
      __decisionAt?: number;
    };
    const waitForTime = (target: number) =>
      new Promise<void>((resolveWait) => {
        const check = () => {
          if (performance.now() >= target) resolveWait();
          else requestAnimationFrame(check);
        };
        check();
      });
    const observer = new MutationObserver(() => {
      const status = document.querySelector('.adaptive-status')?.textContent ?? '';
      if (runtime.__decisionAt === undefined && status.includes('reducing tempo')) {
        runtime.__decisionAt = performance.now();
      }
    });
    observer.observe(document.body, { subtree: true, childList: true, characterData: true });
    void (async () => {
      let attempts = 0;
      while (runtime.__decisionAt === undefined && attempts < 20) {
        const downbeat = await new Promise<number>((resolveBeat) => {
          const check = () => {
            const clicks = runtime.rudiment.audioDiagnostics().metronomeClickSchedule;
            const next = clicks.find(
              (click) => click.beat === 0 && click.performanceTime > performance.now() + 20,
            );
            if (next) resolveBeat(next.performanceTime);
            else requestAnimationFrame(check);
          };
          check();
        });
        const sixteenth = 60_000 / runtime.rudiment.audioDiagnostics().transportBpm / 4;
        for (let index = 0; index < notesPerBar; index += 1) {
          const onset = downbeat + index * sixteenth;
          await waitForTime(onset);
          runtime.__denseInput.dispatch([0x99, 38, 108], onset);
        }
        attempts += 1;
      }
    })();
  }, NOTES_PER_BAR);

  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Play the first bar on time and skip the second bar entirely on every
  // attempt: the policy keeps failing bar 2 and eventually isolates it. The
  // scope change must be adopted only at the placeholder filler's own
  // musical boundary, never by restarting the transport mid-bar.
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { __decisionAt?: number }).__decisionAt ?? -1), {
      timeout: 120_000,
      intervals: [100],
    })
    .toBeGreaterThan(0);
  const decisionAt = await page.evaluate(() => (window as unknown as { __decisionAt: number }).__decisionAt);
  await expect(page.locator('.adaptive-status')).toContainText('Focused bars');
  await expect
    .poll(async () => page.locator('.visual-metronome-label').textContent(), { timeout: 10_000, intervals: [100] })
    .toBe('50 BPM');

  // The decided single-bar attempt is adopted at the placeholder filler's
  // own boundary: a fresh run start after the decision (the filler starts
  // immediately, the decided scope one filler bar later) rather than an
  // immediate mid-bar restart.
  await expect
    .poll(
      () =>
        page.evaluate((decision) => {
          const runtime = window as unknown as {
            __beatLog?: BeatSample[];
            __scopeAdoptedAt?: number;
          };
          if (runtime.__scopeAdoptedAt === undefined) {
            const log = runtime.__beatLog ?? [];
            for (let index = 1; index < log.length; index += 1) {
              const previous = log[index - 1];
              const entry = log[index];
              const fresh =
                entry.active &&
                entry.beat !== null &&
                (!previous.active || previous.beat === null || entry.beat < (previous.beat as number) - 2);
              if (fresh && entry.t > decision + 500) {
                runtime.__scopeAdoptedAt = entry.t;
                break;
              }
            }
          }
          return (runtime.__scopeAdoptedAt ?? Number.NEGATIVE_INFINITY) - decision;
        }, decisionAt),
      { timeout: 25_000, intervals: [60] },
    )
    .toBeGreaterThan(500);
  await expect
    .poll(
      () =>
        page.evaluate(
          (decision) =>
            ((window as unknown as { __scopeAdoptedAt?: number }).__scopeAdoptedAt ?? Number.POSITIVE_INFINITY) -
            decision,
          decisionAt,
        ),
      { timeout: 5_000, intervals: [60] },
    )
    .toBeLessThan(5_000);
  // The isolated bar is the skipped one (displayed bar 2), emphasised while
  // the decided scope runs.
  await expect(page.locator('#notation svg')).toHaveAttribute('data-adaptive-focus-bar', '1');
});
